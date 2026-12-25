use super::{
    agy_cli::*, agy_default::*, agy_isolated_scan::*, db::*, db_agy::*, refresh::*, telemetry::*,
    types::*,
};
use crate::google_usage_probe as usage_tracker;
use chrono::{Local, Utc};
use rusqlite::params;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

static AGY_SYNC_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(super) fn agy_sync_mutex() -> &'static Mutex<()> {
    AGY_SYNC_LOCK.get_or_init(|| Mutex::new(()))
}

pub(super) fn mode_meta(mode: Option<&str>, summary: Option<String>) -> OverviewMetaContext {
    OverviewMetaContext {
        last_sync_mode: mode.map(str::to_string),
        refresh_summary: summary,
        ..Default::default()
    }
}

pub(super) fn detect_preferred_local_email() -> Option<String> {
    probe_default_agy_login()
        .and_then(|p| p.email)
        .or_else(|| dirs::home_dir().and_then(|h| detect_readonly_gemini_cli_active_email(&h)))
}

pub(super) fn read_current_overview(
    meta: OverviewMetaContext,
) -> Result<GoogleAiOverviewResponse, String> {
    let conn = usage_tracker::open_db_at(&usage_tracker::usage_db_path())?;
    ensure_tables(&conn)?;
    let today = Local::now().date_naive();
    let now_utc = Utc::now();
    let enroll = auto_enroll_or_sync_default_agy_in_db(
        &conn,
        None,
        false,
        today,
        &now_utc.to_rfc3339(),
        now_utc.timestamp(),
    )
    .unwrap_or_default();
    let iso_enrolled = auto_discover_isolated_agy_profiles_in_db(
        &conn,
        None,
        None,
        today,
        &now_utc.to_rfc3339(),
        now_utc.timestamp(),
    )
    .unwrap_or(0);
    let detected_email = enroll
        .detected_email
        .or_else(detect_preferred_local_email);
    let cli_status = meta.agy_cli.unwrap_or_else(detect_agy_cli_status);
    let summary = meta.refresh_summary.or_else(|| {
        match (enroll.enrolled_account_id.is_some(), iso_enrolled > 0) {
            (true, true) => Some(format!(
                "已自动发现并录入本机默认 agy 与 {} 个隔离账号",
                iso_enrolled
            )),
            (true, false) => Some("已自动发现并录入本机默认 agy 订阅账号".to_string()),
            (false, true) => Some(format!("已自动发现并录入 {} 个本地隔离 agy 账号", iso_enrolled)),
            (false, false) => None,
        }
    });
    build_overview_from_conn(
        &conn,
        OverviewMetaContext {
            detected_local_email: detected_email,
            agy_cli: Some(cli_status),
            refresh_summary: summary,
            ..meta
        },
        today,
        now_utc.timestamp(),
    )
}

#[allow(clippy::too_many_arguments)]
fn format_sync_summary(
    mode: &str,
    cli_installed: bool,
    synced: usize,
    skipped: usize,
    errors: usize,
    scanned: usize,
    rolled_w: usize,
    rolled_r: usize,
    switched: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    if synced > 0 {
        parts.push(format!("已通过 agy 实时同步 {} 个账号", synced));
        if skipped > 0 && mode != "manual" {
            parts.push(format!("跳过 {} 个无需更新", skipped));
        }
    }
    if errors > 0 {
        parts.push(format!("{} 个账号 agy 同步异常", errors));
    }
    if scanned > 0 {
        parts.push(format!("新增 {} 条本机算力记录", scanned));
    }
    if rolled_w > 0 {
        parts.push(format!("{} 个到期配额窗口已恢复至 100%", rolled_w));
    }
    if rolled_r > 0 {
        parts.push(format!("{} 个自动续费周期已顺延", rolled_r));
    }
    if let Some(alias) = switched {
        parts.push(format!("已匹配本机活跃账号「{}」", alias));
    }
    if !parts.is_empty() {
        return parts.join(" · ");
    }
    match (mode == "manual", cli_installed) {
        (true, _) => "已完成本机只读算力扫描与重置窗口核对".into(),
        (false, false) => "未检测到本地 agy CLI · 已完成重置窗口核对".into(),
        (false, true) => "智能核对：当前额度无需更新".into(),
    }
}

