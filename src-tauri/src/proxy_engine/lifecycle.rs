pub use super::snapshot::{
    build_proxy_engine_snapshot, get_last_engine_error, set_last_engine_error,
};
use super::active_engine::is_native_concord_active;
use super::arbiter::{
    detect_verge_takeover, detect_verge_takeover_cached, handoff_from_native_to_verge,
    handoff_from_verge_to_system_default, invalidate_verge_takeover_cache, probe_current_phase,
    ArbiterPhase,
};
use super::binary_mgr::{effective_concord_bin_for_precheck, effective_geo_workdir, has_geosite_in_dir};
use super::daemon::{
    cleanup_legacy_guardian_agent_if_present, ensure_daemon_ready_and_reload,
    hot_reload_concord_payload, is_daemon_loaded, stop_daemon_to_zero_mb,
    switch_daemon_to_idle_sleep, wake_daemon_via_nethelper_if_needed,
};
use super::engine_notice::AccessModeOutcome;
use super::overlay::build_overlay_groups;
use super::region_fence::is_pseudo_info_node;
use super::restore::restore_system_default;
use super::snapshot::{cached_environment, effective_bridge_config};
use super::subscription::{load_cached_subscription_yaml, load_subscription_records};
use super::synthesizer::{load_user_rules, synthesize_concord_yaml, SynthesisParams};
use super::sysproxy::{enable_system_proxy_for_all_physical, restore_services_proxy};
use super::types::{
    load_engine_prefs, load_engine_state, load_or_create_controller_secret, mode_uses_sysproxy,
    mode_uses_tun, now_utc_iso, save_engine_prefs, save_engine_state, EngineStateFile,
    ProxyEngineSnapshot, AI_GROUP,
};
use super::validator::{commit_validated_yaml_as_lkg, validate_yaml_with_concord};
use crate::loopback_http::loopback_http_request;
use crate::mihomo_transport::{encode_path_segment, mihomo_request};
use crate::security::validate_clash_mode;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

static EXIT_CLEANUP_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static EXIT_CLEANUP_DONE: AtomicBool = AtomicBool::new(false);
/// Digest of the last YAML pushed to Concord and last YAML validated by `concord -t`.
static LAST_APPLIED_DIGEST: Mutex<Option<u64>> = Mutex::new(None);
static LAST_VALIDATED_DIGEST: Mutex<Option<u64>> = Mutex::new(None);

pub fn is_exit_cleanup_done() -> bool {
    EXIT_CLEANUP_DONE.load(Ordering::SeqCst)
}

fn yaml_digest(yaml: &str) -> u64 {
    let mut h = DefaultHasher::new();
    yaml.hash(&mut h);
    h.finish()
}

fn record_applied(yaml: &str) {
    if let Ok(mut g) = LAST_APPLIED_DIGEST.lock() {
        *g = Some(yaml_digest(yaml));
    }
}

fn last_applied_matches(yaml: &str) -> bool {
    LAST_APPLIED_DIGEST
        .lock()
        .map(|g| *g == Some(yaml_digest(yaml)))
        .unwrap_or(false)
}

/// Returns `Some(live_tun_enabled)` when Concord is running our 智绘矩阵 overlay (`🤖 AI` group present).
fn live_overlay_tun_state(ctrl_addr: &str, secret: &str) -> Option<bool> {
    let timeout = Duration::from_millis(600);
    let (200, body) = loopback_http_request(ctrl_addr, Some(secret), "GET", "/configs", None, timeout).ok()?? else {
        return None;
    };
    let tun_live = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("tun").and_then(|t| t.get("enable")).and_then(|e| e.as_bool()))
        .unwrap_or(false);
    let ai_path = encode_path_segment(AI_GROUP).ok()?;
    matches!(
        loopback_http_request(ctrl_addr, Some(secret), "GET", &format!("/proxies/{}", ai_path), None, timeout),
        Ok(Some((200, _)))
    )
    .then_some(tun_live)
}

fn live_overlay_matches(ctrl_addr: &str, secret: &str, tun_enabled: bool) -> bool {
    live_overlay_tun_state(ctrl_addr, secret) == Some(tun_enabled)
}

