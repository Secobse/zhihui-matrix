pub use super::sync_runner::tick_scheduled_google_ai_sync;

use super::sync_runner::{
    agy_sync_mutex, execute_google_ai_sync_unlocked, mode_meta, read_current_overview,
};
use super::{
    agy_cli::*, agy_default::*, agy_isolated_scan::*, db::*, db_agy::*, refresh::*,
    telemetry::open_google_ai_portal_safe, types::*,
};
use crate::google_usage_probe as usage_tracker;
use chrono::{Local, Utc};
use rusqlite::{params, Connection};
use std::sync::TryLockError;
use tauri::{AppHandle, Emitter};

async fn run_blocking<T, F>(label: &'static str, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("{}失败: {}", label, e))?
}

async fn mutate_db_and_overview<F>(
    label: &'static str,
    summary: Option<&'static str>,
    f: F,
) -> Result<GoogleAiOverviewResponse, String>
where
    F: FnOnce(&Connection) -> Result<(), String> + Send + 'static,
{
    run_blocking(label, move || {
        let conn = usage_tracker::open_db_at(&usage_tracker::usage_db_path())?;
        f(&conn)?;
        drop(conn);
        read_current_overview(mode_meta(None, summary.map(str::to_string)))
    })
    .await
}

fn finalize_agy_login_sync(
    app: &AppHandle,
    conn: Connection,
    aid: &str,
    summary_msg: &str,
) -> Result<GoogleAiOverviewResponse, String> {
    let synced = match fetch_agy_account_usage(aid) {
        Ok(snap) => {
            apply_agy_usage_snapshot_in_db(&conn, aid, &snap, &Utc::now().to_rfc3339())?;
            1
        }
        Err(err) => {
            mark_agy_authorized_with_warning_in_db(&conn, aid, &err)?;
            0
        }
    };
    drop(conn);
    let mut meta = mode_meta(Some("manual"), Some(summary_msg.to_string()));
    meta.last_synced_count = synced;
    let overview = read_current_overview(meta)?;
    let _ = app.emit("google-ai-overview-updated", true);
    Ok(overview)
}

#[tauri::command]
pub async fn get_google_ai_overview() -> Result<GoogleAiOverviewResponse, String> {
    run_blocking("读取 Google AI 订阅总览", || {
        read_current_overview(OverviewMetaContext::default())
    })
    .await
}

pub fn trigger_manual_google_ai_sync_blocking(app: &AppHandle) -> Result<String, String> {
    let _guard = agy_sync_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let (ov, _) = execute_google_ai_sync_unlocked(app, "manual", None)?;
    let _ = app.emit("google-ai-overview-updated", true);
    Ok(ov.refresh_summary.unwrap_or_else(|| "已同步 Google AI 订阅实时配额".to_string()))
}

#[tauri::command]
pub async fn sync_google_ai_quotas(
    app: AppHandle,
    mode: String,
    account_id: Option<String>,
) -> Result<GoogleAiOverviewResponse, String> {
    let norm_mode = mode.trim().to_ascii_lowercase();
    if !VALID_SYNC_MODES.contains(&norm_mode.as_str()) {
        return Err(format!("不支持的 Google AI 同步模式: {}", mode));
    }
    run_blocking("同步 Google AI 订阅额度", move || {
        let target_id = account_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if norm_mode != "manual" {
            let guard = match agy_sync_mutex().try_lock() {
                Ok(g) => g,
                Err(TryLockError::WouldBlock) => {
                    return read_current_overview(mode_meta(
                        Some(&norm_mode),
                        Some("同步核对进行中，已返回最新状态".into()),
                    ));
                }
                Err(TryLockError::Poisoned(e)) => e.into_inner(),
            };
            let (ov, _) = execute_google_ai_sync_unlocked(&app, &norm_mode, target_id)?;
            drop(guard);
            Ok(ov)
        } else {
            let guard = agy_sync_mutex().lock().unwrap_or_else(|e| e.into_inner());
            let (ov, _) = execute_google_ai_sync_unlocked(&app, "manual", target_id)?;
            drop(guard);
            Ok(ov)
        }
    })
    .await
}

