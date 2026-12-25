use serde::{Deserialize, Serialize};

pub const MAX_GOOGLE_AI_ACCOUNTS: usize = 10;
pub const VALID_PLAN_TIERS: [&str; 4] = ["pro", "ultra", "plus", "custom"];
pub const VALID_BILLING_CYCLES: [&str; 4] = ["monthly", "yearly", "trial", "custom"];
pub const VALID_SYNC_MODES: [&str; 3] = ["manual", "page_open", "scheduled"];
pub const VALID_SYNC_INTERVAL_MINUTES: [u32; 4] = [15, 30, 60, 120];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiAgyCliStatus {
    pub installed: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub supports_isolated_profile: bool,
    #[serde(default)]
    pub default_logged_in: bool,
    #[serde(default)]
    pub default_email_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiAgyBucketItem {
    pub id: String,
    pub group_name: String,
    pub label: String,
    pub window: String,
    pub remaining_pct: f64,
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiSyncSettings {
    #[serde(default = "default_true")]
    pub auto_sync_enabled: bool,
    #[serde(default = "default_sync_interval_minutes")]
    pub interval_minutes: u32,
    #[serde(default = "default_true")]
    pub sync_on_page_open: bool,
    #[serde(default)]
    pub last_auto_sync_at: Option<String>,
}

impl Default for GoogleAiSyncSettings {
    fn default() -> Self {
        Self {
            auto_sync_enabled: true,
            interval_minutes: default_sync_interval_minutes(),
            sync_on_page_open: true,
            last_auto_sync_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiAgyLoginStartResult {
    pub session_id: Option<String>,
    pub mode: String,
    pub auth_url: Option<String>,
    pub opened_chrome_profile: Option<String>,
    pub completed: bool,
    pub message: String,
    pub overview: Option<GoogleAiOverviewResponse>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedAgyUsageSnapshot {
    pub detected_plan_label: Option<String>,
    pub normalized_plan_tier: Option<String>,
    pub credits_remaining: Option<i64>,
    pub credits_total: Option<i64>,
    pub primary_remaining_pct: Option<f64>,
    pub primary_resets_at: Option<String>,
    pub secondary_remaining_pct: Option<f64>,
    pub secondary_resets_at: Option<String>,
    pub buckets: Vec<GoogleAiAgyBucketItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiAccountInput {
    pub id: Option<String>,
    pub alias: String,
    #[serde(default)]
    pub email_hint: String,
    pub plan_tier: String,
    pub billing_cycle: String,
    #[serde(default)]
    pub cycle_price_usd: f64,
    pub subscribed_at: String,
    #[serde(default)]
    pub renews_at: String,
    #[serde(default = "default_true")]
    pub auto_renew: bool,
    #[serde(default = "default_primary_label")]
    pub primary_label: String,
    #[serde(default = "default_primary_window_hours")]
    pub primary_window_hours: u32,
    #[serde(default = "default_secondary_label")]
    pub secondary_label: String,
    #[serde(default = "default_secondary_window_hours")]
    pub secondary_window_hours: u32,
    #[serde(default)]
    pub credits_total: Option<i64>,
    #[serde(default)]
    pub chrome_profile_dir: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub is_active_local: Option<bool>,
}

fn default_true() -> bool {
    true
}

pub fn default_sync_interval_minutes() -> u32 {
    30
}

pub fn default_primary_label() -> String {
    "Gemini 主池 (5h 窗口)".to_string()
}

pub fn default_primary_window_hours() -> u32 {
    5
}

pub fn default_secondary_label() -> String {
    "周度 / 3P 模型池 (7d 窗口)".to_string()
}

pub fn default_secondary_window_hours() -> u32 {
    168
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiQuotaCalibrateInput {
    pub account_id: String,
    pub primary_remaining_pct: Option<f64>,
    pub primary_resets_at: Option<String>,
    pub secondary_remaining_pct: Option<f64>,
    pub secondary_resets_at: Option<String>,
    pub credits_remaining: Option<i64>,
    #[serde(default)]
    pub mark_active_local: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct StoredGoogleAiAccount {
    pub id: String,
    pub alias: String,
    pub email_hint: String,
    pub plan_tier: String,
    pub billing_cycle: String,
    pub cycle_price_usd: f64,
    pub subscribed_at: String,
    pub renews_at: String,
    pub auto_renew: bool,
    pub is_active_local: bool,
    pub primary_label: String,
    pub primary_remaining_pct: Option<f64>,
    pub primary_window_hours: u32,
    pub primary_resets_at: Option<String>,
    pub secondary_label: String,
    pub secondary_remaining_pct: Option<f64>,
    pub secondary_window_hours: u32,
    pub secondary_resets_at: Option<String>,
    pub credits_remaining: Option<i64>,
    pub credits_total: Option<i64>,
    pub chrome_profile_dir: String,
    pub notes: String,
    pub last_calibrated_at: Option<String>,
    pub last_refreshed_at: Option<String>,
    pub sort_order: i64,
    pub agy_profile_enabled: bool,
    pub agy_profile_mode: String,
    pub agy_auth_status: String,
    pub agy_detected_plan: Option<String>,
    pub last_agy_synced_at: Option<String>,
    pub last_agy_error: Option<String>,
    pub agy_buckets_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiQuotaBucketView {
    pub label: String,
    pub window_hours: u32,
    pub recorded_remaining_pct: Option<f64>,
    pub effective_remaining_pct: Option<f64>,
    pub resets_at: Option<String>,
    pub reset_passed: bool,
    pub seconds_until_reset: Option<i64>,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiAccountTelemetry {
    pub window_5h_tokens: u64,
    pub window_5h_requests: u64,
    pub window_7d_tokens: u64,
    pub window_7d_requests: u64,
    pub billing_cycle_tokens: u64,
    pub billing_cycle_requests: u64,
    pub billing_cycle_equivalent_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiAccountView {
    pub id: String,
    pub alias: String,
    pub email_hint: String,
    pub plan_tier: String,
    pub billing_cycle: String,
    pub cycle_price_usd: f64,
    pub monthly_equivalent_usd: f64,
    pub subscribed_at: String,
    pub cycle_start_date: String,
    pub renews_at: String,
    pub auto_renew: bool,
    pub days_until_renewal: i64,
    pub renewal_urgent: bool,
    pub renewal_expired: bool,
    pub is_active_local: bool,
    pub primary_quota: GoogleAiQuotaBucketView,
    pub secondary_quota: GoogleAiQuotaBucketView,
    pub credits_remaining: Option<i64>,
    pub credits_total: Option<i64>,
    pub chrome_profile_dir: String,
    pub notes: String,
    pub telemetry: GoogleAiAccountTelemetry,
    pub last_calibrated_at: Option<String>,
    pub last_refreshed_at: Option<String>,
    pub overall_status: String,
    pub sort_order: i64,
    pub agy_profile_enabled: bool,
    pub agy_profile_mode: String,
    pub agy_auth_status: String,
    pub agy_detected_plan: Option<String>,
    pub last_agy_synced_at: Option<String>,
    pub last_agy_error: Option<String>,
    pub agy_buckets: Vec<GoogleAiAgyBucketItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAiOverviewResponse {
    pub accounts: Vec<GoogleAiAccountView>,
    pub total_accounts: usize,
    pub max_accounts: usize,
    pub ready_accounts: usize,
    pub cooling_accounts: usize,
    pub active_account_id: Option<String>,
    pub recommended_account_id: Option<String>,
    pub recommendation_reason: Option<String>,
    pub nearest_reset_at: Option<String>,
    pub nearest_reset_account_alias: Option<String>,
    pub nearest_renewal_date: Option<String>,
    pub nearest_renewal_days: Option<i64>,
    pub nearest_renewal_account_alias: Option<String>,
    pub monthly_total_cost_usd: f64,
    pub total_cycle_equivalent_usd: f64,
    pub detected_local_email_hint: Option<String>,
    pub last_manual_refresh_at: Option<String>,
    pub refresh_summary: Option<String>,
    pub agy_cli: GoogleAiAgyCliStatus,
    pub sync_settings: GoogleAiSyncSettings,
    pub last_sync_mode: Option<String>,
    pub last_synced_count: usize,
    pub last_skipped_count: usize,
}