pub(super) fn execute_google_ai_sync_unlocked(
    app: &AppHandle,
    norm_mode: &str,
    target_account_id: Option<&str>,
) -> Result<(GoogleAiOverviewResponse, bool), String> {
    if norm_mode == "scheduled" && target_account_id.is_none() {
        let conn_pre = usage_tracker::open_db_at(&usage_tracker::usage_db_path())?;
        ensure_tables(&conn_pre)?;
        let pre = get_sync_settings_in_db(&conn_pre);
        if !pre.auto_sync_enabled {
            let ov = read_current_overview(mode_meta(
                Some("scheduled"),
                Some("定时同步已关闭".into()),
            ))?;
            return Ok((ov, false));
        }
        let interval_secs = (pre.interval_minutes.clamp(15, 120) as i64) * 60;
        let fresh_auto = parse_rfc3339_epoch(pre.last_auto_sync_at.as_deref())
            .map(|ts| Utc::now().timestamp() - ts < interval_secs.saturating_sub(10))
            .unwrap_or(false);
        if fresh_auto {
            let ov = read_current_overview(mode_meta(
                Some("scheduled"),
                Some("智能核对：当前额度无需更新".into()),
            ))?;
            return Ok((ov, false));
        }
    }

    if norm_mode == "manual" {
        let _ = app.emit("usage-scan-state", true);
    }
    let scan_res = usage_tracker::scan_and_persist_usage();
    if norm_mode == "manual" {
        let _ = app.emit("usage-scan-state", false);
    }
    let scanned_changed = scan_res.ok().map(|(_, _, c)| c).unwrap_or(0);
    if scanned_changed > 0 {
        let _ = app.emit("usage-updated", true);
    }

    let conn = usage_tracker::open_db_at(&usage_tracker::usage_db_path())?;
    ensure_tables(&conn)?;
    let today = Local::now().date_naive();
    let pre_utc = Utc::now();
    let (enroll, iso_enrolled) = if target_account_id.is_none() {
        let def_out = auto_enroll_or_sync_default_agy_in_db(
            &conn,
            None,
            false,
            today,
            &pre_utc.to_rfc3339(),
            pre_utc.timestamp(),
        )
        .unwrap_or_default();
        let iso_cnt = auto_discover_isolated_agy_profiles_in_db(
            &conn,
            None,
            None,
            today,
            &pre_utc.to_rfc3339(),
            pre_utc.timestamp(),
        )
        .unwrap_or(0);
        (def_out, iso_cnt)
    } else {
        (DefaultAgyEnrollOutcome::default(), 0)
    };

    let settings = get_sync_settings_in_db(&conn);
    let cli_status = detect_agy_cli_status();
    let accounts = list_stored_accounts(&conn)?;
    if let Some(tid) = target_account_id {
        if !accounts.iter().any(|a| a.id == tid) {
            return Err("指定的 Google AI 订阅账号不存在".to_string());
        }
    }

    let latest_usage = query_latest_local_google_usage_epoch(&conn);
    let now_epoch = Utc::now().timestamp();
    let mut synced_count = usize::from(enroll.synced_snapshot) + iso_enrolled;
    let (mut skipped_count, mut error_count, mut agy_calls) = (0, 0, 0);
    let host_default_email = enroll
        .detected_email
        .clone()
        .or_else(|| probe_default_agy_login().and_then(|p| p.email));

    for acc in &accounts {
        if target_account_id.map(|tid| acc.id != tid).unwrap_or(false) {
            continue;
        }
        if enroll.enrolled_account_id.as_deref() == Some(acc.id.as_str()) && enroll.synced_snapshot
        {
            continue;
        }
        if should_skip_auto_agy_sync(
            acc,
            norm_mode,
            cli_status.installed,
            settings.interval_minutes,
            latest_usage,
            now_epoch,
        )
        .is_some()
        {
            skipped_count += 1;
            continue;
        }
        if agy_calls > 0 {
            std::thread::sleep(Duration::from_millis(1200));
        }
        agy_calls += 1;

        if acc.agy_profile_mode == "default" {
            if let Some(host_em) = host_default_email.as_deref() {
                let card_em = acc.email_hint.trim();
                if card_em.is_empty() {
                    let _ = conn.execute(
                        "UPDATE google_ai_subscriptions SET email_hint = ?2 WHERE id = ?1",
                        params![acc.id, host_em],
                    );
                } else if !card_em.eq_ignore_ascii_case(host_em) {
                    let msg = format!(
                        "本机默认 agy 当前登录为 {}，与该档案不一致；可切回原账号或改绑独立隔离授权",
                        mask_email_hint(host_em)
                    );
                    let _ = mark_agy_sync_error_in_db(&conn, &acc.id, &acc.agy_auth_status, &msg);
                    error_count += 1;
                    continue;
                }
            }
            match fetch_default_agy_usage() {
                Ok(mut snap) => {
                    enrich_default_snapshot_with_local_capacity(&conn, &mut snap, now_epoch);
                    apply_agy_usage_snapshot_with_mode_in_db(
                        &conn,
                        &acc.id,
                        &snap,
                        "default",
                        &Utc::now().to_rfc3339(),
                    )?;
                    synced_count += 1;
                }
                Err(err) => {
                    let _ = mark_agy_sync_error_in_db(&conn, &acc.id, &acc.agy_auth_status, &err);
                    error_count += 1;
                }
            }
        } else {
            match fetch_agy_account_usage(&acc.id) {
                Ok(snap) => {
                    apply_agy_usage_snapshot_in_db(
                        &conn,
                        &acc.id,
                        &snap,
                        &Utc::now().to_rfc3339(),
                    )?;
                    synced_count += 1;
                }
                Err(err) => {
                    let _ = mark_agy_sync_error_in_db(&conn, &acc.id, &acc.agy_auth_status, &err);
                    error_count += 1;
                }
            }
        }
    }

    let detected_email = host_default_email.or_else(detect_preferred_local_email);
    let post_utc = Utc::now();
    let post_iso = post_utc.to_rfc3339();
    let (rolled_w, rolled_r, switched) = rollover_expired_state_in_db(
        &conn,
        target_account_id,
        detected_email.as_deref(),
        today,
        &post_iso,
        post_utc.timestamp(),
    )?;

    if norm_mode == "scheduled" && target_account_id.is_none() {
        let _ = touch_last_auto_sync_at_in_db(&conn, &post_iso);
    }

    let summary = format_sync_summary(
        norm_mode,
        cli_status.installed,
        synced_count,
        skipped_count,
        error_count,
        scanned_changed,
        rolled_w,
        rolled_r,
        switched.as_deref(),
    );
    let overview = build_overview_from_conn(
        &conn,
        OverviewMetaContext {
            detected_local_email: detected_email,
            last_manual_refresh_at: (norm_mode == "manual").then_some(post_iso),
            refresh_summary: Some(summary),
            agy_cli: Some(cli_status),
            last_sync_mode: Some(norm_mode.to_string()),
            last_synced_count: synced_count,
            last_skipped_count: skipped_count,
        },
        today,
        post_utc.timestamp(),
    )?;
    let changed =
        synced_count > 0 || error_count > 0 || rolled_w > 0 || rolled_r > 0 || switched.is_some();
    Ok((overview, changed))
}