/// Fast-path hot TUN toggle via `PATCH /configs` (~10ms, zero YAML reload, zero connection drop).
fn try_hot_patch_tun(ctrl_addr: &str, secret: &str, want_tun: bool) -> bool {
    if LAST_APPLIED_DIGEST.lock().map(|g| g.is_none()).unwrap_or(true) {
        return false;
    }
    let Some(cur_tun) = live_overlay_tun_state(ctrl_addr, secret) else {
        return false;
    };
    if cur_tun == want_tun {
        return true;
    }
    let payload = serde_json::json!({ "tun": { "enable": want_tun } }).to_string();
    let patched = matches!(
        loopback_http_request(
            ctrl_addr,
            Some(secret),
            "PATCH",
            "/configs",
            Some(payload.as_bytes()),
            Duration::from_millis(1200),
        ),
        Ok(Some((200 | 204, _)))
    );
    patched && live_overlay_tun_state(ctrl_addr, secret) == Some(want_tun)
}

fn synthesize_and_precheck_for_mode(access_mode: &str) -> Result<String, String> {
    let prefs = load_engine_prefs();
    let records = load_subscription_records();
    let sub_id = prefs
        .active_subscription_id
        .clone()
        .filter(|id| records.iter().any(|r| &r.id == id))
        .or_else(|| records.first().map(|r| r.id.clone()))
        .ok_or_else(|| "请先添加或导入至少一个代理订阅".to_string())?;
    let sub_doc = load_cached_subscription_yaml(&sub_id)?;

    let secret = load_or_create_controller_secret()?;
    let user_rules = load_user_rules();
    let (net, ts) = cached_environment();
    let bridge_cfg = effective_bridge_config(&net);
    let geo_workdir = effective_geo_workdir();
    let params = SynthesisParams {
        subscription_doc: &sub_doc,
        mixed_port: prefs.mixed_port,
        controller_port: prefs.controller_port,
        controller_secret: &secret,
        tun_enabled: mode_uses_tun(access_mode),
        outbound_mode: &prefs.last_outbound_mode,
        ai_region: &prefs.ai_region,
        bridge_cfg: &bridge_cfg,
        detected_dhcp_dns: &net.detected_internal_dns,
        user_rules: &user_rules,
        has_geosite: has_geosite_in_dir(&geo_workdir),
        tailscale_iface: ts.interface.as_deref().filter(|_| ts.running),
    };
    let yaml = synthesize_concord_yaml(&params)?;
    let digest = yaml_digest(&yaml);
    let already_validated = LAST_VALIDATED_DIGEST
        .lock()
        .map(|g| *g == Some(digest))
        .unwrap_or(false);
    if !already_validated {
        let report = validate_yaml_with_concord(&effective_concord_bin_for_precheck(), &geo_workdir, &yaml)?;
        if !report.valid {
            return Err(format!(
                "Concord 配置预检未通过: {}",
                report.error.unwrap_or_else(|| "未知错误".to_string())
            ));
        }
        if let Ok(mut g) = LAST_VALIDATED_DIGEST.lock() {
            *g = Some(digest);
        }
        commit_validated_yaml_as_lkg(&yaml)?;
    }
    Ok(yaml)
}

/// Keeps the installed Concord daemon serving `127.0.0.1:<mixed_port>` (`tun.enable: false`, no system
/// proxy) while "off", so Hermes / CLI tools pinned to the port keep working even when Clash Verge
/// is active on another port (e.g. `7897`). Skips only when an external process collides on our own ports.
pub fn try_arm_local_standby_port() -> bool {
    let prefs = load_engine_prefs();
    let port_collides = detect_verge_takeover_cached(prefs.mixed_port, prefs.controller_port)
        .is_some_and(|c| {
            c.verge_ports_listening.contains(&prefs.mixed_port)
                || c.verge_ports_listening.contains(&prefs.controller_port)
        });
    if !prefs.keep_silent_port_on_off || !is_daemon_loaded() || port_collides {
        return false;
    }
    let Ok(secret) = load_or_create_controller_secret() else {
        return false;
    };
    let ctrl_addr = format!("127.0.0.1:{}", prefs.controller_port);
    let Ok(yaml) = synthesize_and_precheck_for_mode("off") else {
        return false;
    };
    if last_applied_matches(&yaml) && live_overlay_matches(&ctrl_addr, &secret, false) {
        return true;
    }
    let _ = wake_daemon_via_nethelper_if_needed(prefs.controller_port, &secret);
    let ok = hot_reload_concord_payload(&ctrl_addr, &secret, &yaml).is_ok();
    if ok {
        record_applied(&yaml);
    }
    ok
}

