use super::binary_mgr::fetch_url_with_direct_fallback;
use super::region_fence::{extract_and_classify_subscription_nodes, summarize_region_counts};
use super::types::{
    load_engine_prefs, now_utc_iso, proxy_root_dir, proxy_subs_dir, save_engine_prefs,
    ProxySubscriptionInfo, ProxySubscriptionRecord, SaveSubscriptionInput,
};
use crate::clash_verge::verge_handoff::{read_verge_remote_profiles, VergeRemoteProfile};
use crate::security::atomic_write_file;
use chrono::TimeZone;
use serde_yaml::Value;
use std::fs;
use std::path::PathBuf;
use url::Url;

pub fn subscriptions_manifest_path() -> PathBuf {
    proxy_root_dir().join("subscriptions.json")
}

pub fn subscription_yaml_cache_path(sub_id: &str) -> PathBuf {
    let safe_id: String = sub_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    proxy_subs_dir().join(format!("{}.yaml", safe_id))
}

pub fn mask_subscription_url(raw_url: &str) -> String {
    if let Ok(parsed) = Url::parse(raw_url.trim()) {
        let host = parsed.host_str().unwrap_or("***");
        return format!("{}://{}/***", parsed.scheme(), host);
    }
    "https://***/***".to_string()
}

pub fn to_public_info(rec: &ProxySubscriptionRecord) -> ProxySubscriptionInfo {
    ProxySubscriptionInfo {
        id: rec.id.clone(), name: rec.name.clone(), url_masked: mask_subscription_url(&rec.url),
        user_agent: rec.user_agent.clone(), update_interval_hours: rec.update_interval_hours,
        enabled: rec.enabled, sort_order: rec.sort_order, last_updated_at: rec.last_updated_at.clone(),
        last_error: rec.last_error.clone(), upload_bytes: rec.upload_bytes, download_bytes: rec.download_bytes,
        total_bytes: rec.total_bytes, expire_unix: rec.expire_unix, node_count: rec.node_count,
        region_counts: rec.region_counts.clone(), one_time_link_expired: rec.one_time_link_expired,
    }
}

pub fn load_subscription_records() -> Vec<ProxySubscriptionRecord> {
    let path = subscriptions_manifest_path();
    let mut list: Vec<ProxySubscriptionRecord> = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.sort_by_key(|r| r.sort_order);
    list
}

pub fn save_subscription_records(records: &[ProxySubscriptionRecord]) -> Result<(), String> {
    let path = subscriptions_manifest_path();
    let bytes = serde_json::to_vec_pretty(records)
        .map_err(|e| format!("序列化订阅列表失败: {}", e))?;
    atomic_write_file(&path, &bytes, true)
}

/// Parses standard Clash `subscription-userinfo` HTTP header:
/// `upload=1234; download=5678; total=107374182400; expire=1893456000`
pub fn parse_subscription_userinfo(
    header_val: &str,
) -> (Option<u64>, Option<u64>, Option<u64>, Option<i64>) {
    let mut upload = None;
    let mut download = None;
    let mut total = None;
    let mut expire = None;
    for part in header_val.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            let key = k.trim().to_lowercase();
            let val = v.trim();
            match key.as_str() {
                "upload" => upload = val.parse::<u64>().ok(),
                "download" => download = val.parse::<u64>().ok(),
                "total" => total = val.parse::<u64>().ok(),
                "expire" => expire = val.parse::<i64>().ok(),
                _ => {}
            }
        }
    }
    (upload, download, total, expire)
}

