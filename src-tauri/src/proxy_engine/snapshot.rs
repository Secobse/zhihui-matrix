use super::active_engine::{is_native_concord_active, native_controller_auth};
use super::arbiter::{probe_current_phase, ArbiterPhase};
use super::binary_mgr::inspect_concord_binary_status;
use super::daemon::is_daemon_controller_authenticated;
use super::daemon_health::{is_daemon_sleeping_zero_mb, HEALTH_ONLINE};
use super::engine_notice::take_engine_notices;
use super::overlay::{build_overlay_groups, OverlayGroups};
use super::region_fence::is_pseudo_info_node;
use super::subscription::{
    load_cached_subscription_yaml, load_subscription_records, to_public_info,
    try_seed_subscription_from_verge_profiles,
};
use super::synthesizer::{
    effective_intranet_domains, load_user_rules, resolve_static_intranet_dns, undo_backup_path,
    user_rules_path,
};
use super::types::{
    load_engine_prefs, load_engine_state, load_or_create_controller_secret,
    load_shared_bridge_config, now_utc_iso, proxy_root_dir, EnvironmentGuardStatus,
    ProxyEngineSnapshot, ProxyGroupRuntime, ProxyNodeItem, AI_GROUP,
};
use crate::clash_verge::verge_handoff::read_verge_remote_profiles;
use crate::clash_verge::{build_suggested_config, inspect_clash_verge};
use crate::mihomo_transport::mihomo_request;
use crate::models::{BridgeConfig, NetworkOverview, TailscaleStatus};
use serde_json::Value as JsonValue;
use serde_yaml::Value as YamlValue;
use std::net::{SocketAddr, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const ENV_CACHE_TTL: Duration = Duration::from_secs(45);
const GROUP_KINDS: [&str; 7] = ["Selector", "Fallback", "URLTest", "LoadBalance", "Relay", "Smart", "Compatible"];

fn last_error_slot() -> &'static Mutex<Option<String>> {
    static ERR: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    ERR.get_or_init(|| Mutex::new(None))
}

pub fn set_last_engine_error(err: Option<String>) {
    if let Ok(mut g) = last_error_slot().lock() {
        *g = err;
    }
}

pub fn get_last_engine_error() -> Option<String> {
    last_error_slot().lock().ok().and_then(|g| g.clone())
}

pub(crate) fn effective_bridge_config(net: &NetworkOverview) -> BridgeConfig {
    if let Some(saved) = load_shared_bridge_config() {
        return saved;
    }
    let clash = inspect_clash_verge();
    let hosts = crate::network::parse_etc_hosts();
    build_suggested_config(&clash, net, &hosts)
}

/// Network + Tailscale detection is a handful of `ifconfig`/`ipconfig` calls; cache it briefly so
/// UI refreshes stay cheap. Explicit actions (mode switch / quick fix) call `refresh_environment`.
fn env_cache() -> &'static Mutex<Option<(Instant, NetworkOverview, TailscaleStatus)>> {
    static CACHE: OnceLock<Mutex<Option<(Instant, NetworkOverview, TailscaleStatus)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

pub fn refresh_environment() -> (NetworkOverview, TailscaleStatus) {
    let net = crate::network::inspect_network();
    let ts = crate::tailscale_coexistence::detect_tailscale_status();
    if let Ok(mut g) = env_cache().lock() {
        *g = Some((Instant::now(), net.clone(), ts.clone()));
    }
    (net, ts)
}

pub fn cached_environment() -> (NetworkOverview, TailscaleStatus) {
    if let Ok(g) = env_cache().lock() {
        if let Some((at, net, ts)) = g.as_ref() {
            if at.elapsed() < ENV_CACHE_TTL {
                return (net.clone(), ts.clone());
            }
        }
    }
    refresh_environment()
}

fn fetch_live_proxies_json() -> Option<JsonValue> {
    let _ = native_controller_auth()?;
    let (_, body) = mihomo_request("GET", "/proxies", None, "2").ok()?;
    serde_json::from_str(&body).ok()
}

