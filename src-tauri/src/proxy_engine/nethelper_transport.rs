use super::{
    dispatch_action, probe_nethelper_protocol, NetHelperAction, NetHelperEnvelope,
    NetHelperResponse, NETHELPER_PROTOCOL_VERSION,
};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(super) fn constant_time_secret_eq(a: &str, b: &str) -> bool {
    let ab = a.trim().as_bytes();
    let bb = b.trim().as_bytes();
    if ab.len() < 16 || ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn exchange_over_stream<S: Read + Write>(
    mut stream: S,
    secret: &str,
    action: &NetHelperAction,
) -> Result<NetHelperResponse, String> {
    let env = NetHelperEnvelope {
        secret: secret.to_string(),
        action: action.clone(),
    };
    let mut payload =
        serde_json::to_vec(&env).map_err(|e| format!("序列化网络助手请求失败: {}", e))?;
    payload.push(b'\n');
    stream
        .write_all(&payload)
        .and_then(|_| stream.flush())
        .map_err(|e| format!("发送网络助手请求失败: {}", e))?;

    let mut line = String::new();
    BufReader::new(stream.take(64 * 1024))
        .read_line(&mut line)
        .map_err(|e| format!("读取网络助手响应失败: {}", e))?;
    let resp: NetHelperResponse =
        serde_json::from_str(line.trim()).map_err(|e| format!("解析网络助手响应失败: {}", e))?;
    if resp.ok {
        Ok(resp)
    } else if resp.protocol > 0
        && resp.protocol < NETHELPER_PROTOCOL_VERSION
        && resp.error.as_deref() == Some("invalid request payload")
    {
        Err("当前后台免密助手仍为旧版协议 (v1)，请先重新部署一次 Concord 守护服务以启用该功能".to_string())
    } else {
        Err(resp.error.unwrap_or_else(|| "本地网络助手执行失败".to_string()))
    }
}

pub(super) fn send_request_to_addr(
    addr: SocketAddr,
    secret: &str,
    action: &NetHelperAction,
    connect_ms: u64,
    io_ms: u64,
) -> Result<NetHelperResponse, String> {
    let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(connect_ms))
        .map_err(|e| format!("连接本地免密网络助手失败: {}", e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(io_ms)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(io_ms)));
    exchange_over_stream(stream, secret, action)
}

#[cfg(unix)]
pub(super) fn try_send_request_to_unix_socket(
    sock_path: &Path,
    secret: &str,
    action: &NetHelperAction,
    io_ms: u64,
) -> Option<Result<NetHelperResponse, String>> {
    let stream = UnixStream::connect(sock_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(io_ms)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(io_ms)));
    Some(exchange_over_stream(stream, secret, action))
}

#[cfg(unix)]
pub(super) fn probe_nethelper_unix_protocol(sock_path: &Path, secret: &str) -> Option<u32> {
    try_send_request_to_unix_socket(sock_path, secret, &NetHelperAction::Ping, 800)?
        .ok()
        .map(|r| r.protocol)
}

pub(super) fn call_nethelper_with_fallback(
    sock_path: &Path,
    fallback_addr: SocketAddr,
    secret: &str,
    action: NetHelperAction,
    io_ms: u64,
) -> Result<NetHelperResponse, String> {
    #[cfg(unix)]
    if let Some(res) = try_send_request_to_unix_socket(sock_path, secret, &action, io_ms) {
        return res;
    }
    #[cfg(not(unix))]
    let _ = sock_path;

    send_request_to_addr(fallback_addr, secret, &action, 220, io_ms)
}

pub(super) fn probe_active_protocol_with_fallback(
    sock_path: &Path,
    fallback_addr: SocketAddr,
    secret: &str,
) -> Option<u32> {
    #[cfg(unix)]
    if let Some(proto) = probe_nethelper_unix_protocol(sock_path, secret) {
        return Some(proto);
    }
    #[cfg(not(unix))]
    let _ = sock_path;

    probe_nethelper_protocol(fallback_addr, secret)
}

fn handle_rw_connection<S: Read + Write>(mut stream: S, expected_secret: &str) {
    let mut line = String::new();
    let read_ok = BufReader::new((&mut stream).take(32 * 1024))
        .read_line(&mut line)
        .is_ok();
    let mut resp = if !read_ok || line.trim().is_empty() {
        NetHelperResponse { ok: false, error: Some("empty request".to_string()), ..Default::default() }
    } else {
        match serde_json::from_str::<NetHelperEnvelope>(line.trim()) {
            Ok(env) if constant_time_secret_eq(&env.secret, expected_secret) => dispatch_action(env.action),
            Ok(_) => NetHelperResponse { ok: false, error: Some("unauthorized".to_string()), ..Default::default() },
            Err(_) => NetHelperResponse { ok: false, error: Some("invalid request payload".to_string()), ..Default::default() },
        }
    };
    resp.protocol = NETHELPER_PROTOCOL_VERSION;
    if let Ok(mut out) = serde_json::to_vec(&resp) {
        out.push(b'\n');
        let _ = stream.write_all(&out);
        let _ = stream.flush();
    }
}

