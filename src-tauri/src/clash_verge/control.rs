use super::discovery::{
    candidate_unix_sockets, current_unix_uid, detect_clash_verge_dir, read_controller_endpoints,
    run_curl_with_secret_stdin,
};
use crate::loopback_http::loopback_http_request;
use crate::models::ReloadResult;
use crate::security::{atomic_write_file, validate_clash_mode, validate_unix_socket_path};
use std::fs;
use std::path::Path;
use std::time::Duration;

fn write_reload_payload_temp(runtime_path: &Path) -> Option<std::path::PathBuf> {
    let raw_yaml = fs::read_to_string(runtime_path).ok()?;
    let body = serde_json::json!({ "payload": raw_yaml }).to_string();
    let tmp = std::env::temp_dir().join(format!(
        "zhihui_matrix_mihomo_reload_{}.json",
        std::process::id()
    ));
    atomic_write_file(&tmp, body.as_bytes(), true).ok()?;
    Some(tmp)
}

fn put_reload_over_unix(
    sock: &str,
    secret: Option<&str>,
    runtime_path: &Path,
    uid: Option<&str>,
) -> Result<bool, String> {
    let Ok(valid_sock) = validate_unix_socket_path(sock) else {
        return Ok(false);
    };
    let sock_str = valid_sock.to_string_lossy();

    // Strategy 1: Inline `{"payload": ...}` via temp file (bypasses Mihomo v1.19+ SAFE_PATHS in Clash Verge v2.6+ service mode and avoids argv E2BIG)
    if let Some(tmp_json) = write_reload_payload_temp(runtime_path) {
        let data_arg = format!("@{}", tmp_json.to_string_lossy());
        let out = run_curl_with_secret_stdin(
            &[
                "--unix-socket",
                &sock_str,
                "-sS",
                "--max-time",
                "5",
                "-X",
                "PUT",
                "-H",
                "Content-Type: application/json",
                "-o",
                "/dev/null",
                "-w",
                "%{http_code}",
                "--data-binary",
                &data_arg,
            ],
            secret,
            "http://localhost/configs?force=true",
        );
        let _ = fs::remove_file(&tmp_json);
        if let Some(o) = out {
            let code = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if o.status.success() && (code == "204" || code == "200") {
                return Ok(true);
            }
        }
    }

    // Strategy 2: Path-based fallback (Clash Verge v2.6+ service runtime path first, then user dir path)
    let mut candidate_paths = Vec::new();
    if let Some(u) = uid {
        candidate_paths.push(format!(
            "/Library/Application Support/clash-verge-service/users/{}/runtime/config.yaml",
            u
        ));
    }
    candidate_paths.push(runtime_path.to_string_lossy().to_string());

    for p in candidate_paths {
        let payload = serde_json::json!({ "path": p }).to_string();
        if let Some(out) = run_curl_with_secret_stdin(
            &[
                "--unix-socket",
                &sock_str,
                "-sS",
                "--max-time",
                "4",
                "-X",
                "PUT",
                "-H",
                "Content-Type: application/json",
                "-o",
                "/dev/null",
                "-w",
                "%{http_code}",
                "-d",
                &payload,
            ],
            secret,
            "http://localhost/configs?force=true",
        ) {
            let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() && (code == "204" || code == "200") {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn put_reload_over_http(
    ctrl: &str,
    secret: Option<&str>,
    runtime_path: &Path,
) -> Result<bool, String> {
    if let Ok(raw_yaml) = fs::read_to_string(runtime_path) {
        let inline_body = serde_json::json!({ "payload": raw_yaml }).to_string();
        if let Some((code, _)) = loopback_http_request(
            ctrl,
            secret,
            "PUT",
            "/configs?force=true",
            Some(inline_body.as_bytes()),
            Duration::from_secs(5),
        )? {
            if code == 200 || code == 204 {
                return Ok(true);
            }
        }
    }

    let path_body = serde_json::json!({
        "path": runtime_path.to_string_lossy()
    })
    .to_string();
    if let Some((code, _)) = loopback_http_request(
        ctrl,
        secret,
        "PUT",
        "/configs?force=true",
        Some(path_body.as_bytes()),
        Duration::from_secs(4),
    )? {
        return Ok(code == 200 || code == 204);
    }
    Ok(false)
}

pub fn reload_clash_core() -> ReloadResult {
    if crate::proxy_engine::active_engine::is_native_concord_active() {
        return crate::proxy_engine::active_engine::reload_native_concord();
    }

    let Some((clash_dir, _)) = detect_clash_verge_dir() else {
        return ReloadResult {
            success: false,
            transport: "none".to_string(),
            message: "当前未启用 智绘矩阵 原生 Concord，且未检测到外部代理控制器".to_string(),
        };
    };

    let runtime_path = clash_dir.join("clash-verge.yaml");
    if !runtime_path.exists() {
        return ReloadResult {
            success: false,
            transport: "none".to_string(),
            message: "未检测到运行中的代理配置，请先启用 智绘矩阵 原生 Concord 引擎".to_string(),
        };
    }

    let (unix_sock, http_ctrl, secret) = read_controller_endpoints(&clash_dir);
    let uid = current_unix_uid();
    let sockets = candidate_unix_sockets(unix_sock.as_deref(), uid.as_deref());

    for sock in &sockets {
        if let Ok(true) = put_reload_over_unix(sock, secret.as_deref(), &runtime_path, uid.as_deref()) {
            return ReloadResult {
                success: true,
                transport: "unix-socket".to_string(),
                message: "已通过 Unix Socket 通知活跃代理内核重载运行时配置".to_string(),
            };
        }
    }

    if let Some(ctrl) = http_ctrl.as_deref() {
        match put_reload_over_http(ctrl, secret.as_deref(), &runtime_path) {
            Ok(true) => {
                return ReloadResult {
                    success: true,
                    transport: "http".to_string(),
                    message: format!("已通过本机控制端口 {} 通知活跃代理内核重载运行时配置", ctrl),
                };
            }
            Err(security_err) => {
                return ReloadResult {
                    success: false,
                    transport: "none".to_string(),
                    message: security_err,
                };
            }
            Ok(false) => {}
        }
    }

    ReloadResult {
        success: false,
        transport: "none".to_string(),
        message: "当前未检测到在线代理控制通道，请先启用 智绘矩阵 原生 Concord 引擎".to_string(),
    }
}

fn patch_mode_over_unix(sock: &str, secret: Option<&str>, mode: &str) -> bool {
    let Ok(valid_sock) = validate_unix_socket_path(sock) else {
        return false;
    };
    let sock_str = valid_sock.to_string_lossy();
    let payload = serde_json::json!({ "mode": mode }).to_string();
    let Some(out) = run_curl_with_secret_stdin(
        &[
            "--unix-socket",
            &sock_str,
            "-sS",
            "--max-time",
            "3",
            "-X",
            "PATCH",
            "-H",
            "Content-Type: application/json",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            "-d",
            &payload,
        ],
        secret,
        "http://localhost/configs",
    ) else {
        return false;
    };
    let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
    out.status.success() && (code == "204" || code == "200")
}

pub(crate) fn patch_mode_over_http(ctrl: &str, secret: Option<&str>, mode: &str) -> bool {
    let payload = serde_json::json!({ "mode": mode }).to_string();
    loopback_http_request(
        ctrl,
        secret,
        "PATCH",
        "/configs",
        Some(payload.as_bytes()),
        Duration::from_secs(3),
    )
    .ok()
    .flatten()
    .map(|(code, _)| code == 200 || code == 204)
    .unwrap_or(false)
}

pub fn set_clash_mode(raw_mode: &str) -> Result<ReloadResult, String> {
    let mode = validate_clash_mode(raw_mode)?;
    if crate::proxy_engine::active_engine::is_native_concord_active() {
        return crate::proxy_engine::active_engine::switch_native_outbound_mode(&mode);
    }

    let Some((clash_dir, _)) = detect_clash_verge_dir() else {
        let mut prefs = crate::proxy_engine::types::load_engine_prefs();
        prefs.last_outbound_mode = mode.clone();
        let _ = crate::proxy_engine::types::save_engine_prefs(&prefs);
        return Ok(ReloadResult {
            success: true,
            transport: "prefs".to_string(),
            message: format!(
                "已将 Concord 预设出站策略更新为{}",
                crate::proxy_engine::types::outbound_mode_label(&mode)
            ),
        });
    };

    let (unix_sock, http_ctrl, secret) = read_controller_endpoints(&clash_dir);
    let uid = current_unix_uid();
    let sockets = candidate_unix_sockets(unix_sock.as_deref(), uid.as_deref());

    let mut transport = "none".to_string();
    let mut switched = false;

    for sock in &sockets {
        if patch_mode_over_unix(sock, secret.as_deref(), &mode) {
            switched = true;
            transport = "unix-socket".to_string();
            break;
        }
    }
    if !switched {
        if let Some(ctrl) = http_ctrl.as_deref() {
            if patch_mode_over_http(ctrl, secret.as_deref(), &mode) {
                switched = true;
                transport = "http".to_string();
            }
        }
    }

    let mut prefs = crate::proxy_engine::types::load_engine_prefs();
    prefs.last_outbound_mode = mode.clone();
    let _ = crate::proxy_engine::types::save_engine_prefs(&prefs);

    if switched {
        Ok(ReloadResult {
            success: true,
            transport,
            message: format!(
                "已将在线代理内核切换为{}模式",
                crate::proxy_engine::types::outbound_mode_label(&mode)
            ),
        })
    } else {
        Ok(ReloadResult {
            success: true,
            transport: "prefs".to_string(),
            message: format!(
                "已将 Concord 预设出站策略保存为{}",
                crate::proxy_engine::types::outbound_mode_label(&mode)
            ),
        })
    }
}
