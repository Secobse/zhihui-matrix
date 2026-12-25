use super::types::{
    default_primary_label, default_primary_window_hours, default_secondary_label,
    default_secondary_window_hours, GoogleAiAccountInput, GoogleAiQuotaCalibrateInput,
    StoredGoogleAiAccount, MAX_GOOGLE_AI_ACCOUNTS, VALID_BILLING_CYCLES, VALID_PLAN_TIERS,
};
use super::validation::{
    compute_next_renewal_from_start, validate_chrome_profile_dir, validate_iso_date,
    validate_optional_rfc3339,
};
use chrono::{Datelike, Local, NaiveDate, Utc};
use rusqlite::{params, Connection};
use std::collections::BTreeSet;

pub(super) fn query_existing_columns(conn: &Connection, table_name: &str) -> BTreeSet<String> {
    let pragma = format!("PRAGMA table_info({})", table_name);
    conn.prepare(&pragma)
        .and_then(|mut s| {
            let mut set = BTreeSet::new();
            let rows = s.query_map([], |r| r.get::<_, String>(1))?;
            for col in rows.flatten() {
                set.insert(col);
            }
            Ok(set)
        })
        .unwrap_or_default()
}

/// Ensures `google_ai_subscriptions`, `google_ai_activity_spans`, and `google_ai_sync_settings`
/// exist in `usage.db` using PRAGMA-first column checks before index creation.
pub fn ensure_tables(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS google_ai_subscriptions (
            id TEXT PRIMARY KEY,
            alias TEXT NOT NULL,
            email_hint TEXT NOT NULL DEFAULT '',
            plan_tier TEXT NOT NULL DEFAULT 'pro',
            billing_cycle TEXT NOT NULL DEFAULT 'monthly',
            cycle_price_usd REAL NOT NULL DEFAULT 19.99,
            subscribed_at TEXT NOT NULL,
            renews_at TEXT NOT NULL,
            auto_renew INTEGER NOT NULL DEFAULT 1,
            is_active_local INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS google_ai_activity_spans (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id TEXT NOT NULL,
            started_epoch_secs INTEGER NOT NULL
        );
        ",
    )
    .map_err(|e| format!("初始化 Google AI 订阅表结构失败: {}", e))?;

    let sub_cols = query_existing_columns(conn, "google_ai_subscriptions");
    let sub_migrations: [(&str, &str); 15] = [
        ("primary_label", "TEXT NOT NULL DEFAULT 'Gemini 主池 (5h 窗口)'"),
        ("primary_remaining_pct", "REAL"),
        ("primary_window_hours", "INTEGER NOT NULL DEFAULT 5"),
        ("primary_resets_at", "TEXT"),
        ("secondary_label", "TEXT NOT NULL DEFAULT '周度 / 3P 模型池 (7d 窗口)'"),
        ("secondary_remaining_pct", "REAL"),
        ("secondary_window_hours", "INTEGER NOT NULL DEFAULT 168"),
        ("secondary_resets_at", "TEXT"),
        ("credits_remaining", "INTEGER"),
        ("credits_total", "INTEGER"),
        ("chrome_profile_dir", "TEXT NOT NULL DEFAULT ''"),
        ("notes", "TEXT NOT NULL DEFAULT ''"),
        ("last_calibrated_at", "TEXT"),
        ("last_refreshed_at", "TEXT"),
        ("sort_order", "INTEGER NOT NULL DEFAULT 0"),
    ];
    for (col, spec) in sub_migrations {
        if !sub_cols.contains(col) {
            let sql = format!("ALTER TABLE google_ai_subscriptions ADD COLUMN {} {}", col, spec);
            conn.execute(&sql, [])
                .map_err(|e| format!("升级 google_ai_subscriptions.{} 失败: {}", col, e))?;
        }
    }

    let span_cols = query_existing_columns(conn, "google_ai_activity_spans");
    if !span_cols.contains("ended_epoch_secs") {
        conn.execute(
            "ALTER TABLE google_ai_activity_spans ADD COLUMN ended_epoch_secs INTEGER",
            [],
        )
        .map_err(|e| format!("升级 google_ai_activity_spans.ended_epoch_secs 失败: {}", e))?;
    }

    super::db_agy::ensure_agy_schema(conn)?;

    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_gai_subs_sort ON google_ai_subscriptions(sort_order);
        CREATE INDEX IF NOT EXISTS idx_gai_spans_account ON google_ai_activity_spans(account_id);
        CREATE INDEX IF NOT EXISTS idx_gai_spans_window ON google_ai_activity_spans(started_epoch_secs, ended_epoch_secs);
        ",
    )
    .map_err(|e| format!("创建 Google AI 订阅索引失败: {}", e))?;

    Ok(())
}