pub fn handle_single_connection(stream: TcpStream, expected_secret: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    handle_rw_connection(stream, expected_secret);
}

#[cfg(unix)]
pub fn handle_unix_connection(stream: UnixStream, expected_secret: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    handle_rw_connection(stream, expected_secret);
}

#[cfg(unix)]
pub(super) fn bind_unix_listener_with_permissions(sock_path: &Path) -> Result<UnixListener, String> {
    if let Some(parent) = sock_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent).map_err(|e| format!("创建 Unix Socket 目录失败: {}", e))?;
        }
    }
    if fs::symlink_metadata(sock_path).is_ok() {
        fs::remove_file(sock_path)
            .map_err(|e| format!("清理残留 Unix Socket {} 失败: {}", sock_path.display(), e))?;
    }
    let listener = UnixListener::bind(sock_path)
        .map_err(|e| format!("绑定 Unix Socket {} 失败: {}", sock_path.display(), e))?;
    fs::set_permissions(sock_path, fs::Permissions::from_mode(0o666))
        .map_err(|e| format!("设置 Unix Socket 权限失败: {}", e))?;
    Ok(listener)
}

pub fn run_nethelper_daemon(args: &[String]) -> Result<(), String> {
    let mut socket_path: Option<PathBuf> = None;
    let mut port: u16 = 19191;
    let mut secret_file = super::root_nethelper_secret_path();

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--socket" if idx + 1 < args.len() => {
                socket_path = Some(PathBuf::from(&args[idx + 1]));
                idx += 2;
            }
            "--port" if idx + 1 < args.len() => {
                port = args[idx + 1].parse::<u16>().map_err(|_| "无效的 --port 参数".to_string())?;
                idx += 2;
            }
            "--secret-file" if idx + 1 < args.len() => {
                secret_file = PathBuf::from(&args[idx + 1]);
                idx += 2;
            }
            _ => idx += 1,
        }
    }

    #[cfg(unix)]
    if let Some(sock_path) = socket_path {
        let listener = bind_unix_listener_with_permissions(&sock_path)?;
        super::super::daemon_health::spawn_log_rotation_thread();
        for stream in listener.incoming().flatten() {
            let expected = fs::read_to_string(&secret_file).unwrap_or_default();
            handle_unix_connection(stream, expected.trim());
        }
        return Ok(());
    }
    #[cfg(not(unix))]
    let _ = socket_path;

    let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    let listener =
        TcpListener::bind(bind_addr).map_err(|e| format!("绑定 127.0.0.1:{} 失败: {}", port, e))?;
    super::super::daemon_health::spawn_log_rotation_thread();
    for stream in listener.incoming().flatten() {
        if let Ok(peer) = stream.peer_addr() {
            if !peer.ip().is_loopback() {
                continue;
            }
        }
        let expected = fs::read_to_string(&secret_file).unwrap_or_default();
        handle_single_connection(stream, expected.trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy_engine::binary_mgr::user_concord_bin_path;
    use crate::proxy_engine::daemon::{render_idle_sleep_yaml, render_safe_idle_yaml};
    #[cfg(target_os = "macos")]
    use crate::proxy_engine::nethelper::upgrade_concord_core_in_dir;
    use crate::proxy_engine::nethelper::{render_nethelper_plist, ROOT_NETHELPER_SOCK_PATH};
    use crate::proxy_engine::validator::validate_yaml_with_concord;
    #[cfg(target_os = "macos")]
    use crate::security::sha256_file;
    use serde_yaml::Value;
    #[cfg(target_os = "macos")]
    use std::sync::atomic::{AtomicUsize, Ordering};

    const TEST_SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn test_safe_idle_yaml_has_valid_indentation_no_duplicate_keys_and_passes_concord() {
        let yaml = render_safe_idle_yaml(17990, 19190, "0123456789abcdef0123456789abcdef");
        let parsed: Value = serde_yaml::from_str(&yaml).expect("zero duplicate keys");
        assert_eq!(parsed["dns"]["enable"].as_bool(), Some(false));
        assert_eq!(parsed["tun"]["enable"].as_bool(), Some(false));
        assert_eq!(parsed["rules"][0].as_str(), Some("MATCH,DIRECT"));

        let sleep_yaml = render_idle_sleep_yaml(19190, "0123456789abcdef0123456789abcdef");
        let parsed_sleep: Value = serde_yaml::from_str(&sleep_yaml).expect("idle-sleep.yaml valid");
        assert_eq!(parsed_sleep["mixed-port"].as_u64(), Some(0));

        let bin = user_concord_bin_path();
        if bin.exists() {
            let rep = validate_yaml_with_concord(&bin, &std::env::temp_dir(), &yaml).unwrap();
            assert!(rep.valid, "concord -t rejected safe-idle.yaml: {:?}", rep.error);
        }
    }

    #[test]
    fn test_nethelper_loopback_auth_accepts_valid_secret_and_rejects_bad_secret() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((stream, _)) = listener.accept() {
                    handle_single_connection(stream, TEST_SECRET);
                }
            }
        });
        assert!(send_request_to_addr(addr, TEST_SECRET, &NetHelperAction::Ping, 200, 1000).is_ok());
        let bad = "wrong_secret_0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(send_request_to_addr(addr, bad, &NetHelperAction::Ping, 200, 1000).is_err());
        let _ = handle.join();
    }

    #[cfg(unix)]
    #[test]
    fn test_unix_socket_stale_cleanup_0666_perms_auth_and_tcp_fallback() {
        let plist = render_nethelper_plist(19190);
        assert!(plist.contains("<string>--socket</string>") && plist.contains(ROOT_NETHELPER_SOCK_PATH));
        assert!(!plist.contains("--port"));

        let sock_path = PathBuf::from(format!("/tmp/pd_nh_uds_{}.sock", std::process::id()));
        fs::write(&sock_path, b"stale").unwrap();
        let listener = bind_unix_listener_with_permissions(&sock_path).expect("bind UDS");
        assert_eq!(fs::metadata(&sock_path).unwrap().permissions().mode() & 0o777, 0o666);

        let handle = std::thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((stream, _)) = listener.accept() {
                    handle_unix_connection(stream, TEST_SECRET);
                }
            }
        });
        let dead_tcp: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let ok = call_nethelper_with_fallback(&sock_path, dead_tcp, TEST_SECRET, NetHelperAction::Ping, 1000).unwrap();
        assert_eq!(ok.protocol, NETHELPER_PROTOCOL_VERSION);

        let bad_sec = "bad_0123456789abcdef0123456789abcdef0123456789abcdef0123456789ab";
        let err = call_nethelper_with_fallback(&sock_path, dead_tcp, bad_sec, NetHelperAction::Ping, 1000).unwrap_err();
        assert_eq!(err, "unauthorized");
        let _ = handle.join();
        let _ = fs::remove_file(&sock_path);

        let tcp_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let tcp_addr = tcp_listener.local_addr().unwrap();
        let h_tcp = std::thread::spawn(move || {
            if let Ok((s, _)) = tcp_listener.accept() {
                handle_single_connection(s, TEST_SECRET);
            }
        });
        let fb = call_nethelper_with_fallback(&sock_path, tcp_addr, TEST_SECRET, NetHelperAction::Ping, 1000).unwrap();
        assert!(fb.ok);
        let _ = h_tcp.join();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_upgrade_concord_core_sha256_precheck_and_automatic_prev_rollback() {
        let base = std::env::temp_dir().join(format!("pd_upg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("workdir")).unwrap();
        fs::write(base.join("workdir/safe-idle.yaml"), render_safe_idle_yaml(17990, 19190, TEST_SECRET)).unwrap();

        let old_bin = base.join("concord");
        fs::copy("/bin/echo", &old_bin).unwrap();
        let old_len = fs::metadata(&old_bin).unwrap().len();

        let staged_ok = base.join("staged_true");
        fs::copy("/usr/bin/true", &staged_ok).unwrap();
        let ok_sha = sha256_file(&staged_ok).unwrap();

        let staged_bad = base.join("staged_false");
        fs::copy("/usr/bin/false", &staged_bad).unwrap();
        let bad_bin_sha = sha256_file(&staged_bad).unwrap();

        assert!(upgrade_concord_core_in_dir(&base, &staged_ok, "NOT_64_HEX", || Ok(())).is_err());
        assert!(upgrade_concord_core_in_dir(&base, &staged_ok, &bad_bin_sha, || Ok(())).is_err());
        assert!(upgrade_concord_core_in_dir(&base, &staged_bad, &bad_bin_sha, || Ok(())).is_err());
        assert_eq!(fs::metadata(&old_bin).unwrap().len(), old_len);

        let calls = AtomicUsize::new(0);
        let fail_res = upgrade_concord_core_in_dir(&base, &staged_ok, &ok_sha, || {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 { Err("kickstart failed".to_string()) } else { Ok(()) }
        });
        assert!(fail_res.unwrap_err().contains("concord.prev"));
        let restored = std::process::Command::new(&old_bin).arg("still-echo").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&restored.stdout).trim(), "still-echo");

        upgrade_concord_core_in_dir(&base, &staged_ok, &ok_sha, || Ok(())).expect("upgrade ok");
        assert!(base.join("concord.prev").is_file());
        let new_out = std::process::Command::new(&old_bin).arg("quiet").output().unwrap();
        assert!(new_out.status.success() && new_out.stdout.is_empty());
        let _ = fs::remove_dir_all(&base);
    }
}