pub fn upsert_subscription_record(
    input: SaveSubscriptionInput,
) -> Result<ProxySubscriptionRecord, String> {
    let name = input.name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err("订阅名称不能为空且不能超过 80 个字符".to_string());
    }
    let mut records = load_subscription_records();

    if let Some(existing_id) = input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let rec = records
            .iter_mut()
            .find(|r| r.id == existing_id)
            .ok_or_else(|| "未找到指定订阅记录".to_string())?;
        rec.name = name.to_string();
        if let Some(u) = input.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            validate_sub_url(u)?;
            if rec.url != u {
                rec.one_time_link_expired = false;
                rec.last_error = None;
            }
            rec.url = u.to_string();
        }
        if let Some(ua) = input.user_agent.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            rec.user_agent = ua.to_string();
        }
        if let Some(h) = input.update_interval_hours {
            rec.update_interval_hours = h.clamp(1, 168);
        }
        if let Some(en) = input.enabled {
            rec.enabled = en;
        }
        let cloned = rec.clone();
        save_subscription_records(&records)?;
        return Ok(cloned);
    }

    let raw_url = input
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "新增订阅必须填写订阅链接 (HTTPS)".to_string())?;
    validate_sub_url(raw_url)?;

    let id = format!("sub_{}", chrono::Utc::now().timestamp_millis());
    let next_order = records.iter().map(|r| r.sort_order).max().unwrap_or(0) + 1;
    let ua = input
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("clash.meta")
        .to_string();
    let rec = ProxySubscriptionRecord {
        id: id.clone(),
        name: name.to_string(),
        url: raw_url.to_string(),
        user_agent: ua,
        update_interval_hours: input.update_interval_hours.unwrap_or(12).clamp(1, 168),
        enabled: input.enabled.unwrap_or(true),
        sort_order: next_order,
        last_updated_at: None,
        last_error: None,
        upload_bytes: None,
        download_bytes: None,
        total_bytes: None,
        expire_unix: None,
        node_count: 0,
        region_counts: Default::default(),
        one_time_link_expired: false,
    };
    records.push(rec.clone());
    save_subscription_records(&records)?;

    let mut prefs = load_engine_prefs();
    if prefs.active_subscription_id.is_none() {
        prefs.active_subscription_id = Some(id);
        let _ = save_engine_prefs(&prefs);
    }
    Ok(rec)
}

fn validate_sub_url(raw: &str) -> Result<(), String> {
    let parsed = Url::parse(raw).map_err(|_| "订阅链接格式非法".to_string())?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err("订阅链接仅支持 HTTPS 或 HTTP 协议".to_string());
    }
    Ok(())
}

pub fn delete_subscription_by_id(sub_id: &str) -> Result<(), String> {
    let mut records = load_subscription_records();
    let before = records.len();
    records.retain(|r| r.id != sub_id);
    if records.len() == before {
        return Err("未找到要删除的订阅".to_string());
    }
    save_subscription_records(&records)?;
    let _ = fs::remove_file(subscription_yaml_cache_path(sub_id));

    let mut prefs = load_engine_prefs();
    if prefs.active_subscription_id.as_deref() == Some(sub_id) {
        prefs.active_subscription_id = records.first().map(|r| r.id.clone());
        let _ = save_engine_prefs(&prefs);
    }
    Ok(())
}

pub fn is_record_quota_exhausted(rec: &ProxySubscriptionRecord) -> bool {
    match (rec.upload_bytes, rec.download_bytes, rec.total_bytes) {
        (Some(u), Some(d), Some(t)) if t > 0 => u.saturating_add(d) >= t,
        _ => false,
    }
}

pub fn format_remote_http_error(status: u16, body_preview: &str) -> String {
    let low = body_preview.trim().to_lowercase();
    if status == 404 {
        if low.contains("official website") || low.contains("help") {
            return "订阅链接返回 HTTP 404（机场限时防封链接已过期或被重置，如需拉取最新远端节点请前往机场官网重新复制订阅链接）".to_string();
        }
        return "订阅服务器返回 HTTP 404（订阅链接已过期或失效，请前往机场官网重新复制最新订阅链接）".to_string();
    }
    if status == 401 || status == 403 {
        return format!(
            "订阅服务器拒绝访问 (HTTP {})，请检查订阅 Token 是否已重置或受客户端限制",
            status
        );
    }
    format!("订阅服务器返回 HTTP {}", status)
}