pub fn list_stored_accounts(conn: &Connection) -> Result<Vec<StoredGoogleAiAccount>, String> {
    ensure_tables(conn)?;
    let mut stmt = conn
        .prepare(
            "SELECT
                id, alias, email_hint, plan_tier, billing_cycle, cycle_price_usd,
                subscribed_at, renews_at, auto_renew, is_active_local,
                primary_label, primary_remaining_pct, primary_window_hours, primary_resets_at,
                secondary_label, secondary_remaining_pct, secondary_window_hours, secondary_resets_at,
                credits_remaining, credits_total, chrome_profile_dir, notes,
                last_calibrated_at, last_refreshed_at, sort_order,
                agy_profile_enabled, agy_auth_status, agy_detected_plan,
                last_agy_synced_at, last_agy_error, agy_buckets_json, agy_profile_mode
             FROM google_ai_subscriptions
             ORDER BY sort_order ASC, id ASC",
        )
        .map_err(|e| format!("查询 Google AI 订阅列表失败: {}", e))?;

    let rows = stmt
        .query_map([], |r| {
            let mode = r
                .get::<_, Option<String>>(31)?
                .filter(|m| m == "default" || m == "isolated")
                .unwrap_or_else(|| "isolated".into());
            Ok(StoredGoogleAiAccount {
                id: r.get(0)?, alias: r.get(1)?, email_hint: r.get(2)?,
                plan_tier: r.get(3)?, billing_cycle: r.get(4)?, cycle_price_usd: r.get(5)?,
                subscribed_at: r.get(6)?, renews_at: r.get(7)?,
                auto_renew: r.get::<_, i64>(8)? != 0, is_active_local: r.get::<_, i64>(9)? != 0,
                primary_label: r.get(10)?, primary_remaining_pct: r.get(11)?,
                primary_window_hours: r.get::<_, i64>(12)?.clamp(1, 8760) as u32,
                primary_resets_at: r.get(13)?,
                secondary_label: r.get(14)?, secondary_remaining_pct: r.get(15)?,
                secondary_window_hours: r.get::<_, i64>(16)?.clamp(1, 8760) as u32,
                secondary_resets_at: r.get(17)?,
                credits_remaining: r.get(18)?, credits_total: r.get(19)?,
                chrome_profile_dir: r.get(20)?, notes: r.get(21)?,
                last_calibrated_at: r.get(22)?, last_refreshed_at: r.get(23)?, sort_order: r.get(24)?,
                agy_profile_enabled: r.get::<_, i64>(25).unwrap_or(0) != 0,
                agy_profile_mode: mode,
                agy_auth_status: r.get::<_, Option<String>>(26)?.unwrap_or_else(|| "unbound".into()),
                agy_detected_plan: r.get(27)?, last_agy_synced_at: r.get(28)?,
                last_agy_error: r.get(29)?, agy_buckets_json: r.get(30)?,
            })
        })
        .map_err(|e| format!("读取 Google AI 订阅记录失败: {}", e))?;

    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| format!("解析 Google AI 订阅记录失败: {}", e))?);
    }
    Ok(out)
}

