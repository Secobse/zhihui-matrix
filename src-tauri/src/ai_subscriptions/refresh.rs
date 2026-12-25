use super::db::{ensure_tables, list_stored_accounts, switch_active_account_in_db};
use super::db_agy::get_sync_settings_in_db;
use super::telemetry::{aggregate_google_telemetry_by_account, mask_email_hint};
use super::types::{
    GoogleAiAccountView, GoogleAiAgyBucketItem, GoogleAiAgyCliStatus, GoogleAiOverviewResponse,
    GoogleAiQuotaBucketView, StoredGoogleAiAccount, MAX_GOOGLE_AI_ACCOUNTS,
};
use super::validation::advance_date_by_cycle;
use chrono::{DateTime, Duration, Local, Months, NaiveDate, TimeZone};
use rusqlite::{params, Connection};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoAgySkipReason {
    NotBound,
    CliMissing,
    CoolingUntilReset,
    MinCooldown,
    ActiveNoNewLocalUsage,
    StandbyFresh,
}

#[derive(Debug, Clone, Default)]
pub struct OverviewMetaContext {
    pub detected_local_email: Option<String>,
    pub last_manual_refresh_at: Option<String>,
    pub refresh_summary: Option<String>,
    pub agy_cli: Option<GoogleAiAgyCliStatus>,
    pub last_sync_mode: Option<String>,
    pub last_synced_count: usize,
    pub last_skipped_count: usize,
}

pub(super) fn parse_rfc3339_epoch(raw: Option<&str>) -> Option<i64> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp())
}

/// Evaluates whether an account can skip spawning an `agy` subprocess ("非必要可以不用更新").
pub fn should_skip_auto_agy_sync(
    acc: &StoredGoogleAiAccount,
    mode: &str,
    cli_installed: bool,
    interval_minutes: u32,
    latest_local_usage_epoch: Option<i64>,
    now_epoch_secs: i64,
) -> Option<AutoAgySkipReason> {
    if !cli_installed {
        return Some(AutoAgySkipReason::CliMissing);
    }
    if !acc.agy_profile_enabled || acc.agy_auth_status != "authorized" {
        return Some(AutoAgySkipReason::NotBound);
    }
    if mode == "manual" {
        return None;
    }

    let p_reset = parse_rfc3339_epoch(acc.primary_resets_at.as_deref());
    let s_reset = parse_rfc3339_epoch(acc.secondary_resets_at.as_deref());
    let p_passed = p_reset.map(|ts| ts <= now_epoch_secs).unwrap_or(false);
    let s_passed = s_reset.map(|ts| ts <= now_epoch_secs).unwrap_or(false);
    let p_cooling = acc.primary_remaining_pct.map(|p| p <= 0.5).unwrap_or(false)
        && p_reset.map(|ts| ts > now_epoch_secs).unwrap_or(false);
    let s_cooling = acc.secondary_remaining_pct.map(|p| p <= 0.5).unwrap_or(false)
        && s_reset.map(|ts| ts > now_epoch_secs).unwrap_or(false);

    if (p_cooling || s_cooling) && !p_passed && !s_passed {
        return Some(AutoAgySkipReason::CoolingUntilReset);
    }

    if let Some(last_sync) = parse_rfc3339_epoch(acc.last_agy_synced_at.as_deref()) {
        let mut reset_crossed = [p_reset, s_reset]
            .into_iter()
            .flatten()
            .any(|rt| last_sync < rt && rt <= now_epoch_secs);
        if !reset_crossed {
            if let Some(buckets) = acc
                .agy_buckets_json
                .as_deref()
                .and_then(|j| serde_json::from_str::<Vec<GoogleAiAgyBucketItem>>(j).ok())
            {
                reset_crossed = buckets
                    .iter()
                    .filter_map(|b| parse_rfc3339_epoch(b.resets_at.as_deref()))
                    .any(|rt| last_sync < rt && rt <= now_epoch_secs);
            }
        }
        if reset_crossed {
            return None;
        }

        let elapsed = now_epoch_secs - last_sync;
        if elapsed < 180 {
            return Some(AutoAgySkipReason::MinCooldown);
        }

        let clamped_interval_secs = (interval_minutes.clamp(15, 120) as i64) * 60;
        if acc.is_active_local {
            let freshness_window = clamped_interval_secs.min(900);
            let has_new_usage = latest_local_usage_epoch.map(|ts| ts > last_sync).unwrap_or(false);
            if !has_new_usage && elapsed < 1800 {
                return Some(AutoAgySkipReason::ActiveNoNewLocalUsage);
            }
            if has_new_usage && elapsed < freshness_window && mode == "scheduled" {
                return Some(AutoAgySkipReason::MinCooldown);
            }
        } else if acc.primary_remaining_pct.is_some() && elapsed < clamped_interval_secs.max(1800) {
            return Some(AutoAgySkipReason::StandbyFresh);
        }
    }

    None
}

