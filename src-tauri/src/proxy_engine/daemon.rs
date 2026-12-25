#[path = "daemon_plist.rs"]
mod daemon_plist;

use super::binary_mgr::{
    import_geo_files_from_verge_if_available, pinned_concord_asset_for_current_platform,
    user_concord_bin_path,
};
#[cfg(target_os = "macos")]
use super::daemon_health::DeployStage;
use super::daemon_health::{emit_deploy_progress, read_concord_log_tail};
#[cfg(target_os = "macos")]
use super::nethelper::is_nethelper_authenticated;
use super::nethelper::{
    render_nethelper_plist, resolve_local_cli_binary_for_staging, NETHELPER_LABEL,
    ROOT_NETHELPER_PLIST_PATH,
};
use super::types::proxy_work_dir;
use crate::clash_verge::query_controller_live_over_http;
use crate::loopback_http::loopback_http_request;
#[cfg(target_os = "macos")]
use crate::security::atomic_write_file;
use crate::security::sha256_file;
#[cfg(test)]
pub(crate) use daemon_plist::build_daemon_deploy_shell_script;
use daemon_plist::build_full_daemon_stack_script;
pub use daemon_plist::{
    posix_single_quote, render_daemon_plist, render_idle_sleep_yaml, render_safe_idle_yaml,
    CONCORD_MEMORY_LIMIT_BYTES,
};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
use std::thread;
use std::time::Duration;

pub const DAEMON_LABEL: &str = "org.secobse.zhihui-matrix.concord";
pub const ROOT_APP_SUPPORT_DIR: &str = "/Library/Application Support/ZhihuiMatrix";
pub const ROOT_CONCORD_DIR: &str = "/Library/Application Support/ZhihuiMatrix/concord";
pub const ROOT_PLIST_PATH: &str =
    "/Library/LaunchDaemons/org.secobse.zhihui-matrix.concord.plist";

pub fn root_concord_bin_path() -> PathBuf {
    Path::new(ROOT_CONCORD_DIR).join("concord")
}

pub fn root_concord_work_dir() -> PathBuf {
    Path::new(ROOT_CONCORD_DIR).join("workdir")
}

pub fn is_daemon_plist_present() -> bool {
    Path::new(ROOT_PLIST_PATH).exists()
}