pub fn switch_active_account_in_db(
    conn: &Connection,
    account_id: &str,
    now_epoch_secs: i64,
) -> Result<(), String> {
    ensure_tables(conn)?;
    let exists: Option<i64> = conn
        .query_row(
            "SELECT is_active_local FROM google_ai_subscriptions WHERE id = ?1",
            params![account_id],
            |r| r.get(0),
        )
        .ok();
    let Some(was_active) = exists else {
        return Err("指定的 Google AI 订阅账号不存在".to_string());
    };

    conn.execute(
        "UPDATE google_ai_subscriptions SET is_active_local = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
        params![account_id],
    )
    .map_err(|e| format!("切换当前活跃账号失败: {}", e))?;

    if was_active == 0 {
        conn.execute(
            "UPDATE google_ai_activity_spans
             SET ended_epoch_secs = ?1
             WHERE ended_epoch_secs IS NULL AND account_id != ?2",
            params![now_epoch_secs, account_id],
        )
        .ok();
        let has_open_span: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM google_ai_activity_spans WHERE account_id = ?1 AND ended_epoch_secs IS NULL)",
                params![account_id],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if !has_open_span {
            conn.execute(
                "INSERT INTO google_ai_activity_spans (account_id, started_epoch_secs, ended_epoch_secs)
                 VALUES (?1, ?2, NULL)",
                params![account_id, now_epoch_secs],
            )
            .ok();
        }
    }
    Ok(())
}

fn sanitize_pool_label(raw: &str, fallback: fn() -> String, field: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        Ok(fallback())
    } else if t.chars().count() > 48 {
        Err(format!("{}不能超过 48 个字符", field))
    } else {
        Ok(t.to_string())
    }
}

pub fn upsert_account_in_db(
    conn: &Connection,
    input: GoogleAiAccountInput,
    today: NaiveDate,
    now_epoch_secs: i64,
) -> Result<String, String> {
    ensure_tables(conn)?;
    let alias = input.alias.trim().to_string();
    if alias.is_empty() || alias.chars().count() > 48 {
        return Err("账号名称不能为空且不超过 48 个字符".to_string());
    }
    let email_hint = input.email_hint.trim().to_string();
    if email_hint.len() > 120 || email_hint.chars().any(|c| c.is_control()) {
        return Err("邮箱备注长度不能超过 120 个字符且不能包含控制字符".to_string());
    }
    let plan_tier = input.plan_tier.trim().to_ascii_lowercase();
    if !VALID_PLAN_TIERS.contains(&plan_tier.as_str()) {
        return Err(format!("不支持的 Google AI 订阅档位: {}", plan_tier));
    }
    let billing_cycle = input.billing_cycle.trim().to_ascii_lowercase();
    if !VALID_BILLING_CYCLES.contains(&billing_cycle.as_str()) {
        return Err(format!("不支持的计费周期类型: {}", billing_cycle));
    }
    if !input.cycle_price_usd.is_finite() || !(0.0..=10_000.0).contains(&input.cycle_price_usd) {
        return Err("订阅价格需在 0 ~ 10000 美元之间".to_string());
    }

    let sub_date = validate_iso_date(&input.subscribed_at, "订阅开通日期")?;
    let renew_date = if input.renews_at.trim().is_empty() {
        compute_next_renewal_from_start(sub_date, &billing_cycle, today)
    } else {
        validate_iso_date(&input.renews_at, "下次续费/到期日期")?
    };
    if renew_date < sub_date {
        return Err("下次续费/到期日期不能早于订阅开通日期".to_string());
    }

    let chrome_profile_dir = validate_chrome_profile_dir(&input.chrome_profile_dir)?;
    let notes = input.notes.trim().to_string();
    if notes.chars().count() > 240 {
        return Err("备注信息不能超过 240 个字符".to_string());
    }
    let primary_label = sanitize_pool_label(&input.primary_label, default_primary_label, "主配额池名称")?;
    let secondary_label =
        sanitize_pool_label(&input.secondary_label, default_secondary_label, "次配额池名称")?;
    let p_hours = input.primary_window_hours.clamp(1, 8760);
    let s_hours = input.secondary_window_hours.clamp(1, 8760);
    let credits_total = match input.credits_total {
        Some(v) if !(0..=10_000_000).contains(&v) => {
            return Err("AI Credits 总额范围无效".to_string())
        }
        other => other,
    };

    let existing_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM google_ai_subscriptions", [], |r| r.get(0))
        .unwrap_or(0);

    let id = match input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(existing_id) => existing_id.to_string(),
        None => format!("zhm_{}_{}", Utc::now().timestamp_millis(), existing_count + 1),
    };

    let is_existing: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM google_ai_subscriptions WHERE id = ?1)",
            params![&id],
            |r| r.get(0),
        )
        .unwrap_or(false);

    if !is_existing && existing_count >= MAX_GOOGLE_AI_ACCOUNTS as i64 {
        return Err(format!(
            "最多支持管理 {} 个 Google AI 订阅账号",
            MAX_GOOGLE_AI_ACCOUNTS
        ));
    }

    let sub_str = sub_date.format("%Y-%m-%d").to_string();
    let renew_str = renew_date.format("%Y-%m-%d").to_string();

    if is_existing {
        conn.execute(
            "UPDATE google_ai_subscriptions SET
                alias = ?2, email_hint = ?3, plan_tier = ?4, billing_cycle = ?5,
                cycle_price_usd = ?6, subscribed_at = ?7, renews_at = ?8, auto_renew = ?9,
                primary_label = ?10, primary_window_hours = ?11,
                secondary_label = ?12, secondary_window_hours = ?13,
                credits_total = ?14, chrome_profile_dir = ?15, notes = ?16
             WHERE id = ?1",
            params![
                &id, alias, email_hint, plan_tier, billing_cycle, input.cycle_price_usd,
                sub_str, renew_str, i64::from(input.auto_renew), primary_label,
                i64::from(p_hours), secondary_label, i64::from(s_hours),
                credits_total, chrome_profile_dir, notes,
            ],
        )
        .map_err(|e| format!("更新 Google AI 订阅账号失败: {}", e))?;
    } else {
        let next_order: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM google_ai_subscriptions",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        conn.execute(
            "INSERT INTO google_ai_subscriptions (
                id, alias, email_hint, plan_tier, billing_cycle, cycle_price_usd,
                subscribed_at, renews_at, auto_renew, is_active_local,
                primary_label, primary_window_hours, secondary_label, secondary_window_hours,
                credits_total, credits_remaining, chrome_profile_dir, notes, sort_order
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11, ?12, ?13, ?14, ?14, ?15, ?16, ?17)",
            params![
                &id, alias, email_hint, plan_tier, billing_cycle, input.cycle_price_usd,
                sub_str, renew_str, i64::from(input.auto_renew), primary_label,
                i64::from(p_hours), secondary_label, i64::from(s_hours),
                credits_total, chrome_profile_dir, notes, next_order,
            ],
        )
        .map_err(|e| format!("创建 Google AI 订阅账号失败: {}", e))?;
    }

    let should_activate = input.is_active_local.unwrap_or(existing_count == 0 && !is_existing);
    if should_activate {
        switch_active_account_in_db(conn, &id, now_epoch_secs)?;
    }
    Ok(id)
}

