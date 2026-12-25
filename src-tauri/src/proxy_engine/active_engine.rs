use super::types::{
    load_engine_prefs, load_engine_state, load_or_create_controller_secret, save_engine_prefs,
};
use crate::clash_verge::{
    candidate_unix_sockets, current_unix_uid, detect_clash_verge_dir, inspect_clash_verge,
    patch_mode_over_http, query_controller_live_over_http, read_controller_endpoints,
};
use crate::models::ReloadResult;
use crate::security::validate_clash_mode;

#[derive(Debug, Clone)]
pub enum ControllerTarget {
    NativeLoopback {
        ctrl_addr: String,
        secret: String,
    },
    Verge {
        unix_sockets: Vec<String>,
        http_ctrl: Option<String>,
        secret: Option<String>,
    },
}

pub fn native_controller_auth() -> Option<(String, String)> {
    let state = load_engine_state();
    if state.owner != "native" || state.access_mode == "off" {
        return None;
    }
    let secret = load_or_create_controller_secret().ok()?;
    let addr = format!("127.0.0.1:{}", state.controller_port);
    if query_controller_live_over_http(&addr, Some(&secret)).is_some() {
        Some((addr, secret))
    } else {
        None
    }
}

pub fn is_native_concord_active() -> bool {
    native_controller_auth().is_some()
}

pub fn resolve_controller_target() -> Result<ControllerTarget, String> {
    if let Some((ctrl_addr, secret)) = native_controller_auth() {
        return Ok(ControllerTarget::NativeLoopback { ctrl_addr, secret });
    }
    let (clash_dir, _) = detect_clash_verge_dir().ok_or_else(|| {
        "当前未启用 智绘矩阵 原生 Concord 引擎，且未检测到外部 Clash Verge".to_string()
    })?;
    let (unix_sock, http_ctrl, secret) = read_controller_endpoints(&clash_dir);
    let uid = current_unix_uid();
    let unix_sockets = candidate_unix_sockets(unix_sock.as_deref(), uid.as_deref());
    Ok(ControllerTarget::Verge {
        unix_sockets,
        http_ctrl,
        secret,
    })
}

/// Returns `(core_running, effective_mode, tun_enabled, owner_label)` across Native Concord or Clash Verge.
pub fn active_runtime_mode_and_liveness() -> (bool, String, bool, &'static str) {
    let state = load_engine_state();
    if state.owner == "native" && state.access_mode != "off" {
        if let Ok(secret) = load_or_create_controller_secret() {
            let addr = format!("127.0.0.1:{}", state.controller_port);
            if let Some((_, live_mode, tun_en)) =
                query_controller_live_over_http(&addr, Some(&secret))
            {
                let prefs = load_engine_prefs();
                let mode = live_mode.unwrap_or(prefs.last_outbound_mode);
                let tun = tun_en.unwrap_or(super::types::mode_uses_tun(&state.access_mode));
                return (true, mode, tun, "native");
            }
        }
    }
    let clash = inspect_clash_verge();
    (
        clash.mihomo_running,
        clash.mode,
        clash.tun_enabled_in_runtime,
        if clash.mihomo_running {
            "verge"
        } else {
            "none"
        },
    )
}

pub fn reload_native_concord() -> ReloadResult {
    match super::lifecycle::synthesize_validate_and_reload_running() {
        Ok(msg) => ReloadResult {
            success: true,
            transport: "concord-http".to_string(),
            message: msg,
        },
        Err(e) => ReloadResult {
            success: false,
            transport: "concord-http".to_string(),
            message: e,
        },
    }
}

pub fn switch_native_outbound_mode(raw_mode: &str) -> Result<ReloadResult, String> {
    let mode = validate_clash_mode(raw_mode)?;
    let (ctrl_addr, secret) = native_controller_auth()
        .ok_or_else(|| "原生 Concord 内核当前未在线".to_string())?;
    if mode == "global" {
        super::lifecycle::ensure_global_group_exit(&ctrl_addr, &secret);
    }
    if !patch_mode_over_http(&ctrl_addr, Some(&secret), &mode) {
        return Err("向 Concord 控制端口下发出站模式切换失败".to_string());
    }
    let mut prefs = load_engine_prefs();
    prefs.last_outbound_mode = mode.clone();
    let _ = save_engine_prefs(&prefs);
    Ok(ReloadResult {
        success: true,
        transport: "concord-http".to_string(),
        message: format!(
            "Concord 原生内核已毫秒级切换至{}模式",
            super::types::outbound_mode_label(&mode)
        ),
    })
}