pub fn is_daemon_loaded() -> bool {
    #[cfg(target_os = "macos")]
    {
        Command::new("launchctl")
            .args(["print", &format!("system/{}", DAEMON_LABEL)])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn is_root_binary_ownership_safe(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = fs::metadata(path) {
            return meta.uid() == 0 && (meta.mode() & 0o022) == 0;
        }
        false
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn is_daemon_controller_authenticated(controller_port: u16, secret: &str) -> bool {
    let addr = format!("127.0.0.1:{}", controller_port);
    query_controller_live_over_http(&addr, Some(secret)).is_some()
}

/// True only when BOTH the Concord core controller AND the root `zhihui-matrix-nethelper`
/// (which executes `networksetup` under `is-root` without macOS password dialogs) are live.
pub fn is_daemon_stack_ready(controller_port: u16, secret: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        is_daemon_controller_authenticated(controller_port, secret)
            && is_nethelper_authenticated(controller_port, secret)
    }
    #[cfg(not(target_os = "macos"))]
    {
        is_daemon_controller_authenticated(controller_port, secret)
    }
}

/// Removes legacy v2.0.0 `org.secobse.zhihui-matrix.guardian` 30s LaunchAgent if left over from an earlier run.
pub fn cleanup_legacy_guardian_agent_if_present() {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            let plist = home.join("Library/LaunchAgents/org.secobse.zhihui-matrix.guardian.plist");
            if plist.exists() {
                let _ = Command::new("launchctl")
                    .args(["unload", &plist.to_string_lossy()])
                    .output();
                let _ = fs::remove_file(&plist);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn run_admin_shell_script(script: &str) -> Result<(), String> {
    let escaped = script.replace('\\', "\\\\").replace('"', "\\\"");
    let osa = format!(
        "do shell script \"{}\" with administrator privileges",
        escaped
    );
    let out = Command::new("osascript")
        .args(["-e", &osa])
        .output()
        .map_err(|e| format!("请求 macOS 管理员授权失败: {}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("-128") || err.to_lowercase().contains("canceled") {
            Err("已取消管理员授权，原生守护服务未变更".to_string())
        } else {
            Err(format!("部署 Concord 守护服务失败: {}", err.trim()))
        }
    }
}

/// Zero-downtime in-memory hot reload via `PUT /configs?force=true` over pooled loopback Keep-Alive HTTP
/// (zero temporary disk writes, zero `curl` child processes, zero `ps` argument exposure).
pub fn hot_reload_concord_payload(
    ctrl_addr: &str,
    secret: &str,
    yaml_payload: &str,
) -> Result<(), String> {
    let body_bytes = serde_json::to_vec(&serde_json::json!({
        "path": "",
        "payload": yaml_payload
    }))
    .map_err(|e| format!("序列化热重载请求失败: {}", e))?;

    let (code, body) = loopback_http_request(
        ctrl_addr,
        Some(secret),
        "PUT",
        "/configs?force=true",
        Some(&body_bytes),
        Duration::from_secs(6),
    )?
    .ok_or_else(|| "连接 Concord 控制接口执行热重载失败".to_string())?;

    if code == 200 || code == 204 {
        Ok(())
    } else {
        Err(format!("Concord 热重载返回 HTTP {}: {}", code, body.trim()))
    }
}

/// Switches the running LaunchDaemon into zero-port, zero-utun, zero-DNS idle sleep without `bootout` or password prompt.
pub fn switch_daemon_to_idle_sleep(controller_port: u16, secret: &str) -> Result<bool, String> {
    let ctrl_addr = format!("127.0.0.1:{}", controller_port);
    if query_controller_live_over_http(&ctrl_addr, Some(secret)).is_none() {
        return Ok(false);
    }
    let idle_yaml = render_idle_sleep_yaml(controller_port, secret);
    hot_reload_concord_payload(&ctrl_addr, secret, &idle_yaml)?;
    Ok(true)
}

/// Releases `utun`/ports cleanly and stops Concord via `nethelper` (`SIGTERM` -> `0 MB` RAM under `SuccessfulExit = false`).
pub fn stop_daemon_to_zero_mb(controller_port: u16, secret: &str) -> Result<(), String> {
    let ctrl_addr = format!("127.0.0.1:{}", controller_port);
    if query_controller_live_over_http(&ctrl_addr, Some(secret)).is_some() {
        let _ = loopback_http_request(
            &ctrl_addr,
            Some(secret),
            "DELETE",
            "/connections",
            None,
            Duration::from_millis(800),
        );
        let idle_yaml = render_idle_sleep_yaml(controller_port, secret);
        let _ = hot_reload_concord_payload(&ctrl_addr, secret, &idle_yaml);
    }
    #[cfg(target_os = "macos")]
    {
        super::nethelper::request_nethelper_stop_concord(controller_port, secret)?;
        for _ in 0..30 {
            if !is_daemon_controller_authenticated(controller_port, secret) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        if !is_daemon_controller_authenticated(controller_port, secret) {
            Ok(())
        } else {
            Err("等待 Concord 守护退出零内存休眠态超时".to_string())
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = thread::yield_now;
        Err("当前平台不支持 LaunchDaemon 零内存休眠控制".to_string())
    }
}

/// Wakes a `0 MB` sleeping Concord LaunchDaemon passwordlessly via root `zhihui-matrix-nethelper`.
/// Returns `Ok(true)` if woken and controller authenticated within 3.5s, `Ok(false)` if wake not applicable.
pub fn wake_daemon_via_nethelper_if_needed(
    controller_port: u16,
    secret: &str,
) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        if !is_daemon_controller_authenticated(controller_port, secret)
            && is_daemon_plist_present()
            && is_nethelper_authenticated(controller_port, secret)
        {
            super::nethelper::request_nethelper_start_concord(controller_port, secret)?;
            for _ in 0..35 {
                thread::sleep(Duration::from_millis(100));
                if is_daemon_controller_authenticated(controller_port, secret) {
                    return Ok(true);
                }
            }
            if is_daemon_controller_authenticated(controller_port, secret) {
                return Ok(true);
            }
            return Err("通过免密网络助手唤醒 Concord 守护超时".to_string());
        }
        Ok(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (controller_port, secret);
        Ok(false)
    }
}

/// One-time administrator deployment (or repair) of BOTH the Safe-Idle Concord LaunchDaemon
/// AND the root `zhihui-matrix-nethelper` daemon in a single password prompt.
pub fn deploy_or_repair_daemon_service(
    mixed_port: u16,
    controller_port: u16,
    controller_secret: &str,
) -> Result<(), String> {
    deploy_or_repair_daemon_service_with_sha(mixed_port, controller_port, controller_secret, None)
}

pub fn deploy_or_repair_daemon_service_with_sha(
    mixed_port: u16,
    controller_port: u16,
    controller_secret: &str,
    verified_sha_override: Option<&str>,
) -> Result<(), String> {
    let root_bin = root_concord_bin_path();
    let user_bin = user_concord_bin_path();
    let reuse_existing_root_bin = !user_bin.exists() && is_root_binary_ownership_safe(&root_bin);

    if !reuse_existing_root_bin {
        let expected_sha = match verified_sha_override {
            Some(sha) => sha,
            None => pinned_concord_asset_for_current_platform()?.1,
        };
        if !user_bin.exists() {
            return Err("请先点击「部署 Concord 守护引擎」下载并校验内核二进制".to_string());
        }
        let actual_sha = sha256_file(&user_bin)?;
        if !actual_sha.eq_ignore_ascii_case(expected_sha) {
            return Err("安全拦截：用户态暂存 Concord 二进制哈希校验未通过，拒绝提权部署".to_string());
        }
    }

    #[cfg(target_os = "macos")]
    {
        let user_workdir = proxy_work_dir();
        let _ = import_geo_files_from_verge_if_available(&user_workdir);

        let staging_dir = user_workdir.join("daemon_staging");
        let _ = fs::create_dir_all(&staging_dir);
        let staged_idle = staging_dir.join("safe-idle.yaml");
        let staged_plist = staging_dir.join("concord.plist");
        let staged_sec = staging_dir.join("nethelper.secret");
        let staged_nh_plist = staging_dir.join("nethelper.plist");

        let idle_yaml = render_safe_idle_yaml(mixed_port, controller_port, controller_secret);
        atomic_write_file(&staged_idle, idle_yaml.as_bytes(), true)?;
        atomic_write_file(&staged_plist, render_daemon_plist().as_bytes(), true)?;
        atomic_write_file(&staged_sec, controller_secret.as_bytes(), true)?;
        atomic_write_file(
            &staged_nh_plist,
            render_nethelper_plist(controller_port).as_bytes(),
            true,
        )?;

        let cli_bin = resolve_local_cli_binary_for_staging();
        let helper_ref = cli_bin
            .as_deref()
            .map(|p| (p, staged_sec.as_path(), staged_nh_plist.as_path()));

        let script = build_full_daemon_stack_script(
            &user_bin,
            reuse_existing_root_bin,
            &user_workdir,
            &staged_idle,
            &staged_plist,
            helper_ref,
        )?;

        emit_deploy_progress(DeployStage::Authorize);
        let res = run_admin_shell_script(&script);
        let _ = fs::remove_dir_all(&staging_dir);
        res?;
        emit_deploy_progress(DeployStage::WaitOnline);

        let ctrl_addr = format!("127.0.0.1:{}", controller_port);
        let expect_helper = cli_bin.is_some();
        for _ in 0..40 {
            thread::sleep(Duration::from_millis(200));
            let core_ok =
                query_controller_live_over_http(&ctrl_addr, Some(controller_secret)).is_some();
            let helper_ok =
                !expect_helper || is_nethelper_authenticated(controller_port, controller_secret);
            if core_ok && helper_ok {
                return Ok(());
            }
        }
        let detail = read_concord_log_tail()
            .map(|l| format!("（守护日志: {}）", l))
            .unwrap_or_default();
        Err(format!(
            "Concord 守护服务已安装，但等待本地控制端口就绪超时{}",
            detail
        ))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (
            mixed_port,
            controller_port,
            controller_secret,
            proxy_work_dir,
            import_geo_files_from_verge_if_available,
            Duration::from_millis(1),
            thread::yield_now,
            emit_deploy_progress,
            read_concord_log_tail,
            build_full_daemon_stack_script,
            render_nethelper_plist,
            resolve_local_cli_binary_for_staging,
            NETHELPER_LABEL,
            ROOT_NETHELPER_PLIST_PATH,
        );
        Err("当前非 macOS 环境不支持 LaunchDaemon 部署".to_string())
    }
}

/// Ensures BOTH the Concord LaunchDaemon and root `zhihui-matrix-nethelper` are live (waking from `0 MB`
/// sleep passwordlessly via `nethelper` first, or deploying once if absent) and hot-reloads YAML.
/// Returns `true` ONLY when a (password-prompting) deployment was performed.
pub fn ensure_daemon_ready_and_reload(
    validated_yaml: &str,
    mixed_port: u16,
    controller_port: u16,
    controller_secret: &str,
) -> Result<bool, String> {
    let ctrl_addr = format!("127.0.0.1:{}", controller_port);
    let _ = wake_daemon_via_nethelper_if_needed(controller_port, controller_secret);
    let needs_deploy = !is_daemon_stack_ready(controller_port, controller_secret);
    if needs_deploy {
        deploy_or_repair_daemon_service(mixed_port, controller_port, controller_secret)?;
    }
    hot_reload_concord_payload(&ctrl_addr, controller_secret, validated_yaml)?;
    Ok(needs_deploy)
}

/// Explicit one-click uninstallation of Concord & NetHelper LaunchDaemons and root dir.
pub fn uninstall_daemon_completely() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if !is_daemon_plist_present()
            && !Path::new(ROOT_NETHELPER_PLIST_PATH).exists()
            && !Path::new(ROOT_CONCORD_DIR).exists()
        {
            return Ok(());
        }
        let q_rplist = posix_single_quote(ROOT_PLIST_PATH)?;
        let q_rnplist = posix_single_quote(ROOT_NETHELPER_PLIST_PATH)?;
        let q_root = posix_single_quote(ROOT_CONCORD_DIR)?;
        let script = format!(
            "launchctl bootout system/{label} 2>/dev/null || true; \
             launchctl bootout system/{nh_lbl} 2>/dev/null || true; \
             rm -f {rplist} {rnplist}; \
             rm -rf {root}",
            label = DAEMON_LABEL,
            nh_lbl = NETHELPER_LABEL,
            rplist = q_rplist,
            rnplist = q_rnplist,
            root = q_root
        );
        run_admin_shell_script(&script)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}