fn live_node(proxies: Option<&serde_json::Map<String, JsonValue>>, name: &str, is_group_name: bool) -> ProxyNodeItem {
    let entry = proxies.and_then(|m| m.get(name));
    let kind = entry
        .and_then(|e| e.get("type"))
        .and_then(JsonValue::as_str)
        .unwrap_or(if is_group_name { "Selector" } else { "" })
        .to_string();
    let last = entry
        .and_then(|e| e.get("history"))
        .and_then(JsonValue::as_array)
        .and_then(|h| h.last());
    let delay_ms = last
        .and_then(|l| l.get("delay"))
        .and_then(JsonValue::as_u64)
        .filter(|d| *d > 0)
        .map(|d| d as u32);
    let tested = last.is_some();
    let alive = entry
        .and_then(|e| e.get("alive"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(!tested || delay_ms.is_some());
    ProxyNodeItem {
        name: name.to_string(),
        is_group: is_group_name || GROUP_KINDS.contains(&kind.as_str()),
        kind,
        delay_ms,
        alive,
    }
}

fn group_role(name: &str, ov: &OverlayGroups) -> &'static str {
    if name == ov.main_group {
        "main"
    } else if name == AI_GROUP {
        "ai"
    } else if ov.region_groups.iter().any(|g| g == name) {
        "region"
    } else {
        "service"
    }
}

fn role_rank(role: &str) -> u8 {
    match role {
        "main" => 0,
        "ai" => 1,
        "region" => 2,
        _ => 3,
    }
}

/// Builds group/node runtime from the synthesized overlay, enriched with live controller data.
pub fn build_group_runtime(ov: &OverlayGroups, live: Option<&JsonValue>) -> Vec<ProxyGroupRuntime> {
    let proxies = live.and_then(|v| v.get("proxies")).and_then(JsonValue::as_object);
    let mut out: Vec<ProxyGroupRuntime> = ov
        .groups
        .iter()
        .filter_map(|g| {
            let name = g.get("name").and_then(YamlValue::as_str)?.to_string();
            let members: Vec<String> = g
                .get("proxies")
                .and_then(YamlValue::as_sequence)
                .map(|s| s.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let live_group = proxies.and_then(|m| m.get(&name));
            let read = |key: &str| {
                live_group
                    .and_then(|e| e.get(key))
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from)
            };
            Some(ProxyGroupRuntime {
                group_type: g.get("type").and_then(YamlValue::as_str).unwrap_or("select").to_string(),
                role: group_role(&name, ov).to_string(),
                now: read("now"),
                fixed: read("fixed"),
                members: members
                    .iter()
                    .map(|m| live_node(proxies, m, ov.group_names.contains(m)))
                    .collect(),
                name,
            })
        })
        .collect();
    out.sort_by_key(|g| role_rank(&g.role));
    out
}

fn build_live_global_group(
    ov: Option<&OverlayGroups>,
    live: Option<&JsonValue>,
) -> Option<ProxyGroupRuntime> {
    let proxies = live?.get("proxies")?.as_object()?;
    let entry = proxies.get("GLOBAL")?;
    let group_names = ov.map(|o| o.group_names.as_slice()).unwrap_or(&[]);
    let mut members: Vec<ProxyNodeItem> = entry
        .get("all")
        .and_then(JsonValue::as_array)?
        .iter()
        .filter_map(JsonValue::as_str)
        .filter(|m| !is_pseudo_info_node(m))
        .map(|m| live_node(Some(proxies), m, group_names.iter().any(|g| g == m)))
        .collect();
    members.sort_by_key(|m| !m.is_group);
    Some(ProxyGroupRuntime {
        name: "GLOBAL".to_string(),
        group_type: "select".to_string(),
        role: "main".to_string(),
        now: entry.get("now").and_then(JsonValue::as_str).map(String::from),
        fixed: None,
        members,
    })
}

fn is_local_port_listening(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

fn build_guard_status(mixed_port: u16) -> EnvironmentGuardStatus {
    let (net, ts) = cached_environment();
    let cfg = effective_bridge_config(&net);
    let bridge_prev = undo_backup_path(&proxy_root_dir().join("bridge_config.json"));
    EnvironmentGuardStatus {
        intranet_suffixes: effective_intranet_domains(&cfg),
        intranet_dns: resolve_static_intranet_dns(&cfg, &net.detected_internal_dns),
        tailscale_running: ts.running,
        tailscale_iface: ts.interface,
        tailscale_ip: ts.ipv4,
        standby_port_listening: is_local_port_listening(mixed_port),
        can_undo_rule_change: undo_backup_path(&user_rules_path()).exists() || bridge_prev.exists(),
    }
}

fn seed_empty_subscriptions_from_verge() {
    if !load_subscription_records().iter().any(|r| r.node_count == 0) {
        return;
    }
    let verge_profiles = read_verge_remote_profiles();
    if verge_profiles.is_empty() {
        return;
    }
    for rec in load_subscription_records().into_iter().filter(|r| r.node_count == 0) {
        let _ = try_seed_subscription_from_verge_profiles(&rec.id, &verge_profiles, Some("HTTP 404 限时订阅快照"));
    }
}

pub fn build_proxy_engine_snapshot() -> ProxyEngineSnapshot {
    seed_empty_subscriptions_from_verge();
    let state = load_engine_state();
    let prefs = load_engine_prefs();
    let records = load_subscription_records();
    let active_sub_id = prefs
        .active_subscription_id
        .clone()
        .filter(|id| records.iter().any(|r| &r.id == id))
        .or_else(|| records.first().map(|r| r.id.clone()));
    let overlay = active_sub_id
        .as_deref()
        .and_then(|id| load_cached_subscription_yaml(id).ok())
        .and_then(|doc| build_overlay_groups(&doc, &prefs.ai_region).ok());

    let (phase, conflict) = probe_current_phase();
    let mut binary = inspect_concord_binary_status();
    let secret_opt = load_or_create_controller_secret().ok();
    let ctrl_authed = secret_opt
        .as_deref()
        .map(|s| is_daemon_controller_authenticated(prefs.controller_port, s))
        .unwrap_or(false);
    #[cfg(target_os = "macos")]
    let helper_authed = secret_opt
        .as_deref()
        .map(|s| super::nethelper::is_nethelper_authenticated(prefs.controller_port, s))
        .unwrap_or(false);
    #[cfg(not(target_os = "macos"))]
    let helper_authed = false;
    if is_daemon_sleeping_zero_mb(binary.tun_daemon_installed, ctrl_authed, helper_authed, &state.access_mode) {
        binary.tun_daemon_running = true;
        binary.daemon_health = HEALTH_ONLINE.to_string();
        binary.daemon_last_error = None;
    }

    let live_json = if phase == ArbiterPhase::NativeActive {
        fetch_live_proxies_json()
    } else {
        None
    };
    let core_running = live_json.is_some() || is_native_concord_active();
    let mut groups = overlay
        .as_ref()
        .map(|ov| build_group_runtime(ov, live_json.as_ref()))
        .unwrap_or_default();
    if prefs.last_outbound_mode == "global" {
        if let Some(g) = build_live_global_group(overlay.as_ref(), live_json.as_ref()) {
            groups.insert(0, g);
        }
    }

    ProxyEngineSnapshot {
        phase: phase.as_str().to_string(),
        owner: state.owner,
        access_mode: if core_running { state.access_mode } else { "off".to_string() },
        desired_access_mode: prefs.last_access_mode,
        outbound_mode: prefs.last_outbound_mode,
        active_subscription_id: active_sub_id,
        subscriptions: records.iter().map(to_public_info).collect(),
        user_rules: load_user_rules(),
        binary,
        core_running,
        core_pid: state.core_pid,
        mixed_port: prefs.mixed_port,
        controller_port: prefs.controller_port,
        conflict,
        main_group_name: overlay.as_ref().map(|o| o.main_group.clone()).unwrap_or_default(),
        ai_group_name: AI_GROUP.to_string(),
        groups,
        guard: build_guard_status(prefs.mixed_port),
        last_error: get_last_engine_error(),
        updated_at: now_utc_iso(),
        notices: take_engine_notices(),
        action_message: None,
    }
}
