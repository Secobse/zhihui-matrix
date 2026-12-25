use super::db::{ensure_tables, query_existing_columns};
use super::telemetry::parse_timestamp_to_epoch_secs;
use super::types::{
    GoogleAiSyncSettings, ParsedAgyUsageSnapshot, VALID_SYNC_INTERVAL_MINUTES,
};
use super::validation::validate_optional_rfc3339;
use chrono::{Duration, Local};
use rusqlite::{params, Connection};

/// Migrates `agy_*` columns onto `google_ai_subscriptions` and ensures `google_ai_sync_settings`
/// using PRAGMA-first column checks for smooth upgrades on legacy `~/.zhihui-matrix/usage.db`.
pub fn ensure_agy_schema(conn: &Connection) -> Result<(), String> {
    let sub_cols = query_existing_columns(conn, "google_ai_subscriptions");
    let agy_migrations: [(&str, &str); 7] = [
        ("agy_profile_enabled", "INTEGER NOT NULL DEFAULT 0"),
        ("agy_profile_mode", "TEXT NOT NULL DEFAULT 'isolated'"),
        ("agy_auth_status", "TEXT NOT NULL DEFAULT 'unbound'"),
        ("agy_detected_plan", "TEXT"),
        ("last_agy_synced_at", "TEXT"),
        ("last_agy_error", "TEXT"),
        ("agy_buckets_json", "TEXT"),
    ];
    for (col, spec) in agy_migrations {
        if !sub_cols.contains(col) {
            let sql = format!(
                "ALTER TABLE google_ai_subscriptions ADD COLUMN {} {}",
                col, spec
            );
            conn.execute(&sql, [])
                .map_err(|e| format!("升级 google_ai_subscriptions.{} 失败: {}", col, e))?;
        }
    }

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS google_ai_sync_settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            auto_sync_enabled INTEGER NOT NULL DEFAULT 1,
            interval_minutes INTEGER NOT NULL DEFAULT 30,
            sync_on_page_open INTEGER NOT NULL DEFAULT 1,
            last_auto_sync_at TEXT
        );
        ",
    )
    .map_err(|e| format!("初始化 google_ai_sync_settings 表结构失败: {}", e))?;

    let sync_cols = query_existing_columns(conn, "google_ai_sync_settings");
    let sync_migrations: [(&str, &str); 5] = [
        ("auto_sync_enabled", "INTEGER NOT NULL DEFAULT 1"),
        ("interval_minutes", "INTEGER NOT NULL DEFAULT 30"),
        ("sync_on_page_open", "INTEGER NOT NULL DEFAULT 1"),
        ("last_auto_sync_at", "TEXT"),
        ("dismissed_default_emails", "TEXT NOT NULL DEFAULT ''"),
    ];
    for (col, spec) in sync_migrations {
        if !sync_cols.contains(col) {
            let sql = format!(
                "ALTER TABLE google_ai_sync_settings ADD COLUMN {} {}",
                col, spec
            );
            conn.execute(&sql, [])
                .map_err(|e| format!("升级 google_ai_sync_settings.{} 失败: {}", col, e))?;
        }
    }

    conn.execute(
        "INSERT OR IGNORE INTO google_ai_sync_settings
            (id, auto_sync_enabled, interval_minutes, sync_on_page_open, last_auto_sync_at)
         VALUES (1, 1, 30, 1, NULL)",
        [],
    )
    .map_err(|e| format!("初始化默认 Google AI 同步配置失败: {}", e))?;

    Ok(())
}

pub fn normalize_sync_interval_minutes(raw: u32) -> u32 {
    if VALID_SYNC_INTERVAL_MINUTES.contains(&raw) {
        return raw;
    }
    if raw < 23 {
        15
    } else if raw < 45 {
        30
    } else if raw < 90 {
        60
    } else {
        120
    }
}

pub fn get_sync_settings_in_db(conn: &Connection) -> GoogleAiSyncSettings {
    if ensure_tables(conn).is_err() {
        return GoogleAiSyncSettings::default();
    }
    conn.query_row(
        "SELECT auto_sync_enabled, interval_minutes, sync_on_page_open, last_auto_sync_at
         FROM google_ai_sync_settings
         WHERE id = 1",
        [],
        |r| {
            let raw_interval = r.get::<_, i64>(1).unwrap_or(30).clamp(1, 1440) as u32;
            Ok(GoogleAiSyncSettings {
                auto_sync_enabled: r.get::<_, i64>(0).unwrap_or(1) != 0,
                interval_minutes: normalize_sync_interval_minutes(raw_interval),
                sync_on_page_open: r.get::<_, i64>(2).unwrap_or(1) != 0,
                last_auto_sync_at: r.get(3)?,
            })
        },
    )
    .unwrap_or_default()
}