pub fn reload_concord_if_running_or_standby() -> Result<(), String> {
    let state = load_engine_state();
    if state.owner == "native" && state.access_mode != "off" {
        synthesize_validate_and_reload_running()?;
    } else {
        let _ = try_arm_local_standby_port();
    }
    Ok(())
}

/// Re-applies the synthesized config to the running core. Skips the reload entirely when the YAML is
/// byte-identical to what is already live, so routine refreshes never disturb active connections.
pub fn reload_running_config(force: bool) -> Result<String, String> {
    let state = load_engine_state();
    if state.owner != "native" || state.access_mode == "off" {
        return Err("原生 Concord 内核当前未启用".to_string());
    }
    let yaml = synthesize_and_precheck_for_mode(&state.access_mode)?;
    let secret = load_or_create_controller_secret()?;
    let ctrl_addr = format!("127.0.0.1:{}", state.controller_port);
    if !force && last_applied_matches(&yaml) && live_overlay_matches(&ctrl_addr, &secret, mode_uses_tun(&state.access_mode)) {
        set_last_engine_error(None);
        return Ok("配置未变化，保持现有连接不重载".to_string());
    }
    hot_reload_concord_payload(&ctrl_addr, &secret, &yaml)?;
    ensure_global_group_exit(&ctrl_addr, &secret);
    record_applied(&yaml);
    set_last_engine_error(None);
    Ok("新配置已通过预检并热加载生效".to_string())
}

/// Ensures Concord's built-in `GLOBAL` selector never stays on its startup default `DIRECT`
/// (or a pseudo quota-info entry), so switching outbound mode to `global` immediately proxies traffic.
pub(crate) fn ensure_global_group_exit(ctrl_addr: &str, secret: &str) {
    let Ok(Some((200, body))) =
        loopback_http_request(ctrl_addr, Some(secret), "GET", "/proxies/GLOBAL", None, Duration::from_secs(2))
    else { return };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) else { return };
    let now = val.get("now").and_then(|v| v.as_str()).unwrap_or("").trim();
    if !now.is_empty() && !matches!(now, "DIRECT" | "REJECT") && !is_pseudo_info_node(now) {
        return;
    }
    let all: Vec<&str> = val
        .get("all")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();
    let prefs = load_engine_prefs();
    let active_id = prefs.active_subscription_id.or_else(|| load_subscription_records().into_iter().next().map(|r| r.id));
    let preferred_main = active_id
        .as_deref()
        .and_then(|id| load_cached_subscription_yaml(id).ok())
        .and_then(|doc| build_overlay_groups(&doc, &prefs.ai_region).ok())
        .map(|ov| ov.main_group);
    let target = preferred_main
        .as_deref()
        .filter(|m| all.contains(m))
        .or_else(|| all.iter().copied().find(|m| !matches!(*m, "DIRECT" | "REJECT") && !is_pseudo_info_node(m)));
    if let Some(name) = target {
        let payload = serde_json::json!({ "name": name }).to_string();
        let _ = loopback_http_request(ctrl_addr, Some(secret), "PUT", "/proxies/GLOBAL", Some(payload.as_bytes()), Duration::from_secs(2));
    }
}

pub fn synthesize_validate_and_reload_running() -> Result<String, String> {
    reload_running_config(false)
}

fn sync_sysproxy_and_save_state(mode: &str, secret: &str) -> Result<(), String> {
    let prefs = load_engine_prefs();
    let prev = load_engine_state();
    let want_sysproxy = mode_uses_sysproxy(mode);
    let (touched, orig_bypass) = if want_sysproxy {
        if prev.owner == "native"
            && mode_uses_sysproxy(&prev.access_mode)
            && !prev.touched_services.is_empty()
            && prev.mixed_port == prefs.mixed_port
        {
            (prev.touched_services, prev.original_bypass_by_service)
        } else {
            let (net, _) = cached_environment();
            let bcfg = effective_bridge_config(&net);
            enable_system_proxy_for_all_physical(
                prefs.mixed_port,
                &bcfg.internal_domains,
                &bcfg.exclude_cidrs,
                bcfg.tailscale_coexistence,
                &prev.original_bypass_by_service,
            )
            .inspect_err(|_| {
                if !mode_uses_tun(mode) {
                    let _ = switch_daemon_to_idle_sleep(prefs.controller_port, secret);
                }
            })?
        }
    } else {
        if !prev.touched_services.is_empty() {
            let _ = restore_services_proxy(&prev.touched_services, &prev.original_bypass_by_service);
        }
        (Vec::new(), HashMap::new())
    };
    save_engine_state(&EngineStateFile {
        owner: if mode == "off" { "none" } else { "native" }.to_string(),
        access_mode: mode.to_string(),
        core_pid: None,
        zhihui_matrix_pid: Some(std::process::id()),
        mixed_port: prefs.mixed_port,
        controller_port: prefs.controller_port,
        touched_services: touched,
        original_bypass_by_service: orig_bypass,
        started_at: if mode == "off" { String::new() } else { now_utc_iso() },
    })
}

