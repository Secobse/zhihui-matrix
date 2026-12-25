//! Concord LaunchDaemon health classification (installed / online / crash-looping / helper missing),
//! lightweight log-tail reading, oversized-log truncation for the root daemons, and deploy-progress
//! events pushed to the frontend (`proxy-deploy-progress`).
use super::daemon::{is_daemon_controller_authenticated, is_daemon_plist_present};
#[cfg(target_os = "macos")]
use super::nethelper::is_nethelper_authenticated;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const CONCORD_LOG_PATH: &str = "/var/log/zhihui-matrix-concord.log";
pub const NETHELPER_LOG_PATH: &str = "/var/log/zhihui-matrix-nethelper.log";
/// Only the trailing bytes of the log are read so status polling stays cheap even for huge logs.
pub const LOG_TAIL_READ_BYTES: u64 = 4096;
/// Root daemon logs are truncated once they exceed this size.
pub const LOG_ROTATE_MAX_BYTES: u64 = 5 * 1024 * 1024;
const LOG_ROTATE_CHECK_INTERVAL: Duration = Duration::from_secs(600);
const MAX_LOG_LINE_CHARS: usize = 300;

pub const HEALTH_NOT_INSTALLED: &str = "not_installed";
pub const HEALTH_ONLINE: &str = "online";
pub const HEALTH_CRASHING: &str = "crashing";
pub const HEALTH_HELPER_MISSING: &str = "helper_missing";

fn truncate_chars(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        return raw.to_string();
    }
    let mut out: String = raw.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// Reads at most `max_bytes` from the end of `path` and returns the last non-empty line.
/// When reading starts mid-file the first (possibly cut) line is discarded.
pub fn read_last_nonempty_line(path: &Path, max_bytes: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(max_bytes);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.take(max_bytes).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.lines().collect();
    if start > 0 && lines.len() > 1 {
        lines.remove(0);
    }
    lines
        .iter()
        .rev()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(|l| truncate_chars(l, MAX_LOG_LINE_CHARS))
}

/// Last non-empty line of the Concord LaunchDaemon log (world-readable, tail-only read).
pub fn read_concord_log_tail() -> Option<String> {
    read_last_nonempty_line(Path::new(CONCORD_LOG_PATH), LOG_TAIL_READ_BYTES)
}

/// Pure predicate for intentional `0 MB` passwordless standby:
/// LaunchDaemon plist is installed, Concord core process is stopped (`!ctrl_authed`),
/// root `zhihui-matrix-nethelper` is live & authenticated (`nethelper_authed`), and access mode is `"off"`.
pub fn is_daemon_sleeping_zero_mb(
    daemon_installed: bool,
    ctrl_authed: bool,
    nethelper_authed: bool,
    access_mode: &str,
) -> bool {
    daemon_installed
        && !ctrl_authed
        && nethelper_authed
        && access_mode.trim().eq_ignore_ascii_case("off")
}

/// Pure classification used by the status panel:
/// - plist absent → `not_installed`
/// - core controller not answering → `crashing` (installed, but launchd keeps restarting it)
/// - core OK but nethelper missing / protocol mismatch → `helper_missing`
/// - both live → `online`
pub fn classify_daemon_health(plist_present: bool, core_live: bool, helper_live: bool) -> &'static str {
    if !plist_present {
        HEALTH_NOT_INSTALLED
    } else if !core_live {
        HEALTH_CRASHING
    } else if !helper_live {
        HEALTH_HELPER_MISSING
    } else {
        HEALTH_ONLINE
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonHealthReport {
    pub health: &'static str,
    pub last_error: Option<String>,
    pub running: bool,
    pub sleeping_zero_mb: bool,
}

fn helper_live(controller_port: u16, secret: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        is_nethelper_authenticated(controller_port, secret)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (controller_port, secret);
        true
    }
}