pub fn save_sync_settings_in_db(
    conn: &Connection,
    settings: &GoogleAiSyncSettings,
) -> Result<GoogleAiSyncSettings, String> {
    ensure_tables(conn)?;
    let interval = normalize_sync_interval_minutes(settings.interval_minutes);
    let last_auto =
        validate_optional_rfc3339(settings.last_auto_sync_at.as_deref(), "上次自动同步")?;

    conn.execute(
        "UPDATE google_ai_sync_settings SET
            auto_sync_enabled = ?1,
            interval_minutes = ?2,
            sync_on_page_open = ?3,
            last_auto_sync_at = COALESCE(?4, last_auto_sync_at)
         WHERE id = 1",
        params![
            i64::from(settings.auto_sync_enabled),
            i64::from(interval),
            i64::from(settings.sync_on_page_open),
            last_auto,
        ],
    )
    .map_err(|e| format!("保存 Google AI 定时同步设置失败: {}", e))?;

    Ok(get_sync_settings_in_db(conn))
}

pub fn touch_last_auto_sync_at_in_db(conn: &Connection, now_rfc3339: &str) -> Result<(), String> {
    ensure_tables(conn)?;
    conn.execute(
        "UPDATE google_ai_sync_settings SET last_auto_sync_at = ?1 WHERE id = 1",
        params![now_rfc3339],
    )
    .map_err(|e| format!("更新上次自动同步时间戳失败: {}", e))?;
    Ok(())
}

pub fn apply_agy_usage_snapshot_in_db(
    conn: &Connection,
    account_id: &str,
    snap: &ParsedAgyUsageSnapshot,
    now_rfc3339: &str,
) -> Result<(), String> {
    apply_agy_usage_snapshot_with_mode_in_db(conn, account_id, snap, "isolated", now_rfc3339)
}

pub fn apply_agy_usage_snapshot_with_mode_in_db(
    conn: &Connection,
    account_id: &str,
    snap: &ParsedAgyUsageSnapshot,
    profile_mode: &str,
    now_rfc3339: &str,
) -> Result<(), String> {
    ensure_tables(conn)?;
    let aid = account_id.trim();
    let mode = if profile_mode.trim() == "default" {
        "default"
    } else {
        "isolated"
    };
    let round_pct = |val: Option<f64>| -> Option<f64> {
        val.filter(|v| v.is_finite())
            .map(|v| ((v.clamp(0.0, 100.0)) * 10.0).round() / 10.0)
    };
    let p_pct = round_pct(snap.primary_remaining_pct);
    let s_pct = round_pct(snap.secondary_remaining_pct);
    let p_reset = validate_optional_rfc3339(snap.primary_resets_at.as_deref(), "主配额池")?;
    let s_reset = validate_optional_rfc3339(snap.secondary_resets_at.as_deref(), "次配额池")?;
    let detected_plan = snap
        .detected_plan_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let buckets_json = serde_json::to_string(&snap.buckets)
        .map_err(|e| format!("序列化 agy 配额桶列表失败: {}", e))?;
    let single_weekly =
        snap.buckets.len() == 1 && snap.buckets[0].window == "7d" && snap.secondary_remaining_pct.is_none();
    let promote_ultra = i64::from(snap.normalized_plan_tier.as_deref() == Some("ultra"));

    let affected = conn
        .execute(
            "UPDATE google_ai_subscriptions SET
                plan_tier = CASE
                    WHEN ?13 = 1 AND plan_tier = 'pro' THEN 'ultra'
                    ELSE plan_tier
                END,
                cycle_price_usd = CASE
                    WHEN ?13 = 1 AND plan_tier = 'pro' AND ABS(cycle_price_usd - 19.99) < 0.05 THEN 249.99
                    ELSE cycle_price_usd
                END,
                primary_label = CASE
                    WHEN ?12 = 1 THEN 'Gemini 周度总池 (7d 窗口)'
                    WHEN primary_label = 'Gemini 周度总池 (7d 窗口)' THEN 'Gemini 主池 (5h 窗口)'
                    ELSE primary_label
                END,
                primary_window_hours = CASE
                    WHEN ?12 = 1 THEN 168
                    WHEN primary_window_hours = 168 AND primary_label = 'Gemini 周度总池 (7d 窗口)' THEN 5
                    ELSE primary_window_hours
                END,
                primary_remaining_pct = ?2,
                primary_resets_at = ?3,
                secondary_remaining_pct = ?4,
                secondary_resets_at = ?5,
                credits_remaining = COALESCE(?6, credits_remaining),
                credits_total = COALESCE(?7, credits_total),
                agy_profile_enabled = 1,
                agy_profile_mode = ?11,
                agy_auth_status = 'authorized',
                agy_detected_plan = COALESCE(?8, agy_detected_plan),
                last_agy_synced_at = ?9,
                last_refreshed_at = ?9,
                last_calibrated_at = ?9,
                last_agy_error = NULL,
                agy_buckets_json = ?10
             WHERE id = ?1",
            params![
                aid,
                p_pct,
                p_reset,
                s_pct,
                s_reset,
                snap.credits_remaining,
                snap.credits_total,
                detected_plan,
                now_rfc3339,
                buckets_json,
                mode,
                i64::from(single_weekly),
                promote_ultra,
            ],
        )
        .map_err(|e| format!("写入 agy 实时额度快照失败: {}", e))?;

    if affected == 0 {
        return Err("指定的 Google AI 订阅账号不存在".to_string());
    }
    Ok(())
}