/// Instant, orthogonal mode switch (`off` / `sysproxy` [only sysproxy] / `tun` [only TUN] / `hybrid` [both]).
pub fn apply_desired_access_mode(raw_mode: &str, persist_pref: bool) -> Result<AccessModeOutcome, String> {
    let mode = raw_mode.trim().to_lowercase();
    if !matches!(mode.as_str(), "off" | "sysproxy" | "tun" | "hybrid") {
        return Err(format!("不支持的接入模式: {}", raw_mode));
    }
    let mut outcome = AccessModeOutcome::default();
    let mut prefs = load_engine_prefs();
    let prev_state = load_engine_state();
    let was_tun = prev_state.owner == "native" && mode_uses_tun(&prev_state.access_mode);
    if persist_pref {
        prefs.last_access_mode = mode.clone();
        let _ = save_engine_prefs(&prefs);
    }

    let secret = load_or_create_controller_secret()?;
    let ctrl_addr = format!("127.0.0.1:{}", prefs.controller_port);

    if mode == "off" {
        sync_sysproxy_and_save_state("off", &secret)?;
        if prefs.keep_silent_port_on_off {
            if !try_hot_patch_tun(&ctrl_addr, &secret, false) {
                let _ = try_arm_local_standby_port();
            }
        } else if stop_daemon_to_zero_mb(prefs.controller_port, &secret).is_err() {
            let _ = switch_daemon_to_idle_sleep(prefs.controller_port, &secret);
        }
        if was_tun {
            std::thread::spawn(|| {
                let _ = crate::net_first_aid::flush_system_dns_cache_pub();
            });
        }
        invalidate_verge_takeover_cache();
        set_last_engine_error(None);
        return Ok(outcome);
    }

    let already_native = prev_state.owner == "native" && prev_state.access_mode != "off";
    if !already_native && detect_verge_takeover_cached(prefs.mixed_port, prefs.controller_port).is_some() {
        if !persist_pref {
            let msg = "检测到外部 Clash Verge 正在运行，已暂停自动接管".to_string();
            set_last_engine_error(Some(msg.clone()));
            return Err(msg);
        }
        handoff_from_verge_to_system_default()?;
        outcome.verge_handed_off = true;
    }

    let want_tun = mode_uses_tun(&mode);
    if !try_hot_patch_tun(&ctrl_addr, &secret, want_tun) {
        let yaml = synthesize_and_precheck_for_mode(&mode)?;
        outcome.daemon_deployed =
            ensure_daemon_ready_and_reload(&yaml, prefs.mixed_port, prefs.controller_port, &secret)
                .inspect_err(|e| set_last_engine_error(Some(e.clone())))?;
        ensure_global_group_exit(&ctrl_addr, &secret);
        record_applied(&yaml);
    }
    sync_sysproxy_and_save_state(&mode, &secret).inspect_err(|e| set_last_engine_error(Some(e.clone())))?;
    if was_tun && !want_tun {
        std::thread::spawn(|| {
            let _ = crate::net_first_aid::flush_system_dns_cache_pub();
        });
    }
    invalidate_verge_takeover_cache();
    set_last_engine_error(None);
    Ok(outcome)
}

/// Outbound mode is a pure hot `PATCH /configs`: no reload, no connection purge, no Fake-IP flush.
pub fn set_outbound_mode(raw_mode: &str) -> Result<ProxyEngineSnapshot, String> {
    let mode = validate_clash_mode(raw_mode)?;
    if is_native_concord_active() {
        super::active_engine::switch_native_outbound_mode(&mode)?;
    } else {
        let mut prefs = load_engine_prefs();
        prefs.last_outbound_mode = mode;
        save_engine_prefs(&prefs)?;
        let _ = try_arm_local_standby_port();
    }
    Ok(build_proxy_engine_snapshot())
}

