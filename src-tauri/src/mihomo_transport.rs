use crate::clash_verge::run_curl_with_secret_stdin;
use crate::loopback_http::{loopback_http_request, parse_timeout_secs};
use crate::proxy_engine::active_engine::{resolve_controller_target, ControllerTarget};
use crate::security::validate_unix_socket_path;
use serde_json::Value;

/// Strict RFC 3986 percent-encoding for a single URL path segment.
/// Prevents path traversal (`.`, `..`, `/`) and query/fragment injection (`?`, `#`).
pub(crate) fn encode_path_segment(seg: &str) -> Result<String, String> {
    let trimmed = seg.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return Err("策略组或标识名称长度非法".to_string());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("非法的路径段标识".to_string());
    }
    let mut out = String::with_capacity(trimmed.len() * 3);
    for b in trimmed.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'~' => {
                out.push(*b as char);
            }
            b'.' => out.push('.'),
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    Ok(out)
}

fn parse_curl_status_and_body(raw: &str) -> Option<(u16, String)> {
    let (body, status_line) = raw.rsplit_once('\n')?;
    let code: u16 = status_line.trim().parse().ok()?;
    if code == 0 {
        return None;
    }
    Some((code, body.to_string()))
}

fn extract_mihomo_error(code: u16, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
            if !msg.trim().is_empty() {
                return format!("控制接口返回错误 (HTTP {}): {}", code, msg.trim());
            }
        }
    }
    format!("控制接口请求失败 (HTTP {})", code)
}

fn send_http_controller_request(
    ctrl: &str,
    secret: Option<&str>,
    method: &str,
    api_path: &str,
    json_body: Option<&str>,
    timeout_secs: &str,
) -> Result<Option<(u16, String)>, String> {
    let timeout = parse_timeout_secs(timeout_secs, 2500);
    if let Some((code, body)) = loopback_http_request(
        ctrl,
        secret,
        method,
        api_path,
        json_body.map(str::as_bytes),
        timeout,
    )? {
        if (200..300).contains(&code) {
            return Ok(Some((code, body)));
        }
        return Err(extract_mihomo_error(code, &body));
    }
    Ok(None)
}

/// Sends an authenticated HTTP request to the active local proxy controller
/// (Native Concord loopback first when active, otherwise Clash Verge UDS/HTTP).
pub(crate) fn mihomo_request(
    method: &str,
    api_path: &str,
    json_body: Option<&str>,
    timeout_secs: &str,
) -> Result<(u16, String), String> {
    if !api_path.starts_with('/') {
        return Err("内部错误：API 路径必须以 / 开头".to_string());
    }

    match resolve_controller_target()? {
        ControllerTarget::NativeLoopback { ctrl_addr, secret } => {
            if let Some(ok) = send_http_controller_request(
                &ctrl_addr,
                Some(&secret),
                method,
                api_path,
                json_body,
                timeout_secs,
            )? {
                return Ok(ok);
            }
            Err("无法连接 智绘矩阵 原生 Concord 控制接口".to_string())
        }
        ControllerTarget::Verge {
            unix_sockets,
            http_ctrl,
            secret,
        } => {
            for sock in &unix_sockets {
                let Ok(valid_sock) = validate_unix_socket_path(sock) else {
                    continue;
                };
                let sock_str = valid_sock.to_string_lossy().to_string();
                let mut args = vec![
                    "--unix-socket",
                    &sock_str,
                    "--max-filesize",
                    "4194304",
                    "-sS",
                    "--max-time",
                    timeout_secs,
                    "-X",
                    method,
                    "-w",
                    "\n%{http_code}",
                ];
                if let Some(body) = json_body {
                    args.extend(["-H", "Content-Type: application/json", "--data-raw", body]);
                }
                let url = format!("http://localhost{}", api_path);
                if let Some(out) = run_curl_with_secret_stdin(&args, secret.as_deref(), &url) {
                    if out.status.success() {
                        let raw = String::from_utf8_lossy(&out.stdout);
                        if let Some((code, body)) = parse_curl_status_and_body(&raw) {
                            if (200..300).contains(&code) {
                                return Ok((code, body));
                            }
                            return Err(extract_mihomo_error(code, &body));
                        }
                    }
                }
            }

            if let Some(ctrl) = http_ctrl.as_deref() {
                if let Some(ok) = send_http_controller_request(
                    ctrl,
                    secret.as_deref(),
                    method,
                    api_path,
                    json_body,
                    timeout_secs,
                )? {
                    return Ok(ok);
                }
            }

            Err("无法连接本地代理控制接口，请确认代理内核正在运行".to_string())
        }
    }
}
