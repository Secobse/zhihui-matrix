use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClashVergeStatus {
    pub detected: bool,
    pub config_dir: Option<String>,
    pub variant: String,
    pub mihomo_running: bool,
    pub mihomo_version: Option<String>,
    pub mode: String,
    pub tun_enabled_in_verge: bool,
    pub tun_enabled_in_runtime: bool,
    pub tun_device: Option<String>,
    pub dns_override_enabled: bool,
    pub system_proxy_enabled: bool,
    pub route_exclude_address: Vec<String>,
    pub runtime_route_exclude_address: Vec<String>,
    pub runtime_use_system_hosts: Option<bool>,
    pub runtime_fake_ip_filter: Vec<String>,
    pub runtime_nameserver_policy: Vec<NameserverPolicyEntry>,
    pub runtime_top_direct_rules: Vec<String>,
    pub script_path: Option<String>,
    pub script_has_managed_block: bool,
    pub external_controller: Option<String>,
    pub current_profile_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NameserverPolicyEntry {
    pub pattern: String,
    pub servers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalInterfaceInfo {
    pub name: String,
    pub ipv4: Option<String>,
    pub router: Option<String>,
    pub dns_servers: Vec<String>,
    pub search_domain: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkOverview {
    pub default_interface: Option<String>,
    pub default_gateway: Option<String>,
    pub default_is_tun: bool,
    pub physical_interfaces: Vec<PhysicalInterfaceInfo>,
    pub active_tun_interfaces: Vec<String>,
    pub system_dns_servers: Vec<String>,
    pub detected_internal_dns: Vec<String>,
    pub suggested_dhcp_iface: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TailscaleStatus {
    pub installed: bool,
    pub running: bool,
    pub ipv4: Option<String>,
    pub interface: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEntry {
    pub ip: String,
    pub domain: String,
    pub category: String, // "private" | "loopback" | "public"
    pub line_number: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheckItem {
    pub id: String,
    pub title: String,
    pub status: String, // "pass" | "warn" | "fail"
    pub summary: String,
    pub detail: String,
    pub fix_action: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_dns_mode() -> String {
    "dhcp".to_string()
}

fn default_dhcp_iface() -> String {
    "en0".to_string()
}

pub fn default_private_cidrs() -> Vec<String> {
    vec![
        "10.0.0.0/8".to_string(),
        "172.16.0.0/12".to_string(),
        "192.168.0.0/16".to_string(),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeConfig {
    #[serde(default)]
    pub internal_domains: Vec<String>,
    #[serde(default = "default_dns_mode")]
    pub dns_mode: String, // "dhcp" | "static"
    #[serde(default)]
    pub internal_dns: Vec<String>,
    #[serde(default = "default_dhcp_iface")]
    pub dhcp_interface: String,
    #[serde(default = "default_private_cidrs")]
    pub exclude_cidrs: Vec<String>,
    #[serde(default = "default_true")]
    pub use_system_hosts: bool,
    #[serde(default = "default_true")]
    pub tailscale_coexistence: bool,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            internal_domains: vec![],
            dns_mode: default_dns_mode(),
            internal_dns: vec![],
            dhcp_interface: default_dhcp_iface(),
            exclude_cidrs: default_private_cidrs(),
            use_system_hosts: true,
            tailscale_coexistence: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubSshStatus {
    pub ssh_config_path: String,
    pub configured_443: bool,
    pub has_existing_github_host: bool,
    pub has_managed_block: bool,
    pub managed_snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubSshApplyResult {
    pub success: bool,
    pub ssh_config_path: String,
    pub backup_path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubSshTestResult {
    pub port22_ok: bool,
    pub port22_latency_ms: Option<u64>,
    pub port443_ok: bool,
    pub port443_latency_ms: Option<u64>,
    pub ssh_auth_ok: bool,
    pub authenticated_user: Option<String>,
    pub summary: String,
    pub raw_output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSnapshot {
    pub timestamp: String,
    pub clash: ClashVergeStatus,
    pub network: NetworkOverview,
    pub tailscale: TailscaleStatus,
    pub hosts: Vec<HostEntry>,
    pub github_ssh: GitHubSshStatus,
    pub health_checks: Vec<HealthCheckItem>,
    pub suggested_config: BridgeConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigPreview {
    pub concord_yaml_snippet: String,
    pub no_proxy_export: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub success: bool,
    pub reloaded: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReloadResult {
    pub success: bool,
    pub transport: String, // "concord-http" | "unix-socket" | "http" | "none"
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticFinding {
    pub level: String, // "pass" | "warn" | "fail"
    pub stage: String,
    pub message: String,
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticFixOption {
    pub action: String,
    pub label: String,
    pub payload: Option<String>,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticResult {
    pub target: String,
    pub host: String,
    pub port: u16,
    pub scheme: String,
    pub is_ip_literal: bool,
    pub overall_status: String, // "pass" | "warn" | "fail"
    pub matched_policy: String,
    pub hosts_matched_ip: Option<String>,
    pub system_resolved_ips: Vec<String>,
    pub is_fake_ip: bool,
    pub internal_dns_queried: Option<String>,
    pub internal_dns_ips: Vec<String>,
    pub route_target_ip: Option<String>,
    pub route_interface: Option<String>,
    pub route_gateway: Option<String>,
    pub route_via_tun: bool,
    pub tcp_reachable: bool,
    pub tcp_latency_ms: Option<u64>,
    pub http_status: Option<u16>,
    pub http_error: Option<String>,
    pub findings: Vec<DiagnosticFinding>,
    #[serde(default)]
    pub fixes: Vec<DiagnosticFixOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartFixRequest {
    pub action: String,
    #[serde(default)]
    pub payload: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartFixResult {
    pub success: bool,
    pub action: String,
    pub reloaded: bool,
    pub steps: Vec<String>,
    pub message: String,
}
