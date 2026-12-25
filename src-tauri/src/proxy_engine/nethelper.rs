#[path = "nethelper_transport.rs"]
mod nethelper_transport;

#[cfg(unix)]
pub use nethelper_transport::handle_unix_connection;
pub use nethelper_transport::{handle_single_connection, run_nethelper_daemon};

use super::daemon::{posix_single_quote, DAEMON_LABEL, ROOT_CONCORD_DIR};
use super::sysproxy::{
    enable_system_proxy_local, list_physical_network_services,
    reset_service_persistent_dns_local, restore_services_proxy_local, BypassBackupMap,
};
use crate::security::sha256_file;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const NETHELPER_LABEL: &str = "org.secobse.zhihui-matrix.nethelper";
pub const ROOT_NETHELPER_PLIST_PATH: &str =
    "/Library/LaunchDaemons/org.secobse.zhihui-matrix.nethelper.plist";
pub const ROOT_NETHELPER_SOCK_PATH: &str = "/var/run/zhihui-matrix-nethelper.sock";
/// Wire-protocol version of the root nethelper (v2: Unix Domain Socket + daemon lifecycle/upgrade actions).
pub const NETHELPER_PROTOCOL_VERSION: u32 = 2;
pub const MIN_COMPATIBLE_NETHELPER_PROTOCOL: u32 = 1;

pub fn nethelper_port(controller_port: u16) -> u16 { controller_port.saturating_add(1) }
pub fn root_nethelper_bin_path() -> PathBuf { Path::new(ROOT_CONCORD_DIR).join("zhihui-matrix-nethelper") }
pub fn root_nethelper_secret_path() -> PathBuf { Path::new(ROOT_CONCORD_DIR).join("workdir/nethelper.secret") }

pub fn build_nethelper_deploy_clause(
    src_cli: &Path,
    staged_sec: &Path,
    staged_nh_plist: &Path,
) -> Result<String, String> {
    let q_scli = posix_single_quote(&src_cli.to_string_lossy())?;
    let q_rnh = posix_single_quote(&root_nethelper_bin_path().to_string_lossy())?;
    let q_ssec = posix_single_quote(&staged_sec.to_string_lossy())?;
    let q_rsec = posix_single_quote(&root_nethelper_secret_path().to_string_lossy())?;
    let q_snplist = posix_single_quote(&staged_nh_plist.to_string_lossy())?;
    let q_rnplist = posix_single_quote(ROOT_NETHELPER_PLIST_PATH)?;
    let q_rsock = posix_single_quote(ROOT_NETHELPER_SOCK_PATH)?;
    Ok(format!(
        "cp -f {scli} {rnh}; chown root:wheel {rnh}; chmod 0755 {rnh}; \
         xattr -d com.apple.quarantine {rnh} 2>/dev/null || true; \
         codesign --verify --strict {rnh} >/dev/null 2>&1 || codesign --force --sign - {rnh}; \
         cp -f {ssec} {rsec}; chown root:wheel {rsec}; chmod 0600 {rsec}; \
         cp -f {snplist} {rnplist}; chown root:wheel {rnplist}; chmod 0644 {rnplist}; \
         if launchctl print system/{nh_lbl} >/dev/null 2>&1; then \
           launchctl bootout system/{nh_lbl} 2>/dev/null || true; \
           for _j in 1 2 3 4 5 6 7 8 9 10; do launchctl print system/{nh_lbl} >/dev/null 2>&1 || break; sleep 0.1; done; \
         fi; \
         rm -f {rsock} 2>/dev/null || true; \
         launchctl bootstrap system {rnplist}; \
         launchctl kickstart system/{nh_lbl} 2>/dev/null || true; ",
        scli = q_scli,
        rnh = q_rnh,
        ssec = q_ssec,
        rsec = q_rsec,
        snplist = q_snplist,
        rnplist = q_rnplist,
        rsock = q_rsock,
        nh_lbl = NETHELPER_LABEL,
    ))
}

