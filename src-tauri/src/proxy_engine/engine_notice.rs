//! One-shot user-facing notices (e.g. automatic region-lock adjustments) drained into the next
//! `ProxyEngineSnapshot`, plus the outcome summary of an access-mode switch.
use super::types::access_mode_label;
use std::sync::{Mutex, OnceLock};

const MAX_PENDING_NOTICES: usize = 8;

fn notice_slot() -> &'static Mutex<Vec<String>> {
    static SLOT: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn push_engine_notice(msg: String) {
    if let Ok(mut g) = notice_slot().lock() {
        if g.iter().any(|m| m == &msg) {
            return;
        }
        if g.len() >= MAX_PENDING_NOTICES {
            g.remove(0);
        }
        g.push(msg);
    }
}

/// Drains pending notices; each notice is delivered to the frontend exactly once.
pub fn take_engine_notices() -> Vec<String> {
    notice_slot()
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

/// What actually happened while switching access mode (used for honest toast / tray copy).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AccessModeOutcome {
    /// External Clash Verge was quit and handed off before switching.
    pub verge_handed_off: bool,
    /// The root daemon stack had to be (re)deployed, i.e. a macOS password prompt was shown.
    pub daemon_deployed: bool,
}

fn spaced_label(mode: &str) -> String {
    let label = access_mode_label(mode);
    if label.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        format!(" {}", label)
    } else {
        label.to_string()
    }
}

pub fn access_mode_switch_message(mode: &str, outcome: &AccessModeOutcome) -> String {
    let normalized = mode.trim().to_ascii_lowercase();
    if normalized == "off" {
        return "已关闭代理并恢复系统默认".to_string();
    }
    let label = spaced_label(&normalized);
    match (outcome.verge_handed_off, outcome.daemon_deployed) {
        (true, true) => format!("已退出 Clash Verge 并切换至{}（已完成一次性系统授权）", label),
        (true, false) => format!("已退出 Clash Verge 并切换至{}", label),
        (false, true) => format!("已切换至{}（已完成一次性系统授权）", label),
        (false, false) => format!("已免密切换至{}", label),
    }
}