pub fn switch_active_subscription_sync(sub_id: &str) -> Result<ProxyEngineSnapshot, String> {
    if !load_subscription_records().iter().any(|r| r.id == sub_id) {
        return Err("未找到目标订阅".to_string());
    }
    let mut prefs = load_engine_prefs();
    let prev_id = prefs.active_subscription_id.clone();
    prefs.active_subscription_id = Some(sub_id.to_string());
    save_engine_prefs(&prefs)?;
    if let Err(err) = reload_concord_if_running_or_standby() {
        prefs.active_subscription_id = prev_id;
        let _ = save_engine_prefs(&prefs);
        return Err(err);
    }
    Ok(build_proxy_engine_snapshot())
}

/// Selects a member of any group (`PUT /proxies/{group}`), or clears the manual pin of an
/// auto-failover group (`DELETE`). Never reloads the config or touches existing connections.
pub fn select_group_node(group_name: &str, node_name: Option<&str>) -> Result<ProxyEngineSnapshot, String> {
    let path = format!("/proxies/{}", encode_path_segment(group_name)?);
    match node_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(target) => {
            mihomo_request("PUT", &path, Some(&serde_json::json!({ "name": target }).to_string()), "3")?;
        }
        None => {
            mihomo_request("DELETE", &path, None, "3")?;
        }
    }
    Ok(build_proxy_engine_snapshot())
}

pub fn resolve_conflict_choice(keep: &str) -> Result<ProxyEngineSnapshot, String> {
    match keep.trim().to_lowercase().as_str() {
        "native" => {
            handoff_from_verge_to_system_default()?;
            let prefs = load_engine_prefs();
            let target = if prefs.last_access_mode == "off" { "sysproxy".to_string() } else { prefs.last_access_mode };
            apply_desired_access_mode(&target, true)?;
        }
        "verge" => {
            handoff_from_native_to_verge()?;
            let mut prefs = load_engine_prefs();
            prefs.last_access_mode = "off".to_string();
            let _ = save_engine_prefs(&prefs);
            set_last_engine_error(None);
        }
        other => return Err(format!("未知的冲突处理选项: {}", other)),
    }
    Ok(build_proxy_engine_snapshot())
}

pub fn on_full_app_exit() {
    if EXIT_CLEANUP_DONE.load(Ordering::SeqCst) || EXIT_CLEANUP_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = load_engine_state();
    if state.owner == "native" && state.access_mode != "off" {
        let _ = restore_system_default(false);
    } else if let Ok(secret) = load_or_create_controller_secret() {
        if stop_daemon_to_zero_mb(state.controller_port, &secret).is_err() {
            let _ = switch_daemon_to_idle_sleep(state.controller_port, &secret);
        }
    }
    EXIT_CLEANUP_DONE.store(true, Ordering::SeqCst);
}

pub fn request_full_quit(app: &AppHandle) {
    on_full_app_exit();
    app.exit(0);
}

/// One-shot startup initializer: restore last mode (or arm the standby port). No background probes.
pub fn spawn_startup_and_supervisor(app: AppHandle) {
    std::thread::spawn(move || {
        super::daemon_health::register_deploy_progress_app(&app);
        std::thread::sleep(Duration::from_millis(250));
        cleanup_legacy_guardian_agent_if_present();

        let (initial_phase, initial_conflict) = probe_current_phase();
        if initial_phase == ArbiterPhase::Dirty {
            let _ = restore_system_default(false);
        }
        let prefs = load_engine_prefs();
        if prefs.last_access_mode != "off" {
            if let Some(conflict) = detect_verge_takeover(prefs.mixed_port, prefs.controller_port) {
                set_last_engine_error(Some("启动检测到 Clash Verge 正在运行，已暂停自动接管".to_string()));
                let _ = app.emit("proxy-engine-conflict", &conflict);
            } else if let Err(err) = apply_desired_access_mode(&prefs.last_access_mode, false) {
                let _ = restore_system_default(false);
                set_last_engine_error(Some(format!("启动恢复上次模式失败，已回退系统默认: {}", err)));
            }
        } else {
            if let Some(c) = initial_conflict {
                let _ = app.emit("proxy-engine-conflict", &c);
            }
            let _ = try_arm_local_standby_port();
        }
        let sys_snap = crate::collect_snapshot();
        crate::proxy_tray::update_tray_status_label(&app, &sys_snap);
        let _ = app.emit("proxy-engine-updated", true);
    });
}
