use super::daemon::switch_daemon_to_idle_sleep;
use super::sysproxy::restore_services_proxy;
use super::types::{
    load_engine_state, load_or_create_controller_secret, now_utc_iso, save_engine_state,
    ArbiterConflictInfo, EngineStateFile,
};
use crate::clash_verge::inspect_clash_verge;
use crate::clash_verge::verge_handoff::{
    quit_clash_verge_gracefully, read_verge_guard_and_port_info,
};
use crate::net_first_aid::inspect_system_proxy;
use std::collections::HashMap;
use std::process::Command;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArbiterPhase {
    SystemDefault,
    NativeActive,
    VergeActive,
    Conflict,
    Dirty,
}

impl ArbiterPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SystemDefault => "system_default",
            Self::NativeActive => "native_active",
            Self::VergeActive => "verge_active",
            Self::Conflict => "conflict",
            Self::Dirty => "dirty",
        }
    }
}

/// Pure deterministic arbiter state evaluator (100% unit-testable without OS side effects).
pub fn evaluate_arbiter_phase(
    state_owner: &str,
    state_access_mode: &str,
    native_controller_alive: bool,
    verge_takeover_detected: bool,
) -> ArbiterPhase {
    if state_owner == "native" && state_access_mode != "off" {
        if !native_controller_alive {
            return ArbiterPhase::Dirty;
        }
        if verge_takeover_detected {
            return ArbiterPhase::Conflict;
        }
        return ArbiterPhase::NativeActive;
    }
    if verge_takeover_detected {
        return ArbiterPhase::VergeActive;
    }
    ArbiterPhase::SystemDefault
}

fn extract_loopback_port(endpoint: Option<&str>) -> Option<u16> {
    let ep = endpoint?.trim();
    if !(ep.starts_with("127.0.0.1:")
        || ep.starts_with("localhost:")
        || ep.starts_with("[::1]:"))
    {
        return None;
    }
    let (_, port_str) = ep.rsplit_once(':')?;
    port_str.parse::<u16>().ok()
}

fn scan_listening_tcp_ports() -> Vec<(String, u16)> {
    let Ok(out) = Command::new("lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "cn"])
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut cur_cmd = String::new();
    let mut items = Vec::new();
    for line in text.lines() {
        if let Some(cmd) = line.strip_prefix('c') {
            cur_cmd = cmd.to_string();
        } else if let Some(addr) = line.strip_prefix('n') {
            if let Some((_, port_str)) = addr.rsplit_once(':') {
                if let Ok(port) = port_str.parse::<u16>() {
                    items.push((cur_cmd.clone(), port));
                }
            }
        }
    }
    items
}

/// Detects whether Clash Verge / `verge-mihomo` currently owns any process, port, or loopback system proxy
/// (never misclassifying Tailscale/WireGuard `utun` interfaces as proxy conflicts).
pub fn detect_verge_takeover(
    own_mixed_port: u16,
    own_ctrl_port: u16,
) -> Option<ArbiterConflictInfo> {
    let (auto_launch, proxy_guard, verge_candidate_ports) = read_verge_guard_and_port_info();
    let listeners = scan_listening_tcp_ports();

    let mut verge_process_running = false;
    let mut verge_ports_listening = Vec::new();
    let mut reasons = Vec::new();

    for (process_name, port) in &listeners {
        let pname = process_name.to_lowercase();
        if pname.contains("verge-mihomo")
            || pname.contains("clash-verge")
            || pname == "verge"
            || pname == "mihomo"
        {
            verge_process_running = true;
            if !verge_ports_listening.contains(port) {
                verge_ports_listening.push(*port);
            }
        } else if verge_candidate_ports.contains(port)
            && *port != own_mixed_port
            && *port != own_ctrl_port
            && !pname.contains("concord")
            && !verge_ports_listening.contains(port)
        {
            verge_ports_listening.push(*port);
        }
    }

    let clash_status = inspect_clash_verge();
    if clash_status.mihomo_running {
        verge_process_running = true;
        reasons.push("检测到 Clash Verge Mihomo 控制接口在线".to_string());
    }
    if let Some(ext_state) = crate::app_paths::readonly_legacy_pulsedeck_dir()
        .and_then(|d| std::fs::read_to_string(d.join("proxy/engine_state.json")).ok())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
    {
        let ext_active = ext_state.get("owner").and_then(|v| v.as_str()) == Some("native")
            && ext_state.get("accessMode").and_then(|v| v.as_str()).unwrap_or("off") != "off";
        let ext_ctrl = ext_state.get("controllerPort").and_then(|v| v.as_u64()).unwrap_or(19090) as u16;
        if ext_active && ext_ctrl != own_ctrl_port && listeners.iter().any(|(_, p)| *p == ext_ctrl) {
            verge_process_running = true;
            if !verge_ports_listening.contains(&ext_ctrl) {
                verge_ports_listening.push(ext_ctrl);
            }
            reasons.push(format!("检测到外部同源 Concord 守护正在接管网络 (控制端口 {})", ext_ctrl));
        }
    }
    if verge_process_running && reasons.is_empty() {
        reasons.push("检测到 verge-mihomo / Clash Verge 进程正在监听端口".to_string());
    }
    if !verge_ports_listening.is_empty() {
        let ports_str = verge_ports_listening
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        reasons.push(format!("外部代理端口处于监听中：{}", ports_str));
    }

    let sp = inspect_system_proxy();
    let mut verge_system_proxy_endpoint = None;
    for (enabled, srv) in [
        (sp.http_enabled, sp.http_server.as_deref()),
        (sp.https_enabled, sp.https_server.as_deref()),
        (sp.socks_enabled, sp.socks_server.as_deref()),
    ] {
        if enabled {
            if let Some(port) = extract_loopback_port(srv) {
                if port != own_mixed_port {
                    verge_system_proxy_endpoint = srv.map(String::from);
                    reasons.push(format!(
                        "macOS 系统代理指向非 智绘矩阵 本地端口 ({})",
                        srv.unwrap_or("127.0.0.1")
                    ));
                    break;
                }
            }
        }
    }

    if reasons.is_empty() {
        return None;
    }

    Some(ArbiterConflictInfo {
        detected_at: now_utc_iso(),
        reasons,
        verge_process_running,
        verge_ports_listening,
        verge_system_proxy_endpoint,
        verge_auto_launch_enabled: auto_launch,
        verge_proxy_guard_enabled: proxy_guard,
    })
}

type TakeoverCacheSlot = Option<(std::time::Instant, u16, u16, Option<ArbiterConflictInfo>)>;

fn takeover_cache() -> &'static std::sync::Mutex<TakeoverCacheSlot> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<TakeoverCacheSlot>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn invalidate_verge_takeover_cache() {
    if let Ok(mut g) = takeover_cache().lock() {
        *g = None;
    }
}

