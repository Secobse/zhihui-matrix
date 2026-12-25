//! "网络急救": a handful of second-level checks plus one safe fix action, replacing the former
//! five-layer diagnostics engine. The fix never flushes Fake-IP and never drops all connections.
use super::lifecycle::{reload_running_config, try_arm_local_standby_port};
use super::region_fence::is_pseudo_info_node;
use super::snapshot::{effective_bridge_config, refresh_environment};
use super::synthesizer::effective_intranet_domains;
use super::types::{
    load_engine_prefs, load_engine_state, load_or_create_controller_secret, now_utc_iso,
    QuickCheckItem, QuickCheckReport, AI_GROUP,
};
use crate::loopback_http::loopback_http_request;
use crate::mihomo_transport::encode_path_segment;
use serde_json::Value;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const DELAY_URL: &str = "https%3A%2F%2Fwww.gstatic.com%2Fgenerate_204";
const FAST_DELAY_TIMEOUT_MS: u32 = 2200;
const FAST_DELAY_WORKERS: usize = 24;

fn controller() -> Option<(String, String)> {
    let prefs = load_engine_prefs();
    let secret = load_or_create_controller_secret().ok()?;
    Some((format!("127.0.0.1:{}", prefs.controller_port), secret))
}

fn ctl_get(path: &str, timeout_ms: u64) -> Option<(u16, String)> {
    let (addr, secret) = controller()?;
    loopback_http_request(&addr, Some(&secret), "GET", path, None, Duration::from_millis(timeout_ms))
        .ok()
        .flatten()
}

fn item(id: &str, title: &str, status: &str, detail: String) -> QuickCheckItem {
    QuickCheckItem { id: id.to_string(), title: title.to_string(), status: status.to_string(), detail }
}

fn proxy_delay(name: &str, timeout_ms: u32) -> Result<u32, String> {
    let path = format!(
        "/proxies/{}/delay?url={}&timeout={}",
        encode_path_segment(name)?,
        DELAY_URL,
        timeout_ms
    );
    match ctl_get(&path, timeout_ms as u64 + 1500) {
        Some((200, body)) => serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.get("delay").and_then(Value::as_u64))
            .map(|d| d as u32)
            .ok_or_else(|| "延迟结果解析失败".to_string()),
        Some((_, body)) => Err(serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.get("message").and_then(Value::as_str).map(String::from))
            .unwrap_or_else(|| "测速失败".to_string())),
        None => Err("内核控制接口无响应".to_string()),
    }
}

fn egress_item(id: &str, title: &str, group: &str) -> QuickCheckItem {
    match proxy_delay(group, 5000) {
        Ok(ms) if ms < 1500 => item(id, title, "ok", format!("{} 可用 · {} ms", group, ms)),
        Ok(ms) => item(id, title, "warn", format!("{} 偏慢 · {} ms，可在策略组中换一个节点", group, ms)),
        Err(e) => item(id, title, "fail", format!("{} 不可用：{}", group, e)),
    }
}

fn tailscale_self_dns_name() -> Option<String> {
    let candidates = [
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "/opt/homebrew/bin/tailscale",
        "/usr/local/bin/tailscale",
    ];
    let bin = candidates.iter().find(|p| std::path::Path::new(p).exists())?;
    let out = Command::new(bin).args(["status", "--json"]).output().ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    v.get("Self")
        .and_then(|s| s.get("DNSName"))
        .and_then(Value::as_str)
        .map(|s| s.trim_end_matches('.').to_string())
        .filter(|s| s.ends_with(".ts.net"))
}

fn dns_item(id: &str, title: &str, name: &str) -> QuickCheckItem {
    let path = format!("/dns/query?name={}&type=A", name);
    let answer = ctl_get(&path, 4000).and_then(|(code, body)| {
        (code == 200).then_some(())?;
        let parsed = serde_json::from_str::<Value>(&body).ok()?;
        let arr = parsed.get("Answer")?.as_array()?;
        let a_rec = arr
            .iter()
            .find(|a| a.get("type").and_then(Value::as_u64) == Some(1))
            .and_then(|a| a.get("data").and_then(Value::as_str))
            .map(String::from);
        a_rec.or_else(|| {
            arr.iter()
                .filter_map(|a| a.get("data").and_then(Value::as_str).map(String::from))
                .next()
        })
    });
    match answer {
        Some(ip) if ip.parse::<std::net::Ipv4Addr>().ok().is_some_and(crate::network::is_fake_ipv4) => item(
            id,
            title,
            "warn",
            format!("{} → {}（检测到上游 Fake-IP 劫持）", name, ip),
        ),
        Some(ip) => item(id, title, "ok", format!("{} → {}", name, ip)),
        None => item(id, title, "fail", format!("{} 解析失败", name)),
    }
}