pub fn calibrate_quota_in_db(
    conn: &Connection,
    input: GoogleAiQuotaCalibrateInput,
    now_rfc3339: &str,
    now_epoch_secs: i64,
) -> Result<(), String> {
    ensure_tables(conn)?;
    let validate_pct = |val: Option<f64>, name: &str| -> Result<Option<f64>, String> {
        match val {
            Some(p) if !p.is_finite() || !(0.0..=100.0).contains(&p) => {
                Err(format!("{} 剩余百分比需在 0 ~ 100 之间", name))
            }
            Some(p) => Ok(Some((p * 10.0).round() / 10.0)),
            None => Ok(None),
        }
    };
    let p_pct = validate_pct(input.primary_remaining_pct, "主配额池")?;
    let s_pct = validate_pct(input.secondary_remaining_pct, "次配额池")?;
    let p_reset = validate_optional_rfc3339(input.primary_resets_at.as_deref(), "主配额池")?;
    let s_reset = validate_optional_rfc3339(input.secondary_resets_at.as_deref(), "次配额池")?;
    if let Some(cr) = input.credits_remaining {
        if !(0..=10_000_000).contains(&cr) {
            return Err("剩余 AI Credits 数值超出有效范围".to_string());
        }
    }

    let aid = input.account_id.trim();
    let affected = conn
        .execute(
            "UPDATE google_ai_subscriptions SET
                primary_remaining_pct = ?2,
                primary_resets_at = ?3,
                secondary_remaining_pct = ?4,
                secondary_resets_at = ?5,
                credits_remaining = COALESCE(?6, credits_remaining),
                last_calibrated_at = ?7,
                last_refreshed_at = ?7
             WHERE id = ?1",
            params![aid, p_pct, p_reset, s_pct, s_reset, input.credits_remaining, now_rfc3339],
        )
        .map_err(|e| format!("保存额度校准快照失败: {}", e))?;

    if affected == 0 {
        return Err("未找到要校准的 Google AI 订阅账号".to_string());
    }
    if input.mark_active_local.unwrap_or(false) {
        switch_active_account_in_db(conn, aid, now_epoch_secs)?;
    }
    Ok(())
}

