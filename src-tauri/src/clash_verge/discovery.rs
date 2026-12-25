use crate::security::validate_unix_socket_path;
use serde_yaml::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(super) const MANAGED_META_PREFIX: &str = "// VERGE_BRIDGE_CONFIG:";

pub fn detect_clash_verge_dir() -> Option<(PathBuf, String)> {
    let home = dirs::home_dir()?;
    let candidates = [
        (
            home.join("Library/Application Support/io.github.clash-verge-rev.clash-verge-rev"),
            "Clash Verge Rev",
        ),
        (
            home.join("Library/Application Support/io.github.zzzgydi.clash-verge"),
            "Clash Verge",
        ),
        (home.join(".config/clash-verge-rev"), "Clash Verge Rev"),
        (home.join(".config/clash-verge"), "Clash Verge"),
    ];

    for (path, name) in candidates {
        if path.exists() && path.is_dir() {
            return Some((path, name.to_string()));
        }
    }
    None
}

pub(crate) fn read_yaml_file(path: &Path) -> Option<Value> {
    let content = fs::read_to_string(path).ok()?;
    serde_yaml::from_str(&content).ok()
}

pub(crate) fn get_string_vec(val: Option<&Value>) -> Vec<String> {
    let Some(Value::Sequence(seq)) = val else {
        return vec![];
    };
    seq.iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect()
}