pub fn compute_billing_cycle_window(
    subscribed_at: &str,
    renews_at: &str,
    billing_cycle: &str,
    today: NaiveDate,
) -> (String, String, i64, bool, bool) {
    let sub_date = NaiveDate::parse_from_str(subscribed_at.trim(), "%Y-%m-%d").unwrap_or(today);
    let renew_date = NaiveDate::parse_from_str(renews_at.trim(), "%Y-%m-%d")
        .unwrap_or_else(|_| advance_date_by_cycle(sub_date, billing_cycle));
    let cycle_start = match billing_cycle {
        "yearly" => renew_date
            .checked_sub_months(Months::new(12))
            .unwrap_or_else(|| renew_date - Duration::days(365)),
        "trial" | "custom" => sub_date,
        _ => renew_date
            .checked_sub_months(Months::new(1))
            .unwrap_or_else(|| renew_date - Duration::days(30)),
    }
    .max(sub_date);

    let days_until = (renew_date - today).num_days();
    (
        cycle_start.format("%Y-%m-%d").to_string(),
        renew_date.format("%Y-%m-%d").to_string(),
        days_until,
        (0..=3).contains(&days_until),
        days_until < 0,
    )
}

pub fn evaluate_quota_bucket(
    label: &str,
    window_hours: u32,
    recorded_pct: Option<f64>,
    resets_at: Option<&str>,
    now_epoch_secs: i64,
) -> GoogleAiQuotaBucketView {
    let parsed_reset_epoch = parse_rfc3339_epoch(resets_at);
    let reset_passed = parsed_reset_epoch.map(|ts| ts <= now_epoch_secs).unwrap_or(false);
    let seconds_until_reset = parsed_reset_epoch.filter(|ts| *ts > now_epoch_secs).map(|ts| ts - now_epoch_secs);
    let effective_remaining_pct = match (recorded_pct, reset_passed) {
        (Some(_), true) | (None, true) => Some(100.0),
        (Some(p), false) => Some(p.clamp(0.0, 100.0)),
        (None, false) => None,
    };
    let status = match (effective_remaining_pct, reset_passed) {
        (_, true) => "reset_ready",
        (None, false) => "uncalibrated",
        (Some(p), false) if p <= 0.5 => "exhausted",
        (Some(p), false) if p < 20.0 => "low",
        (Some(p), false) if p < 50.0 => "moderate",
        (Some(_), false) => "ready",
    }
    .to_string();

    GoogleAiQuotaBucketView {
        label: label.to_string(),
        window_hours,
        recorded_remaining_pct: recorded_pct,
        effective_remaining_pct,
        resets_at: resets_at.map(|s| s.to_string()),
        reset_passed,
        seconds_until_reset,
        status,
    }
}