pub fn mark_agy_sync_error_in_db(
    conn: &Connection,
    account_id: &str,
    auth_status: &str,
    err_msg: &str,
) -> Result<(), String> {
    ensure_tables(conn)?;
    let aid = account_id.trim();
    let current_status: String = conn
        .query_row(
            "SELECT agy_auth_status FROM google_ai_subscriptions WHERE id = ?1",
            params![aid],
            |r| r.get(0),
        )
        .map_err(|_| "指定的 Google AI 订阅账号不存在".to_string())?;

    let trimmed_err = err_msg.trim();
    let is_expired =
        trimmed_err.starts_with("AGY_AUTH_EXPIRED:") || auth_status.trim() == "expired";
    let next_status = if is_expired {
        "expired"
    } else if current_status == "authorized" {
        "error"
    } else if matches!(
        auth_status.trim(),
        "unbound" | "pending" | "authorized" | "expired" | "error"
    ) {
        auth_status.trim()
    } else {
        current_status.as_str()
    };

    let clean_err = if let Some(rest) = trimmed_err.strip_prefix("AGY_AUTH_EXPIRED:") {
        let r = rest.trim();
        if r.is_empty() {
            trimmed_err
        } else {
            r
        }
    } else {
        trimmed_err
    };

    conn.execute(
        "UPDATE google_ai_subscriptions
         SET agy_auth_status = ?2, last_agy_error = ?3
         WHERE id = ?1",
        params![aid, next_status, clean_err],
    )
    .map_err(|e| format!("记录 agy 同步错误状态失败: {}", e))?;
    Ok(())
}

pub fn set_agy_auth_pending_in_db(conn: &Connection, account_id: &str) -> Result<(), String> {
    ensure_tables(conn)?;
    let affected = conn
        .execute(
            "UPDATE google_ai_subscriptions
             SET agy_auth_status = CASE
                     WHEN agy_auth_status = 'authorized' THEN 'authorized'
                     ELSE 'pending'
                 END,
                 last_agy_error = NULL
             WHERE id = ?1",
            params![account_id.trim()],
        )
        .map_err(|e| format!("更新 agy 授权等待状态失败: {}", e))?;
    if affected == 0 {
        return Err("指定的 Google AI 订阅账号不存在".to_string());
    }
    Ok(())
}

pub fn reset_pending_agy_auth_in_db(conn: &Connection) {
    let _ = conn.execute(
        "UPDATE google_ai_subscriptions
         SET agy_auth_status = 'unbound'
         WHERE agy_auth_status = 'pending' AND agy_profile_enabled = 0",
        [],
    );
}

