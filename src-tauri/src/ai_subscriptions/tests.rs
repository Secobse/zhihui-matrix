use crate::ai_subscriptions::db::{
    bootstrap_default_accounts_in_db, bootstrap_four_accounts_in_db, calibrate_quota_in_db,
    delete_account_in_db, ensure_tables, list_stored_accounts, switch_active_account_in_db,
    upsert_account_in_db,
};
use crate::ai_subscriptions::db_agy::{
    apply_agy_usage_snapshot_in_db, get_sync_settings_in_db, mark_agy_sync_error_in_db,
    query_latest_local_google_usage_epoch, save_sync_settings_in_db, unlink_agy_profile_in_db,
};
use crate::ai_subscriptions::refresh::{
    build_overview_from_conn, rollover_expired_state_in_db, should_skip_auto_agy_sync,
    AutoAgySkipReason, OverviewMetaContext,
};
use crate::ai_subscriptions::telemetry::detect_readonly_gemini_cli_active_email;
use crate::ai_subscriptions::types::{
    GoogleAiAccountInput, GoogleAiAgyBucketItem, GoogleAiQuotaCalibrateInput,
    GoogleAiSyncSettings, ParsedAgyUsageSnapshot, MAX_GOOGLE_AI_ACCOUNTS,
};
use crate::ai_subscriptions::validation::validate_chrome_profile_dir;
use crate::google_usage_probe as usage_tracker;
use chrono::NaiveDate;
use rusqlite::{params, Connection};
use std::fs;