/// Rolls over expired quota reset windows (`-> 100%`) and past auto-renew billing dates in SQLite.
/// Returns `(rolled_quota_windows, rolled_renewals, auto_switched_alias)`.
pub fn rollover_expired_state_in_db(
    conn: &Connection,
    target_account_id: Option<&str>,
    detected_active_email: Option<&str>,
    today: NaiveDate,
    now_rfc3339: &str,
    now_epoch_secs: i64,
) -> Result<(usize, usize, Option<String>), String> {
    let accounts = list_stored_accounts(conn)?;
    let mut rolled_windows = 0usize;
    let mut rolled_renewals = 0usize;
    let mut auto_switched_alias = None;

    if target_account_id.is_none() {
        if let Some(email) = detected_active_email {
            if let Some(matched) = accounts.iter().find(|a| {
                !a.email_hint.trim().is_empty() && a.email_hint.trim().eq_ignore_ascii_case(email)
            }) {
                if !matched.is_active_local {
                    let _ = switch_active_account_in_db(conn, &matched.id, now_epoch_secs);
                    auto_switched_alias = Some(matched.alias.clone());
                }
            }
        }
    }

    for acc in &accounts {
        if target_account_id.map(|tid| acc.id != tid).unwrap_or(false) {
            continue;
        }
        let p_passed = parse_rfc3339_epoch(acc.primary_resets_at.as_deref())
            .map(|ts| ts <= now_epoch_secs)
            .unwrap_or(false);
        let s_passed = parse_rfc3339_epoch(acc.secondary_resets_at.as_deref())
            .map(|ts| ts <= now_epoch_secs)
            .unwrap_or(false);

        let mut next_renew_str = acc.renews_at.clone();
        if acc.auto_renew {
            if let Ok(mut rdate) = NaiveDate::parse_from_str(acc.renews_at.trim(), "%Y-%m-%d") {
                if rdate < today {
                    let mut guard = 0;
                    while rdate < today && guard < 240 {
                        rdate = advance_date_by_cycle(rdate, &acc.billing_cycle);
                        guard += 1;
                    }
                    next_renew_str = rdate.format("%Y-%m-%d").to_string();
                    rolled_renewals += 1;
                }
            }
        }

        let (next_p_pct, next_p_reset) = if p_passed {
            rolled_windows += 1;
            (Some(100.0), None)
        } else {
            (acc.primary_remaining_pct, acc.primary_resets_at.clone())
        };
        let (next_s_pct, next_s_reset) = if s_passed {
            rolled_windows += 1;
            (Some(100.0), None)
        } else {
            (acc.secondary_remaining_pct, acc.secondary_resets_at.clone())
        };
        let next_buckets_json = acc.agy_buckets_json.as_deref().map(|raw| {
            let Ok(mut items) = serde_json::from_str::<Vec<GoogleAiAgyBucketItem>>(raw) else {
                return raw.to_string();
            };
            for item in &mut items {
                if parse_rfc3339_epoch(item.resets_at.as_deref())
                    .map(|ts| ts <= now_epoch_secs)
                    .unwrap_or(false)
                {
                    item.remaining_pct = 100.0;
                    item.resets_at = None;
                }
            }
            serde_json::to_string(&items).unwrap_or_else(|_| raw.to_string())
        });
        let next_credits = if next_renew_str != acc.renews_at {
            acc.credits_total.or(acc.credits_remaining)
        } else {
            acc.credits_remaining
        };

        conn.execute(
            "UPDATE google_ai_subscriptions SET
                renews_at = ?2, primary_remaining_pct = ?3, primary_resets_at = ?4,
                secondary_remaining_pct = ?5, secondary_resets_at = ?6,
                credits_remaining = ?7, last_refreshed_at = ?8, agy_buckets_json = ?9
             WHERE id = ?1",
            params![
                acc.id, next_renew_str, next_p_pct, next_p_reset,
                next_s_pct, next_s_reset, next_credits, now_rfc3339, next_buckets_json,
            ],
        )
        .map_err(|e| format!("刷新 Google AI 账号状态失败: {}", e))?;
    }

    Ok((rolled_windows, rolled_renewals, auto_switched_alias))
}