#[tauri::command]
pub async fn refresh_google_ai_quotas_manual(
    app: AppHandle,
    account_id: Option<String>,
) -> Result<GoogleAiOverviewResponse, String> {
    sync_google_ai_quotas(app, "manual".to_string(), account_id).await
}

#[tauri::command]
pub async fn get_google_ai_agy_cli_status() -> Result<GoogleAiAgyCliStatus, String> {
    run_blocking("检测本地 agy CLI 状态", || Ok(detect_agy_cli_status())).await
}

#[tauri::command]
pub async fn save_google_ai_sync_settings(
    settings: GoogleAiSyncSettings,
) -> Result<GoogleAiOverviewResponse, String> {
    mutate_db_and_overview("保存 Google AI 同步配置", None, move |conn| {
        save_sync_settings_in_db(conn, &settings).map(|_| ())
    })
    .await
}

#[tauri::command]
pub async fn start_google_ai_agy_login(
    app: AppHandle,
    account_id: String,
    mode: String,
    open_chrome_profile: bool,
) -> Result<GoogleAiAgyLoginStartResult, String> {
    run_blocking("启动 agy 账号授权", move || {
        let aid = account_id.trim();
        let norm_mode = mode.trim().to_ascii_lowercase();
        let conn = usage_tracker::open_db_at(&usage_tracker::usage_db_path())?;
        let Some(acc) = list_stored_accounts(&conn)?.into_iter().find(|a| a.id == aid) else {
            return Err("指定的 Google AI 订阅账号不存在".to_string());
        };
        match norm_mode.as_str() {
            "browser" => {
                run_agy_browser_login_blocking(aid)?;
                let overview = finalize_agy_login_sync(
                    &app,
                    conn,
                    aid,
                    "已完成 agy 浏览器授权并同步实时额度",
                )?;
                Ok(GoogleAiAgyLoginStartResult {
                    session_id: None,
                    mode: "browser".into(),
                    auth_url: None,
                    opened_chrome_profile: None,
                    completed: true,
                    message: "已完成默认浏览器授权并同步额度".into(),
                    overview: Some(overview),
                })
            }
            "no_browser" => {
                let s = start_agy_no_browser_login(aid, &acc.chrome_profile_dir, open_chrome_profile)?;
                set_agy_auth_pending_in_db(&conn, aid)?;
                Ok(GoogleAiAgyLoginStartResult {
                    session_id: Some(s.session_id),
                    mode: "no_browser".into(),
                    auth_url: Some(s.auth_url),
                    opened_chrome_profile: s.opened_chrome_profile,
                    completed: false,
                    message: "请在浏览器完成授权并粘贴返回的授权码".into(),
                    overview: None,
                })
            }
            _ => Err(format!("不支持的 agy 授权模式: {}", mode)),
        }
    })
    .await
}

#[tauri::command]
pub async fn submit_google_ai_agy_login_code(
    app: AppHandle,
    account_id: String,
    session_id: String,
    code: String,
) -> Result<GoogleAiOverviewResponse, String> {
    run_blocking("提交 agy 授权码", move || {
        let aid = account_id.trim();
        submit_agy_no_browser_code(aid, session_id.trim(), code.trim())?;
        let conn = usage_tracker::open_db_at(&usage_tracker::usage_db_path())?;
        finalize_agy_login_sync(&app, conn, aid, "已完成 agy 免切号授权绑定")
    })
    .await
}

#[tauri::command]
pub async fn cancel_google_ai_agy_login(session_id: String) -> Result<(), String> {
    run_blocking("取消 agy 授权会话", move || {
        let res = cancel_agy_login_session(session_id.trim());
        if let Ok(conn) = usage_tracker::open_db_at(&usage_tracker::usage_db_path()) {
            reset_pending_agy_auth_in_db(&conn);
        }
        res
    })
    .await
}