pub fn mark_agy_authorized_with_warning_in_db(
    conn: &Connection,
    account_id: &str,
    err_msg: &str,
) -> Result<(), String> {
    mark_agy_authorized_with_mode_warning_in_db(conn, account_id, "isolated", err_msg)
}

pub fn mark_agy_authorized_with_mode_warning_in_db(
    conn: &Connection,
    account_id: &str,
    profile_mode: &str,
    err_msg: &str,
) -> Result<(), String> {
    ensure_tables(conn)?;
    let mode = if profile_mode.trim() == "default" {
        "default"
    } else {
        "isolated"
    };
    let affected = conn
        .execute(
            "UPDATE google_ai_subscriptions
             SET agy_profile_enabled = 1,
                 agy_profile_mode = ?3,
                 agy_auth_status = 'authorized',
                 last_agy_error = ?2
             WHERE id = ?1",
            params![account_id.trim(), err_msg.trim(), mode],
        )
        .map_err(|e| format!("保存 agy 授权状态失败: {}", e))?;
    if affected == 0 {
        return Err("指定的 Google AI 订阅账号不存在".to_string());
    }
    Ok(())
}

pub fn unlink_agy_profile_in_db(conn: &Connection, account_id: &str) -> Result<(), String> {
    ensure_tables(conn)?;
    let affected = conn
        .execute(
            "UPDATE google_ai_subscriptions SET
                agy_profile_enabled = 0,
                agy_profile_mode = 'isolated',
                agy_auth_status = 'unbound',
                agy_detected_plan = NULL,
                last_agy_error = NULL,
                agy_buckets_json = NULL
             WHERE id = ?1",
            params![account_id.trim()],
        )
        .map_err(|e| format!("解除 agy 绑定状态失败: {}", e))?;
    if affected == 0 {
        return Err("指定的 Google AI 订阅账号不存在".to_string());
    }
    Ok(())
}

fn read_dismissed_default_emails(conn: &Connection) -> Vec<String> {
    let raw: String = conn
        .query_row(
            "SELECT COALESCE(dismissed_default_emails, '') FROM google_ai_sync_settings WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or_default();
    raw.split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn is_default_email_dismissed_in_db(conn: &Connection, key: &str) -> bool {
    let norm = key.trim().to_ascii_lowercase();
    !norm.is_empty() && read_dismissed_default_emails(conn).iter().any(|x| x == &norm)
}

pub fn add_dismissed_default_email_in_db(conn: &Connection, key: &str) {
    if ensure_tables(conn).is_err() {
        return;
    }
    let norm = key.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return;
    }
    let mut list = read_dismissed_default_emails(conn);
    if !list.iter().any(|x| x == &norm) {
        list.push(norm);
        let _ = conn.execute(
            "UPDATE google_ai_sync_settings SET dismissed_default_emails = ?1 WHERE id = 1",
            params![list.join(",")],
        );
    }
}

pub fn remove_dismissed_default_email_in_db(conn: &Connection, key: &str) {
    if ensure_tables(conn).is_err() {
        return;
    }
    let norm = key.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return;
    }
    let list: Vec<String> = read_dismissed_default_emails(conn)
        .into_iter()
        .filter(|x| x != &norm)
        .collect();
    let _ = conn.execute(
        "UPDATE google_ai_sync_settings SET dismissed_default_emails = ?1 WHERE id = 1",
        params![list.join(",")],
    );
}

/// Finds the maximum UTC epoch timestamp of local Google / `antigravity` / `gemini-cli` rows
/// in `usage_events` over the recent 7 days (parsed into epoch seconds to handle mixed formats).
pub fn query_latest_local_google_usage_epoch(conn: &Connection) -> Option<i64> {
    let min_date = (Local::now().date_naive() - Duration::days(7))
        .format("%Y-%m-%d")
        .to_string();
    let mut stmt = conn
        .prepare(
            "SELECT date, timestamp
             FROM usage_events
             WHERE date >= ?1
               AND (provider = 'Google' OR agent IN ('antigravity', 'gemini-cli'))",
        )
        .ok()?;
    let rows = stmt
        .query_map(params![min_date], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .ok()?;

    let mut latest: Option<i64> = None;
    for (date_str, ts_str) in rows.flatten() {
        if let Some(ts) = parse_timestamp_to_epoch_secs(&ts_str, &date_str) {
            latest = Some(latest.map_or(ts, |cur| cur.max(ts)));
        }
    }
    latest
}