pub fn render_nethelper_plist(_controller_port: u16) -> String {
    let bin = root_nethelper_bin_path();
    let secret_file = root_nethelper_secret_path();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{bin}</string>
    <string>nethelper-daemon</string>
    <string>--socket</string>
    <string>{sock}</string>
    <string>--secret-file</string>
    <string>{secret}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>ThrottleInterval</key>
  <integer>2</integer>
  <key>StandardOutPath</key>
  <string>/var/log/zhihui-matrix-nethelper.log</string>
  <key>StandardErrorPath</key>
  <string>/var/log/zhihui-matrix-nethelper.log</string>
</dict>
</plist>
"#,
        label = NETHELPER_LABEL,
        bin = bin.to_string_lossy(),
        sock = ROOT_NETHELPER_SOCK_PATH,
        secret = secret_file.to_string_lossy(),
    )
}

pub fn resolve_local_cli_binary_for_staging() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if exe.file_name().and_then(|n| n.to_str()) == Some("zhihui-matrix-cli") && exe.is_file() {
            return Some(exe);
        }
        if let Some(sibling) = exe.parent().map(|d| d.join("zhihui-matrix-cli")) {
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    [
        "/Applications/智绘矩阵.app/Contents/MacOS/zhihui-matrix-cli",
        "/opt/homebrew/bin/zhihui-matrix-cli",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum NetHelperAction {
    Ping,
    EnableSysproxy {
        mixed_port: u16,
        internal_domains: Vec<String>,
        exclude_cidrs: Vec<String>,
        tailscale_coexistence: bool,
        existing_original_bypass: BypassBackupMap,
    },
    RestoreSysproxy {
        touched_services: Vec<String>,
        original_bypass_by_service: BypassBackupMap,
    },
    ResetDhcpDns {
        service: String,
    },
    StartConcordDaemon,
    StopConcordDaemon,
    UpgradeConcordCore {
        staged_binary_path: String,
        expected_sha256: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct NetHelperEnvelope {
    pub(super) secret: String,
    pub(super) action: NetHelperAction,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetHelperResponse {
    pub ok: bool,
    #[serde(default)] pub error: Option<String>,
    #[serde(default)] pub touched_services: Vec<String>,
    #[serde(default)] pub saved_bypass: BypassBackupMap,
    #[serde(default)] pub restored_services: Vec<String>,
    #[serde(default)] pub protocol: u32,
}

fn fallback_tcp_addr(controller_port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), nethelper_port(controller_port))
}

pub fn call_nethelper(controller_port: u16, secret: &str, action: NetHelperAction) -> Result<NetHelperResponse, String> {
    let io_ms = if matches!(action, NetHelperAction::UpgradeConcordCore { .. }) { 25_000 } else { 6_000 };
    nethelper_transport::call_nethelper_with_fallback(
        Path::new(ROOT_NETHELPER_SOCK_PATH), fallback_tcp_addr(controller_port), secret, action, io_ms,
    )
}

pub fn is_nethelper_protocol_compatible(protocol: u32) -> bool {
    (MIN_COMPATIBLE_NETHELPER_PROTOCOL..=NETHELPER_PROTOCOL_VERSION).contains(&protocol)
}

pub(crate) fn probe_nethelper_protocol(addr: SocketAddr, secret: &str) -> Option<u32> {
    nethelper_transport::send_request_to_addr(addr, secret, &NetHelperAction::Ping, 180, 800).ok().map(|r| r.protocol)
}

pub fn probe_active_nethelper_protocol(controller_port: u16, secret: &str) -> Option<u32> {
    nethelper_transport::probe_active_protocol_with_fallback(
        Path::new(ROOT_NETHELPER_SOCK_PATH), fallback_tcp_addr(controller_port), secret,
    )
}

pub fn is_nethelper_authenticated(controller_port: u16, secret: &str) -> bool {
    probe_active_nethelper_protocol(controller_port, secret).map(is_nethelper_protocol_compatible).unwrap_or(false)
}

pub fn request_nethelper_start_concord(controller_port: u16, secret: &str) -> Result<(), String> {
    call_nethelper(controller_port, secret, NetHelperAction::StartConcordDaemon).map(|_| ())
}

pub fn request_nethelper_stop_concord(controller_port: u16, secret: &str) -> Result<(), String> {
    call_nethelper(controller_port, secret, NetHelperAction::StopConcordDaemon).map(|_| ())
}

pub fn request_nethelper_upgrade_concord(
    controller_port: u16,
    secret: &str,
    staged_path: &Path,
    expected_sha256: &str,
) -> Result<(), String> {
    call_nethelper(
        controller_port,
        secret,
        NetHelperAction::UpgradeConcordCore {
            staged_binary_path: staged_path.to_string_lossy().into_owned(),
            expected_sha256: expected_sha256.trim().to_ascii_lowercase(),
        },
    )
    .map(|_| ())
}

fn run_launchctl_concord(args: &[&str], tolerate_not_running: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("launchctl")
            .args(args)
            .output()
            .map_err(|e| format!("调用 launchctl 失败: {}", e))?;
        if out.status.success() {
            return Ok(());
        }
        let detail = format!(
            "{} {}",
            String::from_utf8_lossy(&out.stderr).trim(),
            String::from_utf8_lossy(&out.stdout).trim()
        );
        let low = detail.to_ascii_lowercase();
        if tolerate_not_running
            && (low.contains("no process") || low.contains("no such process") || low.contains("not running"))
        {
            return Ok(());
        }
        Err(format!("launchctl {:?} 失败: {}", args, detail.trim()))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (args, tolerate_not_running);
        Err("当前非 macOS 环境不支持 launchctl".to_string())
    }
}

fn prepare_root_executable_perms_and_sign(bin_path: &Path, dir_owned_by_root: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        fs::set_permissions(bin_path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod 0755 失败: {}", e))?;
        if dir_owned_by_root {
            let out = Command::new("/usr/sbin/chown")
                .arg("root:wheel")
                .arg(bin_path)
                .output()
                .map_err(|e| format!("调用 chown 失败: {}", e))?;
            if !out.status.success() {
                return Err(format!("chown root:wheel 失败: {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("xattr").args(["-d", "com.apple.quarantine"]).arg(bin_path).output();
        let sign = Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(bin_path)
            .output()
            .map_err(|e| format!("调用 codesign 失败: {}", e))?;
        if !sign.status.success() {
            return Err(format!("adhoc codesign 签名失败: {}", String::from_utf8_lossy(&sign.stderr).trim()));
        }
    }
    Ok(())
}

pub(crate) fn upgrade_concord_core_in_dir<F>(
    concord_dir: &Path,
    staged_path: &Path,
    expected_sha256: &str,
    kickstart_fn: F,
) -> Result<(), String>
where
    F: Fn() -> Result<(), String>,
{
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err("无效的 expected_sha256（须为 64 位小写十六进制哈希）".to_string());
    }
    if !staged_path.is_absolute() {
        return Err("staged_binary_path 必须为绝对路径".to_string());
    }
    let meta = fs::symlink_metadata(staged_path)
        .map_err(|_| "未找到待升级的暂存 Concord 二进制文件".to_string())?;
    if !meta.file_type().is_file() || meta.file_type().is_symlink() {
        return Err("安全拦截：暂存 Concord 二进制不是普通文件或存在符号链接".to_string());
    }
    let actual_sha = sha256_file(staged_path)?;
    if actual_sha != expected_sha256 {
        return Err(format!("安全拦截：暂存二进制 SHA-256 不匹配（期望 {}，实际 {}）", expected_sha256, actual_sha));
    }

    #[cfg(unix)]
    let dir_owned_by_root = fs::metadata(concord_dir).map(|m| m.uid() == 0).unwrap_or(false);
    #[cfg(not(unix))]
    let dir_owned_by_root = false;

    let tmp_new = concord_dir.join("concord.upgrade.tmp");
    let _ = fs::remove_file(&tmp_new);
    fs::copy(staged_path, &tmp_new).map_err(|e| format!("复制新内核至守护目录失败: {}", e))?;
    if sha256_file(&tmp_new).ok().as_deref() != Some(expected_sha256) {
        let _ = fs::remove_file(&tmp_new);
        return Err("安全拦截：守护目录暂存副本 SHA-256 二次校验未通过".to_string());
    }
    if let Err(e) = prepare_root_executable_perms_and_sign(&tmp_new, dir_owned_by_root) {
        let _ = fs::remove_file(&tmp_new);
        return Err(e);
    }

    let safe_idle = concord_dir.join("workdir/safe-idle.yaml");
    let check_out = Command::new(&tmp_new).args(["-t", "-c"]).arg(&safe_idle).output().map_err(|e| {
        let _ = fs::remove_file(&tmp_new);
        format!("新 Concord 内核在本机试运行失败: {}", e)
    })?;
    if !check_out.status.success() {
        let _ = fs::remove_file(&tmp_new);
        let detail = format!("{} {}", String::from_utf8_lossy(&check_out.stderr).trim(), String::from_utf8_lossy(&check_out.stdout).trim());
        return Err(format!("新 Concord 内核预检 (-t) 未通过: {}", detail.trim()));
    }

    let target_bin = concord_dir.join("concord");
    let backup_bin = concord_dir.join("concord.prev");
    let had_existing = target_bin.is_file();
    if had_existing {
        let _ = fs::remove_file(&backup_bin);
        if let Err(e) = fs::copy(&target_bin, &backup_bin) {
            let _ = fs::remove_file(&tmp_new);
            return Err(format!("备份旧版 Concord 至 concord.prev 失败: {}", e));
        }
        #[cfg(unix)]
        let _ = fs::set_permissions(&backup_bin, fs::Permissions::from_mode(0o755));
    }

    let install_res = fs::rename(&tmp_new, &target_bin)
        .map_err(|e| format!("原子安装新 Concord 失败: {}", e))
        .and_then(|_| kickstart_fn());

    if let Err(err) = install_res {
        let _ = fs::remove_file(&tmp_new);
        if had_existing && backup_bin.is_file() {
            let rb_tmp = concord_dir.join("concord.rollback.tmp");
            if fs::copy(&backup_bin, &rb_tmp).is_ok() {
                let _ = prepare_root_executable_perms_and_sign(&rb_tmp, dir_owned_by_root);
                let _ = fs::rename(&rb_tmp, &target_bin);
            } else {
                let _ = fs::rename(&backup_bin, &target_bin);
            }
            let _ = kickstart_fn();
        }
        return Err(format!("{}（已自动回滚至升级前版本 concord.prev）", err));
    }
    Ok(())
}

pub(super) fn dispatch_action(action: NetHelperAction) -> NetHelperResponse {
    let ok_resp = || NetHelperResponse { ok: true, ..Default::default() };
    let err_resp = |msg: String| NetHelperResponse { ok: false, error: Some(msg), ..Default::default() };
    let svc = format!("system/{}", DAEMON_LABEL);
    match action {
        NetHelperAction::Ping => ok_resp(),
        NetHelperAction::EnableSysproxy {
            mixed_port, internal_domains, exclude_cidrs, tailscale_coexistence, existing_original_bypass,
        } => {
            if mixed_port < 1024 {
                return err_resp("拒绝设置小于 1024 的特权代理端口".to_string());
            }
            match enable_system_proxy_local(
                mixed_port, &internal_domains, &exclude_cidrs, tailscale_coexistence, &existing_original_bypass,
            ) {
                Ok((touched, saved)) => NetHelperResponse {
                    ok: true, touched_services: touched, saved_bypass: saved, ..Default::default()
                },
                Err(e) => err_resp(e),
            }
        }
        NetHelperAction::RestoreSysproxy { touched_services, original_bypass_by_service } => NetHelperResponse {
            ok: true,
            restored_services: restore_services_proxy_local(&touched_services, &original_bypass_by_service),
            ..Default::default()
        },
        NetHelperAction::ResetDhcpDns { service } => {
            if !list_physical_network_services().iter().any(|s| s == &service) {
                return err_resp(format!("未知或非物理网络服务: {}", service));
            }
            match reset_service_persistent_dns_local(&service) {
                Ok(()) => NetHelperResponse { ok: true, restored_services: vec![service], ..Default::default() },
                Err(e) => err_resp(e),
            }
        }
        NetHelperAction::StartConcordDaemon => run_launchctl_concord(&["kickstart", &svc], false)
            .map(|_| ok_resp())
            .unwrap_or_else(err_resp),
        NetHelperAction::StopConcordDaemon => run_launchctl_concord(&["kill", "SIGTERM", &svc], true)
            .map(|_| ok_resp())
            .unwrap_or_else(err_resp),
        NetHelperAction::UpgradeConcordCore { staged_binary_path, expected_sha256 } => {
            upgrade_concord_core_in_dir(
                Path::new(ROOT_CONCORD_DIR),
                Path::new(&staged_binary_path),
                &expected_sha256,
                || run_launchctl_concord(&["kickstart", "-k", &svc], false),
            )
            .map(|_| ok_resp())
            .unwrap_or_else(err_resp)
        }
    }
}