#[tauri::command]
pub async fn unlink_google_ai_agy_profile(
    account_id: String,
) -> Result<GoogleAiOverviewResponse, String> {
    mutate_db_and_overview("解除 agy 账号绑定", Some("已解除本地 agy 授权绑定"), move |conn| {
        let aid = account_id.trim();
        let meta: Option<(String, String)> = conn
            .query_row(
                "SELECT COALESCE(agy_profile_mode, 'isolated'), COALESCE(email_hint, '')
                 FROM google_ai_subscriptions WHERE id = ?1",
                params![aid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        if let Some((mode, email)) = meta {
            if mode == "default" {
                let key = if email.trim().is_empty() {
                    DEFAULT_AGY_FALLBACK_DISMISS_KEY
                } else {
                    email.trim()
                };
                add_dismissed_default_email_in_db(conn, key);
            } else if is_managed_internal_profile_id(aid) {
                let _ = logout_and_remove_agy_profile(aid);
            } else {
                add_dismissed_default_email_in_db(conn, &isolated_profile_dismiss_key(aid));
            }
        }
        unlink_agy_profile_in_db(conn, aid)
    })
    .await
}

#[tauri::command]
pub async fn bind_google_ai_default_agy(
    app: AppHandle,
    account_id: Option<String>,
) -> Result<GoogleAiOverviewResponse, String> {
    run_blocking("关联本机默认 agy 账号", move || {
        let guard = agy_sync_mutex().lock().unwrap_or_else(|e| e.into_inner());
        let conn = usage_tracker::open_db_at(&usage_tracker::usage_db_path())?;
        ensure_tables(&conn)?;
        let now_utc = Utc::now();
        let now_iso = now_utc.to_rfc3339();
        let target_id = account_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if let Some(aid) = target_id {
            bind_existing_account_to_default_agy_in_db(&conn, aid, None, &now_iso, now_utc.timestamp())?;
        } else {
            auto_enroll_or_sync_default_agy_in_db(
                &conn,
                None,
                true,
                Local::now().date_naive(),
                &now_iso,
                now_utc.timestamp(),
            )?;
        }
        drop(conn);
        drop(guard);
        let mut meta = mode_meta(
            Some("manual"),
            Some("已直连绑定本机默认 agy 登录账号并同步实时额度".into()),
        );
        meta.last_synced_count = 1;
        let overview = read_current_overview(meta)?;
        let _ = app.emit("google-ai-overview-updated", true);
        Ok(overview)
    })
    .await
}

#[tauri::command]
pub async fn save_google_ai_account(
    input: GoogleAiAccountInput,
) -> Result<GoogleAiOverviewResponse, String> {
    mutate_db_and_overview("保存 Google AI 订阅账号", None, move |conn| {
        upsert_account_in_db(conn, input, Local::now().date_naive(), Utc::now().timestamp())
            .map(|_| ())
    })
    .await
}

#[tauri::command]
pub async fn calibrate_google_ai_quota(
    input: GoogleAiQuotaCalibrateInput,
) -> Result<GoogleAiOverviewResponse, String> {
    mutate_db_and_overview("校准 Google AI 额度", None, move |conn| {
        let now_utc = Utc::now();
        calibrate_quota_in_db(conn, input, &now_utc.to_rfc3339(), now_utc.timestamp())
    })
    .await
}

#[tauri::command]
pub async fn set_active_google_ai_account(
    account_id: String,
) -> Result<GoogleAiOverviewResponse, String> {
    mutate_db_and_overview("切换当前活跃 Google AI 账号", None, move |conn| {
        switch_active_account_in_db(conn, account_id.trim(), Utc::now().timestamp())
    })
    .await
}

#[tauri::command]
pub async fn delete_google_ai_account(
    account_id: String,
) -> Result<GoogleAiOverviewResponse, String> {
    mutate_db_and_overview("删除 Google AI 订阅账号", None, move |conn| {
        delete_account_in_db(conn, account_id.trim())
    })
    .await
}

#[tauri::command]
pub async fn bootstrap_default_google_ai_accounts(
    count: Option<usize>,
) -> Result<GoogleAiOverviewResponse, String> {
    mutate_db_and_overview("初始化默认 Google AI 账号档案", None, move |conn| {
        bootstrap_default_accounts_in_db(conn, count.unwrap_or(4), Utc::now().timestamp())
            .map(|_| ())
    })
    .await
}

#[tauri::command]
pub fn open_google_ai_portal(target: String, chrome_profile_dir: String) -> Result<(), String> {
    open_google_ai_portal_safe(&target, &chrome_profile_dir)
}