fn temp_test_db(tag: &str) -> (std::path::PathBuf, Connection) {
    let dir = std::env::temp_dir().join(format!(
        "zhihui_matrix_gai_test_{}_{}",
        tag,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    let conn = usage_tracker::open_db_at(&dir.join("usage.db")).expect("open usage db");
    (dir, conn)
}

fn insert_google_usage_event(
    conn: &Connection,
    key: &str,
    date: &str,
    ts: &str,
    reqs: i64,
    tokens: i64,
    cost: f64,
) {
    conn.execute(
        "INSERT INTO usage_events (
            event_key, agent, provider, model, project, date, timestamp,
            request_count, input_tokens, output_tokens, cache_read_tokens,
            cache_write_tokens, reasoning_tokens, total_tokens, cost_usd, cost_known, source_file
         ) VALUES (?1, 'antigravity', 'Google', 'gemini-2.5-pro', 'zhihui-matrix', ?2, ?3,
                   ?4, ?5, 0, 0, 0, 0, ?5, ?6, 1, 'local')",
        params![key, date, ts, reqs, tokens, cost],
    )
    .expect("insert usage event");
}

fn sample_account_input(id: Option<String>, alias: &str, profile: &str) -> GoogleAiAccountInput {
    GoogleAiAccountInput {
        id,
        alias: alias.to_string(),
        email_hint: String::new(),
        plan_tier: "pro".to_string(),
        billing_cycle: "monthly".to_string(),
        cycle_price_usd: 19.99,
        subscribed_at: "2026-12-01".to_string(),
        renews_at: "2027-01-01".to_string(),
        auto_renew: true,
        primary_label: "Gemini 5h".to_string(),
        primary_window_hours: 5,
        secondary_label: "3P 周额度".to_string(),
        secondary_window_hours: 168,
        credits_total: Some(1000),
        chrome_profile_dir: profile.to_string(),
        notes: String::new(),
        is_active_local: None,
    }
}

#[test]
fn test_pragma_smooth_migration_from_minimal_legacy_table() {
    let conn = Connection::open_in_memory().expect("in-memory sqlite");
    conn.execute_batch(
        "
        CREATE TABLE google_ai_subscriptions (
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
        INSERT INTO google_ai_subscriptions (id, alias, subscribed_at, renews_at)
        VALUES ('legacy_1', '旧版账号 #1', '2026-10-01', '2026-11-01');
        ",
    )
    .expect("seed minimal table");

    ensure_tables(&conn).expect("smooth migration succeeds without no-such-column");
    let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
    let overview =
        build_overview_from_conn(&conn, OverviewMetaContext::default(), today, 1_798_089_600)
            .unwrap();
    assert_eq!(overview.total_accounts, 1);
    assert_eq!(overview.max_accounts, MAX_GOOGLE_AI_ACCOUNTS);
    assert_eq!(overview.accounts[0].alias, "旧版账号 #1");
    assert_eq!(overview.accounts[0].primary_quota.window_hours, 5);
    assert!(!overview.accounts[0].agy_profile_enabled);
    assert_eq!(overview.accounts[0].agy_auth_status, "unbound");
    assert!(overview.accounts[0].agy_buckets.is_empty());
    assert!(overview.sync_settings.auto_sync_enabled);
    assert_eq!(overview.sync_settings.interval_minutes, 30);
    assert!(overview.sync_settings.sync_on_page_open);
}

#[test]
fn test_ten_account_cap_and_agy_db_lifecycle() {
    let (dir, conn) = temp_test_db("ten_cap");
    let t0 = 1_798_080_000i64;
    let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();

    let created =
        bootstrap_default_accounts_in_db(&conn, 10, t0).expect("bootstrap 10 accounts succeeds");
    assert_eq!(created, 10);

    let stored = list_stored_accounts(&conn).unwrap();
    assert_eq!(stored.len(), 10);
    assert_eq!(stored[0].chrome_profile_dir, "Default");
    assert_eq!(stored[9].chrome_profile_dir, "Profile 9");

    upsert_account_in_db(
        &conn,
        sample_account_input(Some("zhm_slot_10".to_string()), "主力 #10", "Profile 9"),
        today,
        t0,
    )
    .expect("updating existing 10th account succeeds");

    let eleventh_err = upsert_account_in_db(
        &conn,
        sample_account_input(None, "超限账号 #11", ""),
        today,
        t0,
    )
    .expect_err("11th account must be rejected");
    assert!(
        eleventh_err.contains("最多支持管理 10 个"),
        "unexpected error: {}",
        eleventh_err
    );

    let saved_settings = save_sync_settings_in_db(
        &conn,
        &GoogleAiSyncSettings {
            auto_sync_enabled: true,
            interval_minutes: 5,
            sync_on_page_open: false,
            last_auto_sync_at: Some("2026-12-24T03:00:00Z".to_string()),
        },
    )
    .unwrap();
    assert_eq!(saved_settings.interval_minutes, 15);
    assert!(!saved_settings.sync_on_page_open);
    assert_eq!(get_sync_settings_in_db(&conn).interval_minutes, 15);

    let snap = ParsedAgyUsageSnapshot {
        detected_plan_label: Some("Google AI Ultra".to_string()),
        normalized_plan_tier: Some("ultra".to_string()),
        credits_remaining: Some(24_100),
        credits_total: Some(25_000),
        primary_remaining_pct: Some(82.4),
        primary_resets_at: Some("2026-12-24T07:00:00Z".to_string()),
        secondary_remaining_pct: Some(64.0),
        secondary_resets_at: Some("2026-12-30T00:00:00Z".to_string()),
        buckets: vec![
            GoogleAiAgyBucketItem {
                id: "gemini-5h".to_string(),
                group_name: "Gemini Models".to_string(),
                label: "Gemini 5h".to_string(),
                window: "5h".to_string(),
                remaining_pct: 82.4,
                resets_at: Some("2026-12-24T07:00:00Z".to_string()),
            },
            GoogleAiAgyBucketItem {
                id: "3p-7d".to_string(),
                group_name: "Claude/GPT".to_string(),
                label: "Claude/GPT 7d".to_string(),
                window: "7d".to_string(),
                remaining_pct: 64.0,
                resets_at: Some("2026-12-30T00:00:00Z".to_string()),
            },
        ],
    };
    apply_agy_usage_snapshot_in_db(&conn, "zhm_slot_1", &snap, "2026-12-24T03:00:00Z").unwrap();

    let ov = build_overview_from_conn(&conn, OverviewMetaContext::default(), today, t0).unwrap();
    let acc1 = ov.accounts.iter().find(|a| a.id == "zhm_slot_1").unwrap();
    assert!(acc1.agy_profile_enabled);
    assert_eq!(acc1.agy_auth_status, "authorized");
    assert_eq!(acc1.agy_detected_plan.as_deref(), Some("Google AI Ultra"));
    assert_eq!(acc1.agy_buckets.len(), 2);
    assert_eq!(acc1.credits_remaining, Some(24_100));

    mark_agy_sync_error_in_db(&conn, "zhm_slot_1", "authorized", "subprocess timeout").unwrap();
    let s1 = list_stored_accounts(&conn).unwrap().into_iter().find(|a| a.id == "zhm_slot_1").unwrap();
    assert_eq!(s1.agy_auth_status, "error");
    assert_eq!(s1.last_agy_error.as_deref(), Some("subprocess timeout"));

    mark_agy_sync_error_in_db(&conn, "zhm_slot_1", "error", "AGY_AUTH_EXPIRED: token expired")
        .unwrap();
    let s1_exp = list_stored_accounts(&conn).unwrap().into_iter().find(|a| a.id == "zhm_slot_1").unwrap();
    assert_eq!(s1_exp.agy_auth_status, "expired");

    unlink_agy_profile_in_db(&conn, "zhm_slot_1").unwrap();
    let s1_un = list_stored_accounts(&conn).unwrap().into_iter().find(|a| a.id == "zhm_slot_1").unwrap();
    assert!(!s1_un.agy_profile_enabled);
    assert_eq!(s1_un.agy_auth_status, "unbound");
    assert!(s1_un.agy_buckets_json.is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_smart_skip_evaluator_all_scenarios() {
    let (dir, conn) = temp_test_db("smart_skip");
    let t_sync = 1_798_081_200i64; // 2026-12-24T03:00:00Z
    bootstrap_default_accounts_in_db(&conn, 2, t_sync).unwrap();

    let unbound = list_stored_accounts(&conn).unwrap().remove(0);
    assert_eq!(
        should_skip_auto_agy_sync(&unbound, "page_open", true, 30, None, t_sync + 600),
        Some(AutoAgySkipReason::NotBound)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&unbound, "manual", true, 30, None, t_sync + 600),
        Some(AutoAgySkipReason::NotBound)
    );

    let base_snap = ParsedAgyUsageSnapshot {
        primary_remaining_pct: Some(85.0),
        primary_resets_at: Some("2026-12-24T08:00:00Z".to_string()),
        secondary_remaining_pct: Some(90.0),
        secondary_resets_at: Some("2026-12-30T00:00:00Z".to_string()),
        ..Default::default()
    };
    apply_agy_usage_snapshot_in_db(&conn, "zhm_slot_1", &base_snap, "2026-12-24T03:00:00Z").unwrap();
    apply_agy_usage_snapshot_in_db(&conn, "zhm_slot_2", &base_snap, "2026-12-24T03:00:00Z").unwrap();

    let stored = list_stored_accounts(&conn).unwrap();
    let active_acc = stored[0].clone();
    let standby_acc = stored[1].clone();

    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "page_open", false, 30, None, t_sync + 600),
        Some(AutoAgySkipReason::CliMissing)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "manual", true, 30, None, t_sync + 10),
        None
    );
    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "page_open", true, 30, Some(t_sync + 30), t_sync + 90),
        Some(AutoAgySkipReason::MinCooldown)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "page_open", true, 30, None, t_sync + 600),
        Some(AutoAgySkipReason::ActiveNoNewLocalUsage)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "scheduled", true, 30, None, t_sync + 1850),
        None
    );

    insert_google_usage_event(&conn, "ev_agy_1", "2026-12-24", "2026-12-24T03:05:00Z", 1, 1500, 0.05);
    let latest_usage = query_latest_local_google_usage_epoch(&conn);
    assert_eq!(latest_usage, Some(t_sync + 300));
    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "page_open", true, 30, latest_usage, t_sync + 360),
        None
    );
    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "scheduled", true, 30, latest_usage, t_sync + 600),
        Some(AutoAgySkipReason::MinCooldown)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&active_acc, "scheduled", true, 30, latest_usage, t_sync + 960),
        None
    );

    assert_eq!(
        should_skip_auto_agy_sync(&standby_acc, "page_open", true, 60, latest_usage, t_sync + 1800),
        Some(AutoAgySkipReason::StandbyFresh)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&standby_acc, "scheduled", true, 60, latest_usage, t_sync + 3660),
        None
    );

    let mut cooling_acc = active_acc.clone();
    cooling_acc.primary_remaining_pct = Some(0.0);
    cooling_acc.primary_resets_at = Some("2026-12-24T04:00:00Z".to_string());
    assert_eq!(
        should_skip_auto_agy_sync(&cooling_acc, "page_open", true, 30, latest_usage, t_sync + 2400),
        Some(AutoAgySkipReason::CoolingUntilReset)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&cooling_acc, "scheduled", true, 30, None, t_sync + 3599),
        Some(AutoAgySkipReason::CoolingUntilReset)
    );
    assert_eq!(
        should_skip_auto_agy_sync(&cooling_acc, "page_open", true, 30, None, t_sync + 3600),
        None
    );
    assert_eq!(
        should_skip_auto_agy_sync(&cooling_acc, "manual", true, 30, None, t_sync + 2400),
        None
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_four_account_lifecycle_reset_rollover_and_activity_span_attribution() {
    let (dir, conn) = temp_test_db("lifecycle");
    let t0 = 1_798_080_000i64;
    let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();

    assert_eq!(bootstrap_four_accounts_in_db(&conn, t0).unwrap(), 4);

    let mut s1_in = sample_account_input(Some("zhm_slot_1".to_string()), "主力 AI Pro #1", "Default");
    s1_in.subscribed_at = "2026-09-15".to_string();
    s1_in.renews_at = "2026-11-15".to_string();
    s1_in.is_active_local = Some(true);
    upsert_account_in_db(&conn, s1_in, today, t0).unwrap();

    let mut s2_in =
        sample_account_input(Some("zhm_slot_2".to_string()), "工作 AI Ultra #2", "Profile 1");
    s2_in.plan_tier = "ultra".to_string();
    s2_in.cycle_price_usd = 249.99;
    s2_in.credits_total = Some(25000);
    s2_in.is_active_local = Some(false);
    upsert_account_in_db(&conn, s2_in, today, t0).unwrap();

    calibrate_quota_in_db(
        &conn,
        GoogleAiQuotaCalibrateInput {
            account_id: "zhm_slot_1".to_string(),
            primary_remaining_pct: Some(0.0),
            primary_resets_at: Some("2026-12-24T03:00:00Z".to_string()),
            secondary_remaining_pct: Some(65.0),
            secondary_resets_at: Some("2026-12-29T00:00:00Z".to_string()),
            credits_remaining: Some(720),
            mark_active_local: None,
        },
        "2026-12-24T02:45:00Z",
        t0 + 300,
    )
    .unwrap();

    insert_google_usage_event(&conn, "ev_1", "2026-12-24", "2026-12-24T02:50:00Z", 3, 15000, 1.25);
    switch_active_account_in_db(&conn, "zhm_slot_2", t0 + 1200).unwrap();
    insert_google_usage_event(&conn, "ev_2", "2026-12-24", "2026-12-24T03:10:00Z", 2, 30000, 2.50);

    let pre = build_overview_from_conn(&conn, OverviewMetaContext::default(), today, t0 + 900).unwrap();
    let pre_s1 = pre.accounts.iter().find(|a| a.id == "zhm_slot_1").unwrap();
    assert_eq!(pre_s1.overall_status, "cooling");
    assert_eq!(pre_s1.primary_quota.effective_remaining_pct, Some(0.0));

    let (rolled_w, rolled_r, _) =
        rollover_expired_state_in_db(&conn, None, None, today, "2026-12-24T03:20:00Z", t0 + 2400)
            .unwrap();
    assert_eq!(rolled_w, 1);
    assert_eq!(rolled_r, 1);

    let post = build_overview_from_conn(&conn, OverviewMetaContext::default(), today, t0 + 2400).unwrap();
    let s1 = post.accounts.iter().find(|a| a.id == "zhm_slot_1").unwrap();
    let s2 = post.accounts.iter().find(|a| a.id == "zhm_slot_2").unwrap();

    assert_eq!(s1.primary_quota.effective_remaining_pct, Some(100.0));
    assert_eq!(s1.overall_status, "ready");
    assert_eq!(s1.renews_at, "2027-01-15");
    assert_eq!(s1.days_until_renewal, 22);
    assert_eq!(s1.telemetry.window_5h_tokens, 15_000);
    assert!((s1.telemetry.billing_cycle_equivalent_usd - 1.25).abs() < 1e-6);
    assert_eq!(s2.telemetry.window_5h_tokens, 30_000);
    assert!((s2.telemetry.billing_cycle_equivalent_usd - 2.50).abs() < 1e-6);

    delete_account_in_db(&conn, "zhm_slot_4").unwrap();
    let after_del =
        build_overview_from_conn(&conn, OverviewMetaContext::default(), today, t0 + 2400).unwrap();
    assert_eq!(after_del.total_accounts, 3);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_security_validations_and_readonly_gemini_account_hint() {
    assert!(validate_chrome_profile_dir("").is_ok());
    assert!(validate_chrome_profile_dir("Default").is_ok());
    assert!(validate_chrome_profile_dir("Profile 3").is_ok());
    assert!(validate_chrome_profile_dir("../Profile 1").is_err());
    assert!(validate_chrome_profile_dir("Profile 0").is_err());
    assert!(validate_chrome_profile_dir("--remote-debugging-port=9222").is_err());
    assert!(validate_chrome_profile_dir("Profile 1; whoami").is_err());

    let fake_home =
        std::env::temp_dir().join(format!("zhihui_matrix_gemini_hint_{}", std::process::id()));
    let _ = fs::remove_dir_all(&fake_home);
    fs::create_dir_all(fake_home.join(".gemini")).unwrap();
    fs::write(
        fake_home.join(".gemini/google_accounts.json"),
        r#"{"active":"alice.pro@example.com","old":["bob@example.com"]}"#,
    )
    .unwrap();
    assert_eq!(
        detect_readonly_gemini_cli_active_email(&fake_home).as_deref(),
        Some("alice.pro@example.com")
    );
    let _ = fs::remove_dir_all(&fake_home);
}