fn commit_subscription_yaml_and_quota(
    sub_id: &str,
    raw_text: &str,
    doc: &Value,
    userinfo: (Option<u64>, Option<u64>, Option<u64>, Option<i64>),
    updated_iso: String,
    note_or_err: Option<String>,
) -> Result<Option<ProxySubscriptionInfo>, String> {
    let nodes = extract_and_classify_subscription_nodes(doc);
    if nodes.is_empty() {
        return Ok(None);
    }
    let region_counts = summarize_region_counts(&nodes);
    atomic_write_file(&subscription_yaml_cache_path(sub_id), raw_text.as_bytes(), true)?;
    let is_one_time_verge_seed = note_or_err
        .as_deref()
        .map(|n| n.contains("404") || n.contains("限时"))
        .unwrap_or(false);
    let mut all = load_subscription_records();
    let mut updated_info = None;
    for item in &mut all {
        if item.id == sub_id {
            item.last_updated_at = Some(updated_iso);
            item.one_time_link_expired = is_one_time_verge_seed;
            item.last_error = if is_one_time_verge_seed { None } else { note_or_err };
            item.upload_bytes = userinfo.0.or(item.upload_bytes);
            item.download_bytes = userinfo.1.or(item.download_bytes);
            item.total_bytes = userinfo.2.or(item.total_bytes);
            item.expire_unix = userinfo.3.or(item.expire_unix);
            item.node_count = nodes.len();
            item.region_counts = region_counts;
            updated_info = Some(to_public_info(item));
            break;
        }
    }
    save_subscription_records(&all)?;
    Ok(updated_info)
}

/// Seeds 智绘矩阵's local `<sub_id>.yaml` cache (`0600`) and traffic quota metadata from a matching
/// local Clash Verge profile cache (`same URL`) when remote timed-token URLs return 404 or are offline.
pub fn try_seed_subscription_from_verge_profiles(
    sub_id: &str,
    profiles: &[VergeRemoteProfile],
    fallback_note: Option<&str>,
) -> Result<Option<ProxySubscriptionInfo>, String> {
    let records = load_subscription_records();
    let Some(rec) = records.iter().find(|r| r.id == sub_id) else {
        return Ok(None);
    };
    let Some(vp) = profiles.iter().find(|p| p.url == rec.url && p.cached_yaml_path.is_some()) else {
        return Ok(None);
    };
    let Some(raw_text) = vp.cached_yaml_path.as_ref().and_then(|p| fs::read_to_string(p).ok()) else {
        return Ok(None);
    };
    let Ok(doc) = serde_yaml::from_str::<Value>(&raw_text) else {
        return Ok(None);
    };
    let updated_iso = vp
        .updated_unix
        .and_then(|ts| chrono::Utc.timestamp_opt(ts, 0).single())
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .unwrap_or_else(now_utc_iso);
    let seeded = commit_subscription_yaml_and_quota(
        sub_id,
        &raw_text,
        &doc,
        (vp.upload_bytes, vp.download_bytes, vp.total_bytes, vp.expire_unix),
        updated_iso,
        fallback_note.map(String::from),
    )?;
    if seeded.is_some() {
        promote_healthy_active_subscription_if_needed(profiles);
    }
    Ok(seeded)
}

fn promote_healthy_active_subscription_if_needed(verge_profiles: &[VergeRemoteProfile]) {
    let all = load_subscription_records();
    if all.is_empty() {
        return;
    }
    let mut prefs = load_engine_prefs();
    let current_bad = match prefs
        .active_subscription_id
        .as_deref()
        .and_then(|id| all.iter().find(|r| r.id == id))
    {
        None => true,
        Some(active) => active.node_count == 0 || is_record_quota_exhausted(active),
    };
    if !current_bad {
        return;
    }
    let verge_current_url = verge_profiles
        .iter()
        .find(|p| p.is_current)
        .map(|p| p.url.as_str());
    let candidate = all
        .iter()
        .find(|r| {
            r.enabled
                && r.node_count > 0
                && !is_record_quota_exhausted(r)
                && Some(r.url.as_str()) == verge_current_url
        })
        .or_else(|| {
            all.iter()
                .find(|r| r.enabled && r.node_count > 0 && !is_record_quota_exhausted(r))
        });
    if let Some(best) = candidate {
        if prefs.active_subscription_id.as_deref() != Some(best.id.as_str()) {
            prefs.active_subscription_id = Some(best.id.clone());
            let _ = save_engine_prefs(&prefs);
        }
    }
}

