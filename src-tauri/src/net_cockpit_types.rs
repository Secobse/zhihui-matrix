use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EgressEndpointInfo {
    pub ip: Option<String>,
    pub location: Option<String>,
    pub latency_ms: Option<u64>,
    pub reachable: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectivityProbeItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub url: String,
    pub status: String, // "ok" | "slow" | "warn" | "blocked"
    pub http_code: Option<u16>,
    pub tcp_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub total_ms: Option<u64>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectivityMatrixReport {
    pub checked_at: String,
    pub direct_egress: EgressEndpointInfo,
    pub proxy_egress: EgressEndpointInfo,
    pub probes: Vec<ConnectivityProbeItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirstAidActionResult {
    pub success: bool,
    pub action: String,
    pub steps: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemProxySnapshot {
    pub http_enabled: bool,
    pub http_server: Option<String>,
    pub https_enabled: bool,
    pub https_server: Option<String>,
    pub socks_enabled: bool,
    pub socks_server: Option<String>,
}