pub fn delete_account_in_db(conn: &Connection, account_id: &str) -> Result<(), String> {
    ensure_tables(conn)?;
    let aid = account_id.trim();
    let existing_meta: Option<(String, String)> = conn
        .query_row(
            "SELECT COALESCE(agy_profile_mode, 'isolated'), COALESCE(email_hint, '')
             FROM google_ai_subscriptions WHERE id = ?1",
            params![aid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    conn.execute("DELETE FROM google_ai_activity_spans WHERE account_id = ?1", params![aid]).ok();
    let removed = conn
        .execute("DELETE FROM google_ai_subscriptions WHERE id = ?1", params![aid])
        .map_err(|e| format!("删除 Google AI 订阅账号失败: {}", e))?;
    if removed == 0 {
        return Err("指定的 Google AI 订阅账号不存在".to_string());
    }
    if let Some((mode, email)) = existing_meta {
        if mode == "default" {
            let key = if email.trim().is_empty() {
                super::agy_default::DEFAULT_AGY_FALLBACK_DISMISS_KEY
            } else {
                email.trim()
            };
            super::db_agy::add_dismissed_default_email_in_db(conn, key);
        } else if super::agy_isolated_scan::is_managed_internal_profile_id(aid) {
            let _ = super::agy_cli::logout_and_remove_agy_profile(aid);
        } else {
            let key = super::agy_isolated_scan::isolated_profile_dismiss_key(aid);
            super::db_agy::add_dismissed_default_email_in_db(conn, &key);
        }
    }
    Ok(())
}

pub fn bootstrap_default_accounts_in_db(
    conn: &Connection,
    count: usize,
    now_epoch_secs: i64,
) -> Result<usize, String> {
    ensure_tables(conn)?;
    let existing: i64 = conn
        .query_row("SELECT COUNT(*) FROM google_ai_subscriptions", [], |r| r.get(0))
        .unwrap_or(0);
    if existing > 0 {
        return Ok(0);
    }
    let target = count.clamp(1, MAX_GOOGLE_AI_ACCOUNTS);
    let today = Local::now().date_naive();
    let start_of_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    for idx in 0..target {
        let profile = if idx == 0 { "Default".into() } else { format!("Profile {}", idx) };
        upsert_account_in_db(
            conn,
            GoogleAiAccountInput {
                id: Some(format!("zhm_slot_{}", idx + 1)),
                alias: format!("Google AI 订阅 #{}", idx + 1),
                email_hint: String::new(),
                plan_tier: "pro".into(),
                billing_cycle: "monthly".into(),
                cycle_price_usd: 19.99,
                subscribed_at: start_of_month.format("%Y-%m-%d").to_string(),
                renews_at: String::new(),
                auto_renew: true,
                primary_label: default_primary_label(),
                primary_window_hours: default_primary_window_hours(),
                secondary_label: default_secondary_label(),
                secondary_window_hours: default_secondary_window_hours(),
                credits_total: Some(1_000),
                chrome_profile_dir: profile,
                notes: String::new(),
                is_active_local: Some(idx == 0),
            },
            today,
            now_epoch_secs,
        )?;
    }
    Ok(target)
}

pub fn bootstrap_four_accounts_in_db(
    conn: &Connection,
    now_epoch_secs: i64,
) -> Result<usize, String> {
    bootstrap_default_accounts_in_db(conn, 4, now_epoch_secs)
}