/// Fetches remote subscription YAML using `.no_proxy()` direct-first with active local proxy fallback,
/// parses `subscription-userinfo`, classifies regional nodes, and atomically caches `<id>.yaml` (`0600`).
/// When a timed-token URL returns 404/offline and no local cache exists yet, seamlessly falls back
/// to a matching local Clash Verge profile cache (`same URL`) if available.
pub async fn fetch_and_cache_subscription(sub_id: &str) -> Result<ProxySubscriptionInfo, String> {
    let records = load_subscription_records();
    let rec = records
        .iter()
        .find(|r| r.id == sub_id)
        .cloned()
        .ok_or_else(|| "未找到指定订阅".to_string())?;

    let resp = match fetch_url_with_direct_fallback(&rec.url, &rec.user_agent, 20, true).await {
        Ok(r) => r,
        Err(err) => {
            return fallback_to_verge_or_fail(sub_id, &rec, &format!("拉取订阅失败：{}", err));
        }
    };

    let status = resp.status();
    if !status.is_success() {
    let preview = resp.bytes().await.ok().map(|b| String::from_utf8_lossy(&b[..b.len().min(256)]).to_string()).unwrap_or_default();
        let err = format_remote_http_error(status.as_u16(), &preview);
        return fallback_to_verge_or_fail(sub_id, &rec, &err);
    }

    let userinfo = resp.headers().get("subscription-userinfo").and_then(|v| v.to_str().ok()).map(parse_subscription_userinfo).unwrap_or((None, None, None, None));
    let body_bytes = resp.bytes().await.map_err(|_| "读取订阅响应内容失败".to_string())?;
    if body_bytes.len() > 32 * 1024 * 1024 {
        return Err("订阅配置体积超过 32MB 安全上限".to_string());
    }

    let raw_text = String::from_utf8_lossy(&body_bytes);
    let Ok(doc) = serde_yaml::from_str::<Value>(&raw_text) else {
        return fallback_to_verge_or_fail(sub_id, &rec, "订阅返回内容不是有效的 Clash YAML 格式");
    };
    let Some(updated_info) =
        commit_subscription_yaml_and_quota(sub_id, &raw_text, &doc, userinfo, now_utc_iso(), None)?
    else {
        return fallback_to_verge_or_fail(sub_id, &rec, "订阅中未解析到任何有效代理节点");
    };
    Ok(updated_info)
}

fn fallback_to_verge_or_fail(
    sub_id: &str,
    rec: &ProxySubscriptionRecord,
    remote_err: &str,
) -> Result<ProxySubscriptionInfo, String> {
    let cache_exists = subscription_yaml_cache_path(sub_id).exists();
    if !cache_exists || rec.node_count == 0 {
        let verge_profiles = read_verge_remote_profiles();
        let note = "远端限时订阅链接已过期 (HTTP 404)，已自动载入本机 Clash Verge 同源节点缓存；如需从远端刷新请去机场官网重新复制订阅链接";
        if let Ok(Some(seeded)) =
            try_seed_subscription_from_verge_profiles(sub_id, &verge_profiles, Some(note))
        {
            return Ok(seeded);
        }
    }
    reclassify_existing_cache_and_record_error(sub_id, remote_err);
    if cache_exists && rec.node_count > 0 && is_one_time_token_expired_err(remote_err) {
        if let Some(existing) = load_subscription_records().into_iter().find(|r| r.id == sub_id) {
            return Ok(to_public_info(&existing));
        }
    }
    Err(remote_err.to_string())
}