pub fn inspect_daemon_health(controller_port: u16, secret: Option<&str>) -> DaemonHealthReport {
    if !is_daemon_plist_present() {
        return DaemonHealthReport {
            health: HEALTH_NOT_INSTALLED,
            last_error: None,
            running: false,
            sleeping_zero_mb: false,
        };
    }
    let core_live = secret
        .map(|s| is_daemon_controller_authenticated(controller_port, s))
        .unwrap_or(false);
    let helper_ok = secret
        .map(|s| helper_live(controller_port, s))
        .unwrap_or(false);
    let state = super::types::load_engine_state();
    let sleeping_zero_mb =
        is_daemon_sleeping_zero_mb(true, core_live, helper_ok, &state.access_mode);
    let health = if sleeping_zero_mb {
        HEALTH_ONLINE
    } else {
        classify_daemon_health(true, core_live, helper_ok)
    };
    let last_error = if health == HEALTH_CRASHING {
        read_concord_log_tail()
    } else {
        None
    };
    DaemonHealthReport {
        health,
        last_error,
        running: (core_live && helper_ok) || sleeping_zero_mb,
        sleeping_zero_mb,
    }
}

/// Truncates `path` in place when it grows beyond `max_bytes` (launchd opens stdout with
/// `O_APPEND`, so the running daemon simply continues writing at the new end).
pub fn truncate_log_if_oversized(path: &Path, max_bytes: u64) -> bool {
    match fs::metadata(path) {
        Ok(meta) if meta.len() > max_bytes => OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)
            .is_ok(),
        _ => false,
    }
}

/// Background rotation loop run inside the root `zhihui-matrix-nethelper` daemon.
pub fn spawn_log_rotation_thread() {
    std::thread::spawn(|| loop {
        for p in [CONCORD_LOG_PATH, NETHELPER_LOG_PATH] {
            let _ = truncate_log_if_oversized(Path::new(p), LOG_ROTATE_MAX_BYTES);
        }
        std::thread::sleep(LOG_ROTATE_CHECK_INTERVAL);
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeployStage {
    Download,
    Authorize,
    WaitOnline,
}

impl DeployStage {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployStage::Download => "download",
            DeployStage::Authorize => "authorize",
            DeployStage::WaitOnline => "wait_online",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            DeployStage::Download => "正在下载并校验 Concord 内核…",
            DeployStage::Authorize => {
                "等待系统授权：请在 macOS 授权窗口中输入密码（窗口可能被主窗口遮挡）"
            }
            DeployStage::WaitOnline => "授权完成，正在等待守护进程上线…",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployProgressPayload {
    pub stage: &'static str,
    pub message: &'static str,
}

static PROGRESS_APP: OnceLock<AppHandle> = OnceLock::new();

pub fn register_deploy_progress_app(app: &AppHandle) {
    let _ = PROGRESS_APP.set(app.clone());
}

pub fn emit_deploy_progress(stage: DeployStage) {
    if let Some(app) = PROGRESS_APP.get() {
        let _ = app.emit(
            "proxy-deploy-progress",
            DeployProgressPayload {
                stage: stage.as_str(),
                message: stage.message(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy_engine::types::EnginePrefsFile;

    #[test]
    fn test_zero_mb_sleep_predicate_and_default_keep_silent_port() {
        assert!(EnginePrefsFile::default().keep_silent_port_on_off);
        let parsed: EnginePrefsFile = serde_json::from_str(
            r#"{"lastAccessMode":"off","lastOutboundMode":"rule","activeSubscriptionId":null,"mainRegion":"HK","aiRegion":"JP","mixedPort":17990,"controllerPort":19190}"#,
        )
        .expect("legacy prefs deserialize with default keep_silent_port_on_off=true");
        assert!(parsed.keep_silent_port_on_off);

        assert!(is_daemon_sleeping_zero_mb(true, false, true, "off"));
        assert!(!is_daemon_sleeping_zero_mb(false, false, true, "off"));
        assert!(!is_daemon_sleeping_zero_mb(true, true, true, "off"));
        assert!(!is_daemon_sleeping_zero_mb(true, false, false, "off"));
        assert!(!is_daemon_sleeping_zero_mb(true, false, true, "tun"));
        assert!(!is_daemon_sleeping_zero_mb(true, false, true, "sysproxy"));
    }
}