pub fn build_overview_from_conn(
    conn: &Connection,
    meta: OverviewMetaContext,
    today: NaiveDate,
    now_epoch_secs: i64,
) -> Result<GoogleAiOverviewResponse, String> {
    ensure_tables(conn)?;
    let stored = list_stored_accounts(conn)?;
    let sync_settings = get_sync_settings_in_db(conn);

    let mut cycle_starts_epoch: HashMap<String, i64> = HashMap::new();
    for acc in &stored {
        let (cs, _, _, _, _) =
            compute_billing_cycle_window(&acc.subscribed_at, &acc.renews_at, &acc.billing_cycle, today);
        if let Some(ndt) = NaiveDate::parse_from_str(&cs, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)) {
            let ts = Local
                .from_local_datetime(&ndt)
                .earliest()
                .map(|d| d.timestamp())
                .unwrap_or_else(|| ndt.and_utc().timestamp());
            cycle_starts_epoch.insert(acc.id.clone(), ts);
        }
    }

    let telemetry_map =
        aggregate_google_telemetry_by_account(conn, &stored, &cycle_starts_epoch, now_epoch_secs);

    let mut views = Vec::with_capacity(stored.len());
    let mut ready_accounts = 0usize;
    let mut cooling_accounts = 0usize;
    let mut monthly_total_cost_usd = 0.0;
    let mut total_cycle_equivalent_usd = 0.0;
    let mut nearest_reset: Option<(i64, String, String)> = None;
    let mut nearest_renewal: Option<(i64, String, String)> = None;

    for acc in stored {
        let (cycle_start_date, renews_at_norm, days_until_renewal, renewal_urgent, renewal_expired) =
            compute_billing_cycle_window(&acc.subscribed_at, &acc.renews_at, &acc.billing_cycle, today);
        let primary_quota = evaluate_quota_bucket(
            &acc.primary_label,
            acc.primary_window_hours,
            acc.primary_remaining_pct,
            acc.primary_resets_at.as_deref(),
            now_epoch_secs,
        );
        let secondary_quota = evaluate_quota_bucket(
            &acc.secondary_label,
            acc.secondary_window_hours,
            acc.secondary_remaining_pct,
            acc.secondary_resets_at.as_deref(),
            now_epoch_secs,
        );

        let is_exhausted = primary_quota.status == "exhausted" || secondary_quota.status == "exhausted";
        let is_low = primary_quota.status == "low" || secondary_quota.status == "low";
        let is_uncal = primary_quota.status == "uncalibrated" && secondary_quota.status == "uncalibrated";

        let overall_status = if renewal_expired && !acc.auto_renew {
            "expired"
        } else if is_exhausted {
            cooling_accounts += 1;
            "cooling"
        } else {
            ready_accounts += 1;
            if is_low { "low" } else if is_uncal { "uncalibrated" } else { "ready" }
        }
        .to_string();

        for q in [&primary_quota, &secondary_quota] {
            if let (Some(secs), Some(reset_iso)) = (q.seconds_until_reset, q.resets_at.as_ref()) {
                if nearest_reset.as_ref().map(|(best, _, _)| secs < *best).unwrap_or(true) {
                    nearest_reset = Some((secs, reset_iso.clone(), acc.alias.clone()));
                }
            }
        }
        if days_until_renewal >= 0
            && nearest_renewal.as_ref().map(|(best, _, _)| days_until_renewal < *best).unwrap_or(true)
        {
            nearest_renewal = Some((days_until_renewal, renews_at_norm.clone(), acc.alias.clone()));
        }

        let monthly_eq = match acc.billing_cycle.as_str() {
            "yearly" => acc.cycle_price_usd / 12.0,
            "trial" => 0.0,
            _ => acc.cycle_price_usd,
        };
        monthly_total_cost_usd += monthly_eq;
        let tel = telemetry_map.get(&acc.id).cloned().unwrap_or_default();
        total_cycle_equivalent_usd += tel.billing_cycle_equivalent_usd;
        let agy_buckets: Vec<GoogleAiAgyBucketItem> = acc
            .agy_buckets_json
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();

        views.push(GoogleAiAccountView {
            id: acc.id,
            alias: acc.alias,
            email_hint: acc.email_hint,
            plan_tier: acc.plan_tier,
            billing_cycle: acc.billing_cycle,
            cycle_price_usd: acc.cycle_price_usd,
            monthly_equivalent_usd: (monthly_eq * 100.0).round() / 100.0,
            subscribed_at: acc.subscribed_at,
            cycle_start_date,
            renews_at: renews_at_norm,
            auto_renew: acc.auto_renew,
            days_until_renewal,
            renewal_urgent,
            renewal_expired,
            is_active_local: acc.is_active_local,
            primary_quota,
            secondary_quota,
            credits_remaining: acc.credits_remaining,
            credits_total: acc.credits_total,
            chrome_profile_dir: acc.chrome_profile_dir,
            notes: acc.notes,
            telemetry: tel,
            last_calibrated_at: acc.last_calibrated_at,
            last_refreshed_at: acc.last_refreshed_at,
            overall_status,
            sort_order: acc.sort_order,
            agy_profile_enabled: acc.agy_profile_enabled,
            agy_profile_mode: acc.agy_profile_mode,
            agy_auth_status: acc.agy_auth_status,
            agy_detected_plan: acc.agy_detected_plan,
            last_agy_synced_at: acc.last_agy_synced_at,
            last_agy_error: acc.last_agy_error,
            agy_buckets,
        });
    }

    let active_account_id = views.iter().find(|v| v.is_active_local).map(|v| v.id.clone());
    let (recommended_account_id, recommendation_reason) = pick_recommended_account(&views);

    Ok(GoogleAiOverviewResponse {
        total_accounts: views.len(),
        max_accounts: MAX_GOOGLE_AI_ACCOUNTS,
        accounts: views,
        ready_accounts,
        cooling_accounts,
        active_account_id,
        recommended_account_id,
        recommendation_reason,
        nearest_reset_at: nearest_reset.as_ref().map(|(_, iso, _)| iso.clone()),
        nearest_reset_account_alias: nearest_reset.map(|(_, _, a)| a),
        nearest_renewal_date: nearest_renewal.as_ref().map(|(_, d, _)| d.clone()),
        nearest_renewal_days: nearest_renewal.as_ref().map(|(days, _, _)| *days),
        nearest_renewal_account_alias: nearest_renewal.map(|(_, _, a)| a),
        monthly_total_cost_usd: (monthly_total_cost_usd * 100.0).round() / 100.0,
        total_cycle_equivalent_usd: (total_cycle_equivalent_usd * 100.0).round() / 100.0,
        detected_local_email_hint: meta.detected_local_email.map(|e| mask_email_hint(&e)),
        last_manual_refresh_at: meta.last_manual_refresh_at,
        refresh_summary: meta.refresh_summary,
        agy_cli: meta.agy_cli.unwrap_or_default(),
        sync_settings,
        last_sync_mode: meta.last_sync_mode,
        last_synced_count: meta.last_synced_count,
        last_skipped_count: meta.last_skipped_count,
    })
}