/// Invoked every 60s by the background scheduler thread in `lib.rs`.
pub fn tick_scheduled_google_ai_sync(app: &AppHandle) -> bool {
    static DID_BOOT_DEFAULT_PROBE: AtomicBool = AtomicBool::new(false);
    let Ok(conn) = usage_tracker::open_db_at(&usage_tracker::usage_db_path()) else {
        return false;
    };
    if ensure_tables(&conn).is_err() {
        return false;
    }
    let mut total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM google_ai_subscriptions",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if !DID_BOOT_DEFAULT_PROBE.swap(true, Ordering::Relaxed) {
        let now_utc = Utc::now();
        let today = Local::now().date_naive();
        let now_iso = now_utc.to_rfc3339();
        let mut discovered = false;
        if let Ok(out) = auto_enroll_or_sync_default_agy_in_db(
            &conn,
            None,
            false,
            today,
            &now_iso,
            now_utc.timestamp(),
        ) {
            discovered |= out.enrolled_account_id.is_some();
        }
        if let Ok(cnt) = auto_discover_isolated_agy_profiles_in_db(
            &conn,
            None,
            None,
            today,
            &now_iso,
            now_utc.timestamp(),
        ) {
            discovered |= cnt > 0;
        }
        if discovered {
            let _ = app.emit("google-ai-overview-updated", true);
            total = conn
                .query_row(
                    "SELECT COUNT(*) FROM google_ai_subscriptions",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(total);
        }
    }
    let settings = get_sync_settings_in_db(&conn);
    if total <= 0 || !settings.auto_sync_enabled {
        return false;
    }
    let interval_secs = (settings.interval_minutes.clamp(15, 120) as i64) * 60;
    if parse_rfc3339_epoch(settings.last_auto_sync_at.as_deref())
        .map(|ts| Utc::now().timestamp() - ts < interval_secs)
        .unwrap_or(false)
    {
        return false;
    }
    drop(conn);

    let guard = match agy_sync_mutex().try_lock() {
        Ok(g) => g,
        Err(TryLockError::WouldBlock) => return false,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
    };
    let res = execute_google_ai_sync_unlocked(app, "scheduled", None);
    drop(guard);

    if matches!(res, Ok((_, true))) {
        let _ = app.emit("google-ai-overview-updated", true);
        true
    } else {
        false
    }
}