pub(crate) fn read_controller_endpoints(
    clash_dir: &Path,
) -> (Option<String>, Option<String>, Option<String>) {
    let cfg = read_yaml_file(&clash_dir.join("config.yaml"));
    let unix_sock = cfg
        .as_ref()
        .and_then(|v| v.get("external-controller-unix"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let http_ctrl = cfg
        .as_ref()
        .and_then(|v| v.get("external-controller"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let secret = cfg
        .as_ref()
        .and_then(|v| v.get("secret"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    (unix_sock, http_ctrl, secret)
}

/// Executes curl while passing sensitive Authorization header via `-K -` stdin
/// so the Mihomo/Concord Bearer secret never leaks into process `argv` (`ps aux`).
pub(crate) fn run_curl_with_secret_stdin(
    args: &[&str],
    secret: Option<&str>,
    url: &str,
) -> Option<std::process::Output> {
    let mut cmd = Command::new("curl");
    cmd.args(["--noproxy", "*", "--proto", "=http", "--proto-redir", "=http"]);
    cmd.args(args);
    if secret.map(|s| !s.is_empty()).unwrap_or(false) {
        cmd.args(["-K", "-"]);
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.arg("--");
    cmd.arg(url);

    let mut child = cmd.spawn().ok()?;
    if let Some(sec) = secret {
        let clean: String = sec
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
            .collect();
        if !clean.is_empty() {
            if let Some(mut stdin) = child.stdin.take() {
                let escaped = clean.replace('\\', "\\\\").replace('"', "\\\"");
                let cfg_line = format!("header = \"Authorization: Bearer {}\"\n", escaped);
                let _ = stdin.write_all(cfg_line.as_bytes());
            }
        }
    }
    child.wait_with_output().ok()
}

#[derive(Debug, Clone)]
pub(super) struct LiveMihomoInfo {
    pub version: String,
    pub mode: Option<String>,
    pub tun_enable: Option<bool>,
    pub tun_device: Option<String>,
    pub tun_route_exclude_address: Option<Vec<String>>,
}

pub(crate) fn current_unix_uid() -> Option<String> {
    let out = Command::new("id").arg("-u").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let uid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !uid.is_empty() && uid.chars().all(|c| c.is_ascii_digit()) {
        Some(uid)
    } else {
        None
    }
}

pub(crate) fn candidate_unix_sockets(config_sock: Option<&str>, uid: Option<&str>) -> Vec<String> {
    let mut sockets = Vec::new();
    if let Some(u) = uid {
        sockets.push(format!(
            "/var/run/clash-verge-service/users/{}/verge-mihomo.sock",
            u
        ));
    }
    sockets.push("/tmp/verge/verge-mihomo.sock".to_string());
    if let Some(s) = config_sock {
        let trimmed = s.trim();
        if !trimmed.is_empty() && !sockets.iter().any(|x| x == trimmed) {
            sockets.push(trimmed.to_string());
        }
    }
    sockets
}

pub(crate) fn resolve_effective_mode(
    live_mode: Option<&str>,
    config_mode: Option<&str>,
    runtime_mode: Option<&str>,
) -> String {
    live_mode
        .or(config_mode)
        .or(runtime_mode)
        .unwrap_or("unknown")
        .trim()
        .to_lowercase()
}

pub(super) type ParsedLiveConfigs = (
    Option<String>,
    Option<bool>,
    Option<String>,
    Option<Vec<String>>,
);

pub(super) fn parse_live_configs_json(body: &str) -> ParsedLiveConfigs {
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(body) else {
        return (None, None, None, None);
    };
    let mode = parsed
        .get("mode")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase());
    let tun = parsed.get("tun");
    let tun_enable = tun.and_then(|t| t.get("enable")).and_then(|b| b.as_bool());
    let tun_device = tun
        .and_then(|t| t.get("device"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string());
    let tun_exclude = tun
        .and_then(|t| t.get("route-exclude-address"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        });
    (mode, tun_enable, tun_device, tun_exclude)
}

fn query_mihomo_live_over_unix(sock: &str, secret: Option<&str>) -> Option<LiveMihomoInfo> {
    let valid_sock = validate_unix_socket_path(sock).ok()?;
    let sock_str = valid_sock.to_string_lossy();
    let out = run_curl_with_secret_stdin(
        &["--unix-socket", &sock_str, "-sS", "--max-time", "1.5"],
        secret,
        "http://localhost/version",
    )?;
    if !out.status.success() {
        return None;
    }
    let body = String::from_utf8_lossy(&out.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&body).ok()?;
    let version = parsed.get("version")?.as_str()?.to_string();

    let (mode, tun_enable, tun_device, tun_route_exclude_address) = run_curl_with_secret_stdin(
        &["--unix-socket", &sock_str, "-sS", "--max-time", "1.5"],
        secret,
        "http://localhost/configs",
    )
    .filter(|o| o.status.success())
    .map(|o| parse_live_configs_json(&String::from_utf8_lossy(&o.stdout)))
    .unwrap_or((None, None, None, None));

    Some(LiveMihomoInfo {
        version,
        mode,
        tun_enable,
        tun_device,
        tun_route_exclude_address,
    })
}

pub(crate) fn query_controller_live_over_http(
    controller: &str,
    secret: Option<&str>,
) -> Option<(String, Option<String>, Option<bool>)> {
    let info = query_mihomo_live_over_http(controller, secret)?;
    Some((info.version, info.mode, info.tun_enable))
}

fn query_mihomo_live_over_http(controller: &str, secret: Option<&str>) -> Option<LiveMihomoInfo> {
    let timeout = std::time::Duration::from_millis(1500);
    let (ver_code, ver_body) = crate::loopback_http::loopback_http_request(
        controller,
        secret,
        "GET",
        "/version",
        None,
        timeout,
    )
    .ok()??;
    if !(200..300).contains(&ver_code) {
        return None;
    }
    let parsed: serde_json::Value = serde_json::from_str(&ver_body).ok()?;
    let version = parsed.get("version")?.as_str()?.to_string();

    let (mode, tun_enable, tun_device, tun_route_exclude_address) =
        crate::loopback_http::loopback_http_request(
            controller,
            secret,
            "GET",
            "/configs",
            None,
            timeout,
        )
        .ok()
        .flatten()
        .filter(|(c, _)| (200..300).contains(c))
        .map(|(_, body)| parse_live_configs_json(&body))
        .unwrap_or((None, None, None, None));

    Some(LiveMihomoInfo {
        version,
        mode,
        tun_enable,
        tun_device,
        tun_route_exclude_address,
    })
}

pub(super) fn query_mihomo_live(
    unix_socks: &[String],
    http_ctrl: Option<&str>,
    secret: Option<&str>,
) -> Option<LiveMihomoInfo> {
    for sock in unix_socks {
        if let Some(info) = query_mihomo_live_over_unix(sock, secret) {
            return Some(info);
        }
    }
    if let Some(ctrl) = http_ctrl {
        if let Some(info) = query_mihomo_live_over_http(ctrl, secret) {
            return Some(info);
        }
    }
    None
}
