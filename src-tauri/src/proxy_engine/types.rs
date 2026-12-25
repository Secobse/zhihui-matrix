use crate::models::BridgeConfig;
use crate::security::{atomic_write_file, set_restrictive_dir_perms, set_restrictive_file_perms};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;

pub const DEFAULT_MIXED_PORT: u16 = 17990;
pub const DEFAULT_CONTROLLER_PORT: u16 = 19190;
/// Injected selector that AI tools / AI web portals are routed through.
pub const AI_GROUP: &str = "🤖 AI";

pub fn outbound_mode_label(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "global" => "全局代理",
        "direct" => "直连出站",
        _ => "规则分流",
    }
}

pub fn access_mode_label(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "hybrid" => "系统代理 + TUN",
        "tun" => "TUN 增强",
        "sysproxy" => "系统代理",
        _ => "关闭",
    }
}

pub fn mode_uses_sysproxy(mode: &str) -> bool {
    matches!(mode.trim().to_ascii_lowercase().as_str(), "sysproxy" | "hybrid")
}

pub fn mode_uses_tun(mode: &str) -> bool {
    matches!(mode.trim().to_ascii_lowercase().as_str(), "tun" | "hybrid")
}

pub fn compose_access_mode(sysproxy_on: bool, tun_on: bool) -> &'static str {
    match (sysproxy_on, tun_on) {
        (true, true) => "hybrid",
        (true, false) => "sysproxy",
        (false, true) => "tun",
        (false, false) => "off",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStateFile {
    pub owner: String,       // "none" | "native" | "verge"
    pub access_mode: String, // "tun" | "sysproxy" | "off"
    pub core_pid: Option<u32>,
    pub zhihui_matrix_pid: Option<u32>,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub touched_services: Vec<String>,
    #[serde(default)]
    pub original_bypass_by_service: HashMap<String, Vec<String>>,
    pub started_at: String,
}

impl Default for EngineStateFile {
    fn default() -> Self {
        Self {
            owner: "none".to_string(),
            access_mode: "off".to_string(),
            core_pid: None,
            zhihui_matrix_pid: None,
            mixed_port: DEFAULT_MIXED_PORT,
            controller_port: DEFAULT_CONTROLLER_PORT,
            touched_services: Vec::new(),
            original_bypass_by_service: HashMap::new(),
            started_at: String::new(),
        }
    }
}

fn default_keep_silent_port() -> bool {
    true
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnginePrefsFile {
    pub last_access_mode: String,   // "tun" | "sysproxy" | "off"
    pub last_outbound_mode: String, // "rule" | "global" | "direct"
    pub active_subscription_id: Option<String>,
    pub main_region: String,
    pub ai_region: String,
    pub mixed_port: u16,
    pub controller_port: u16,
    #[serde(default = "default_keep_silent_port")]
    pub keep_silent_port_on_off: bool,
    #[serde(default = "default_true")]
    pub show_menubar_speed: bool,
}

pub type ProxyEnginePrefs = EnginePrefsFile;

impl Default for EnginePrefsFile {
    fn default() -> Self {
        Self {
            last_access_mode: "off".to_string(),
            last_outbound_mode: "rule".to_string(),
            active_subscription_id: None,
            main_region: "HK".to_string(),
            ai_region: "JP".to_string(),
            mixed_port: DEFAULT_MIXED_PORT,
            controller_port: DEFAULT_CONTROLLER_PORT,
            keep_silent_port_on_off: true,
            show_menubar_speed: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxySubscriptionRecord {
    pub id: String,
    pub name: String,
    pub url: String, // Stored 0600 locally only; never serialized directly to frontend
    pub user_agent: String,
    pub update_interval_hours: u32,
    pub enabled: bool,
    pub sort_order: i32,
    pub last_updated_at: Option<String>,
    pub last_error: Option<String>,
    pub upload_bytes: Option<u64>,
    pub download_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub expire_unix: Option<i64>,
    pub node_count: usize,
    #[serde(default)]
    pub region_counts: HashMap<String, usize>,
    #[serde(default)]
    pub one_time_link_expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxySubscriptionInfo {
    pub id: String,
    pub name: String,
    pub url_masked: String,
    pub user_agent: String,
    pub update_interval_hours: u32,
    pub enabled: bool,
    pub sort_order: i32,
    pub last_updated_at: Option<String>,
    pub last_error: Option<String>,
    pub upload_bytes: Option<u64>,
    pub download_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub expire_unix: Option<i64>,
    pub node_count: usize,
    pub region_counts: HashMap<String, usize>,
    #[serde(default)]
    pub one_time_link_expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSubscriptionInput {
    pub id: Option<String>,
    pub name: String,
    pub url: Option<String>,
    pub user_agent: Option<String>,
    pub update_interval_hours: Option<u32>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyUserRule {
    pub id: String,
    pub kind: String,
    pub payload: String,
    pub target: String, // "DIRECT" | "MAIN" | "AI" | "REJECT"
    pub enabled: bool,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConcordBinaryStatus {
    pub installed: bool,
    pub version: String,
    pub binary_path: String,
    pub sha256_verified: bool,
    pub pinned_sha256: String,
    pub arch: String,
    pub geo_ready: bool,
    pub tun_daemon_installed: bool,
    pub tun_daemon_running: bool,
    /// `not_installed` | `online` | `crashing` | `helper_missing`
    pub daemon_health: String,
    /// Last non-empty line of `/var/log/zhihui-matrix-concord.log` while crash-looping.
    pub daemon_last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreVerificationCheck {
    pub id: String,
    pub title: String,
    pub passed: bool,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreTransactionReport {
    pub success: bool,
    pub restored_at: String,
    pub steps: Vec<String>,
    pub checks: Vec<RestoreVerificationCheck>,
    pub requires_dns_confirm: bool,
    pub dns_diff_summary: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArbiterConflictInfo {
    pub detected_at: String,
    pub reasons: Vec<String>,
    pub verge_process_running: bool,
    pub verge_ports_listening: Vec<u16>,
    pub verge_system_proxy_endpoint: Option<String>,
    pub verge_auto_launch_enabled: bool,
    pub verge_proxy_guard_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProxyNodeItem {
    pub name: String,
    /// Concord outbound type, e.g. `AnyTLS` / `Fallback` / `Selector` / `Direct`.
    pub kind: String,
    pub is_group: bool,
    pub delay_ms: Option<u32>,
    /// `false` once the latest health check / delay test failed.
    pub alive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProxyGroupRuntime {
    pub name: String,
    /// `select` | `fallback` | `url-test` | ...
    pub group_type: String,
    /// `main` | `ai` | `region` | `service`
    pub role: String,
    pub now: Option<String>,
    /// Manually pinned member of an auto-failover group (cleared automatically when it dies).
    pub fixed: Option<String>,
    pub members: Vec<ProxyNodeItem>,
}

/// Read-only status of the silently applied local-environment guards.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentGuardStatus {
    pub intranet_suffixes: Vec<String>,
    pub intranet_dns: Vec<String>,
    pub tailscale_running: bool,
    pub tailscale_iface: Option<String>,
    pub tailscale_ip: Option<String>,
    /// `127.0.0.1:<mixed-port>` is accepting connections (Hermes / CLI tools keep working when "off").
    pub standby_port_listening: bool,
    pub can_undo_rule_change: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyEngineSnapshot {
    pub phase: String,
    pub owner: String,
    pub access_mode: String,
    pub desired_access_mode: String,
    pub outbound_mode: String,
    pub active_subscription_id: Option<String>,
    pub subscriptions: Vec<ProxySubscriptionInfo>,
    pub user_rules: Vec<ProxyUserRule>,
    pub binary: ConcordBinaryStatus,
    pub core_running: bool,
    pub core_pid: Option<u32>,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub conflict: Option<ArbiterConflictInfo>,
    pub main_group_name: String,
    pub ai_group_name: String,
    pub groups: Vec<ProxyGroupRuntime>,
    pub guard: EnvironmentGuardStatus,
    pub last_error: Option<String>,
    pub updated_at: String,
    /// One-shot notices delivered exactly once.
    #[serde(default)]
    pub notices: Vec<String>,
    /// Outcome message of the command that produced this snapshot (e.g. Clash Verge hand-off).
    #[serde(default)]
    pub action_message: Option<String>,
}

/// One item of the "网络急救" quick check.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickCheckItem {
    pub id: String,
    pub title: String,
    /// `ok` | `warn` | `fail` | `skip`
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickCheckReport {
    pub checked_at: String,
    pub items: Vec<QuickCheckItem>,
    pub healthy: bool,
}

pub fn now_utc_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn proxy_root_dir() -> PathBuf {
    let base = crate::app_paths::app_data_dir();
    let dir = base.join("proxy");
    let _ = fs::create_dir_all(&dir);
    set_restrictive_dir_perms(&base);
    set_restrictive_dir_perms(&dir);
    dir
}

pub fn proxy_subs_dir() -> PathBuf {
    let dir = proxy_root_dir().join("subs");
    let _ = fs::create_dir_all(&dir);
    set_restrictive_dir_perms(&dir);
    dir
}

pub fn proxy_work_dir() -> PathBuf {
    let dir = proxy_root_dir().join("workdir");
    let _ = fs::create_dir_all(&dir);
    set_restrictive_dir_perms(&dir);
    dir
}

pub fn proxy_secrets_dir() -> PathBuf {
    let base = crate::app_paths::app_data_dir();
    let dir = base.join("secrets");
    let _ = fs::create_dir_all(&dir);
    set_restrictive_dir_perms(&dir);
    dir
}

pub fn load_or_create_controller_secret() -> Result<String, String> {
    let path = proxy_secrets_dir().join("concord_controller.secret");
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            set_restrictive_file_perms(&path);
            return Ok(trimmed.to_string());
        }
    }
    let mut buf = [0u8; 32];
    let mut f = fs::File::open("/dev/urandom")
        .map_err(|e| format!("读取系统随机熵源失败: {}", e))?;
    f.read_exact(&mut buf)
        .map_err(|e| format!("生成 256-bit 控制密钥失败: {}", e))?;
    let mut hex = String::with_capacity(64);
    for b in buf {
        hex.push_str(&format!("{:02x}", b));
    }
    atomic_write_file(&path, hex.as_bytes(), true)?;
    Ok(hex)
}

pub fn load_engine_state() -> EngineStateFile {
    let path = proxy_root_dir().join("engine_state.json");
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_engine_state(state: &EngineStateFile) -> Result<(), String> {
    let path = proxy_root_dir().join("engine_state.json");
    let bytes =
        serde_json::to_vec_pretty(state).map_err(|e| format!("序列化运行状态失败: {}", e))?;
    atomic_write_file(&path, &bytes, true)
}

pub fn load_engine_prefs() -> EnginePrefsFile {
    let path = proxy_root_dir().join("engine_prefs.json");
    let mut prefs: EnginePrefsFile = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    // The local `:mixed-port` is always kept alive when "off" so Hermes / CLI tools that pin
    // `HTTP(S)_PROXY=127.0.0.1:<port>` never lose connectivity (legacy 0 MB sleep is retired).
    prefs.keep_silent_port_on_off = true;
    prefs
}

pub fn save_engine_prefs(prefs: &EnginePrefsFile) -> Result<(), String> {
    let path = proxy_root_dir().join("engine_prefs.json");
    let bytes =
        serde_json::to_vec_pretty(prefs).map_err(|e| format!("序列化引擎偏好失败: {}", e))?;
    atomic_write_file(&path, &bytes, true)
}

pub fn load_shared_bridge_config() -> Option<BridgeConfig> {
    let path = proxy_root_dir().join("bridge_config.json");
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

pub fn save_shared_bridge_config(cfg: &BridgeConfig) -> Result<(), String> {
    let path = proxy_root_dir().join("bridge_config.json");
    let bytes =
        serde_json::to_vec_pretty(cfg).map_err(|e| format!("序列化分流配置失败: {}", e))?;
    atomic_write_file(&path, &bytes, true)
}