pub fn detect_verge_takeover_cached(
    own_mixed_port: u16,
    own_ctrl_port: u16,
) -> Option<ArbiterConflictInfo> {
    const TTL: Duration = Duration::from_secs(4);
    if let Ok(g) = takeover_cache().lock() {
        if let Some((at, mp, cp, cached)) = g.as_ref() {
            if *mp == own_mixed_port && *cp == own_ctrl_port && at.elapsed() < TTL {
                return cached.clone();
            }
        }
    }
    let fresh = detect_verge_takeover(own_mixed_port, own_ctrl_port);
    if let Ok(mut g) = takeover_cache().lock() {
        *g = Some((std::time::Instant::now(), own_mixed_port, own_ctrl_port, fresh.clone()));
    }
    fresh
}

pub fn probe_current_phase() -> (ArbiterPhase, Option<ArbiterConflictInfo>) {
    let state = load_engine_state();
    let native_alive = super::active_engine::is_native_concord_active();
    let conflict = detect_verge_takeover_cached(state.mixed_port, state.controller_port);
    let phase = evaluate_arbiter_phase(
        &state.owner,
        &state.access_mode,
        native_alive,
        conflict.is_some(),
    );
    (phase, conflict)
}

/// User chose "切换到 智绘矩阵 (退出 Clash Verge)" during conflict resolution.
/// Strictly quits Clash Verge without mutating `verge.yaml`, then transitions via SystemDefault.
pub fn handoff_from_verge_to_system_default() -> Result<(), String> {
    quit_clash_verge_gracefully();
    invalidate_verge_takeover_cache();

    let state = load_engine_state();
    for _ in 0..12 {
        thread::sleep(Duration::from_millis(300));
        if detect_verge_takeover(state.mixed_port, state.controller_port).is_none() {
            break;
        }
    }
    invalidate_verge_takeover_cache();

    let report = super::restore::restore_system_default(false);
    if !report.success && !report.requires_dns_confirm {
        return Err(format!("切换到系统默认中间态校验未通过：{}", report.message));
    }
    Ok(())
}

/// User chose "保留 Clash Verge" during conflict resolution:
/// Switches Concord daemon to idle sleep and revokes 智绘矩阵's touched system proxies.
pub fn handoff_from_native_to_verge() -> Result<(), String> {
    let state = load_engine_state();
    if !state.touched_services.is_empty() {
        let _ = restore_services_proxy(
            &state.touched_services,
            &state.original_bypass_by_service,
        );
    }
    if let Ok(secret) = load_or_create_controller_secret() {
        let _ = switch_daemon_to_idle_sleep(state.controller_port, &secret);
    }
    let next = EngineStateFile {
        owner: "verge".to_string(),
        access_mode: "off".to_string(),
        core_pid: None,
        zhihui_matrix_pid: Some(std::process::id()),
        mixed_port: state.mixed_port,
        controller_port: state.controller_port,
        touched_services: Vec::new(),
        original_bypass_by_service: HashMap::new(),
        started_at: now_utc_iso(),
    };
    let res = save_engine_state(&next);
    invalidate_verge_takeover_cache();
    res
}