fn is_one_time_token_expired_err(err_msg: &str) -> bool {
    err_msg.contains("HTTP 404") || err_msg.contains("HTTP 410") || err_msg.contains("限时")
}

fn reclassify_existing_cache_and_record_error(sub_id: &str, err_msg: &str) {
    let refreshed_counts = load_cached_subscription_yaml(sub_id).ok().and_then(|doc| {
        let nodes = extract_and_classify_subscription_nodes(&doc);
        if nodes.is_empty() {
            None
        } else {
            Some((nodes.len(), summarize_region_counts(&nodes)))
        }
    });
    let mut all = load_subscription_records();
    for item in &mut all {
        if item.id == sub_id {
            if let Some((cnt, rcounts)) = &refreshed_counts {
                item.node_count = *cnt;
                item.region_counts = rcounts.clone();
            }
            if item.node_count > 0 && is_one_time_token_expired_err(err_msg) {
                item.one_time_link_expired = true;
                item.last_error = None;
            } else {
                item.last_error = Some(err_msg.to_string());
            }
        }
    }
    let _ = save_subscription_records(&all);
}

fn collect_external_import_profiles() -> Vec<VergeRemoteProfile> {
    let mut remote = read_verge_remote_profiles();
    if let Some(ext_proxy) = crate::app_paths::readonly_legacy_pulsedeck_dir().map(|d| d.join("proxy")) {
        if let Ok(raw) = fs::read_to_string(ext_proxy.join("subscriptions.json")) {
            if let Ok(ext_recs) = serde_json::from_str::<Vec<ProxySubscriptionRecord>>(&raw) {
                for r in ext_recs {
                    if r.url.trim().is_empty() || remote.iter().any(|p| p.url == r.url) { continue; }
                    let cache = ext_proxy.join("subs_cache").join(format!("{}.yaml", r.id));
                    remote.push(VergeRemoteProfile {
                        name: r.name, url: r.url, user_agent: Some(r.user_agent),
                        cached_yaml_path: cache.is_file().then_some(cache), updated_unix: None,
                        upload_bytes: r.upload_bytes, download_bytes: r.download_bytes,
                        total_bytes: r.total_bytes, expire_unix: r.expire_unix, is_current: r.enabled,
                    });
                }
            }
        }
    }
    remote
}

pub fn import_subscriptions_from_clash_verge() -> Result<Vec<String>, String> {
    let remote = collect_external_import_profiles();
    if remote.is_empty() {
        return Err("未在本机 Clash Verge 或兼容配置目录中找到远程订阅链接".to_string());
    }
    let existing = load_subscription_records();
    let mut sync_ids = Vec::new();
    for prof in &remote {
        if let Some(ex) = existing.iter().find(|e| e.url == prof.url) {
            if ex.node_count == 0
                || !subscription_yaml_cache_path(&ex.id).exists()
                || ex.total_bytes.is_none()
            {
                let _ = try_seed_subscription_from_verge_profiles(&ex.id, &remote, None);
                sync_ids.push(ex.id.clone());
            }
            continue;
        }
        let rec = upsert_subscription_record(SaveSubscriptionInput {
            id: None,
            name: prof.name.clone(),
            url: Some(prof.url.clone()),
            user_agent: prof.user_agent.clone(),
            update_interval_hours: Some(12),
            enabled: Some(true),
        })?;
        let _ = try_seed_subscription_from_verge_profiles(&rec.id, &remote, None);
        sync_ids.push(rec.id);
    }
    promote_healthy_active_subscription_if_needed(&remote);
    Ok(sync_ids)
}

pub fn load_cached_subscription_yaml(sub_id: &str) -> Result<Value, String> {
    let path = subscription_yaml_cache_path(sub_id);
    let raw = fs::read_to_string(&path)
        .map_err(|_| "该订阅尚未拉取节点缓存，请先点击「更新订阅」".to_string())?;
    serde_yaml::from_str(&raw).map_err(|_| "解析本地订阅缓存 YAML 失败".to_string())
}