pub fn run_quick_check() -> QuickCheckReport {
    let prefs = load_engine_prefs();
    let state = load_engine_state();
    let active = state.owner == "native" && state.access_mode != "off";
    let mut items = Vec::new();

    let core_live = ctl_get("/version", 1200).map(|(c, _)| c == 200).unwrap_or(false);
    items.push(if core_live {
        let mode = if active { "已接管系统流量" } else { "代理关闭，仅保留本地端口" };
        item("core", "Concord 内核", "ok", format!("在线 · {} · 127.0.0.1:{}", mode, prefs.mixed_port))
    } else {
        item("core", "Concord 内核", "fail", "内核未响应，可点击「一键修复」重新拉起".to_string())
    });

    if core_live {
        let main_group = super::snapshot::build_proxy_engine_snapshot().main_group_name;
        if main_group.is_empty() {
            items.push(item("main", "默认出口", "skip", "未找到默认策略组".to_string()));
        } else {
            items.push(egress_item("main", "默认出口", &main_group));
        }
        items.push(egress_item("ai", "AI 出口", AI_GROUP));
        items.push(dns_item("domestic", "国内直连解析", "www.baidu.com"));
        let (net, ts) = refresh_environment();
        if ts.running {
            match tailscale_self_dns_name() {
                Some(name) => items.push(dns_item("tailscale", "Tailscale 域名", &name)),
                None => items.push(item("tailscale", "Tailscale 域名", "skip", "未能读取本机 MagicDNS 名称".to_string())),
            }
        }
        let cfg = effective_bridge_config(&net);
        let suffixes = effective_intranet_domains(&cfg);
        if !suffixes.is_empty() {
            items.push(item(
                "intranet",
                "公司内网",
                if net.detected_internal_dns.is_empty() { "warn" } else { "ok" },
                format!("{} 个内网后缀 · 内网 DNS {}", suffixes.len(), net.detected_internal_dns.join(", ")),
            ));
        }
    }

    let healthy = items.iter().all(|i| i.status != "fail");
    QuickCheckReport { checked_at: now_utc_iso(), items, healthy }
}

/// Safe repair: re-detect the network, flush the macOS resolver cache, re-apply the config (forced)
/// or re-arm the standby port, then re-check. Existing healthy connections are left untouched.
pub fn apply_quick_fix() -> QuickCheckReport {
    refresh_environment();
    let _ = crate::net_first_aid::flush_system_dns_cache_pub();
    let state = load_engine_state();
    if state.owner == "native" && state.access_mode != "off" {
        let _ = reload_running_config(true);
    } else {
        let _ = try_arm_local_standby_port();
    }
    run_quick_check()
}

fn is_non_network_entry(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_uppercase().as_str(),
        "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS"
    ) || is_pseudo_info_node(name)
}

fn probe_members_work_stealing(members: &[String], timeout_ms: u32) {
    let targets: Vec<&str> = members
        .iter()
        .map(String::as_str)
        .filter(|m| !is_non_network_entry(m))
        .collect();
    if targets.is_empty() {
        return;
    }
    let workers = targets.len().clamp(1, FAST_DELAY_WORKERS);
    let cursor = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            let cursor_ref = &cursor;
            let targets_ref = &targets;
            s.spawn(move || loop {
                let idx = cursor_ref.fetch_add(1, Ordering::Relaxed);
                if idx >= targets_ref.len() {
                    break;
                }
                let _ = proxy_delay(targets_ref[idx], timeout_ms);
            });
        }
    });
}

/// High-throughput lock-free delay test for a policy group or an individual node directly via `/proxies/{name}`.
pub fn test_target_delay_fast(target_name: &str) -> Result<(), String> {
    let encoded = encode_path_segment(target_name)?;
    let Some((code, body)) = ctl_get(&format!("/proxies/{}", encoded), 1200) else {
        return Err("内核控制接口无响应".to_string());
    };
    if code == 404 {
        return Err(format!("策略组或节点「{}」不存在", target_name));
    }
    let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let kind = parsed.get("type").and_then(Value::as_str).unwrap_or("");
    let all_members: Vec<String> = parsed
        .get("all")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();

    if all_members.is_empty() {
        if !is_non_network_entry(target_name) {
            let _ = proxy_delay(target_name, FAST_DELAY_TIMEOUT_MS);
        }
        return Ok(());
    }

    probe_members_work_stealing(&all_members, FAST_DELAY_TIMEOUT_MS);
    if matches!(kind, "Fallback" | "URLTest" | "LoadBalance") && all_members.len() <= 16 {
        let group_path = format!(
            "/group/{}/delay?url={}&timeout={}",
            encoded, DELAY_URL, FAST_DELAY_TIMEOUT_MS
        );
        let _ = ctl_get(&group_path, FAST_DELAY_TIMEOUT_MS as u64 + 1200);
    }
    Ok(())
}

pub fn test_group_delay(group_name: &str, members: &[String]) -> Result<(), String> {
    if members.is_empty() {
        return test_target_delay_fast(group_name);
    }
    probe_members_work_stealing(members, FAST_DELAY_TIMEOUT_MS);
    Ok(())
}