fn pick_recommended_account(views: &[GoogleAiAccountView]) -> (Option<String>, Option<String>) {
    let mut candidates: Vec<&GoogleAiAccountView> = views
        .iter()
        .filter(|v| v.overall_status != "cooling" && v.overall_status != "expired")
        .collect();
    if candidates.is_empty() {
        return (None, None);
    }
    candidates.sort_by(|a, b| {
        let eff = |v: &GoogleAiAccountView| {
            v.primary_quota
                .effective_remaining_pct
                .unwrap_or(100.0)
                .min(v.secondary_quota.effective_remaining_pct.unwrap_or(100.0))
        };
        eff(b)
            .partial_cmp(&eff(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.days_until_renewal.cmp(&b.days_until_renewal))
            .then_with(|| b.is_active_local.cmp(&a.is_active_local))
    });
    let best = candidates[0];
    let reason = match best.primary_quota.effective_remaining_pct {
        Some(pct) => format!(
            "当前有效余量 {:.0}% · 距续费 {} 天{}",
            pct,
            best.days_until_renewal.max(0),
            if best.is_active_local { "（本机活跃）" } else { "" }
        ),
        None => format!(
            "订阅有效期内（距续费 {} 天），建议校准初始额度",
            best.days_until_renewal.max(0)
        ),
    };
    (Some(best.id.clone()), Some(reason))
}
