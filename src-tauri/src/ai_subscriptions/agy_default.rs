use super::agy_cli::{
    is_auth_expired_output, is_unknown_usage_subcommand, resolve_agy_bin, run_agy_cmd,
    summarize_msg, AGY_AUTH_EXPIRED_MSG,
};
use super::agy_parser::parse_agy_usage_output;
use super::db::{list_stored_accounts, switch_active_account_in_db, upsert_account_in_db};
use super::db_agy::{
    apply_agy_usage_snapshot_with_mode_in_db, is_default_email_dismissed_in_db,
    mark_agy_authorized_with_mode_warning_in_db, remove_dismissed_default_email_in_db,
};
use super::types::{
    default_primary_label, default_primary_window_hours, default_secondary_label,
    default_secondary_window_hours, GoogleAiAccountInput, ParsedAgyUsageSnapshot,
    MAX_GOOGLE_AI_ACCOUNTS,
};
use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Connection};
use std::path::Path;
use std::time::Duration;

pub const DEFAULT_AGY_FALLBACK_DISMISS_KEY: &str = "__default__";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultAgyProbe {
    pub email: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct DefaultAgyEnrollOutcome {
    pub enrolled_account_id: Option<String>,
    pub synced_snapshot: bool,
    pub detected_email: Option<String>,
}

/// Extracts a clean email token from `agy login --status` output such as
/// `"Signed in as user@example.com (Google OAuth)."`.
pub fn extract_email_from_agy_status(text: &str) -> Option<String> {
    for raw_tok in text.split_whitespace() {
        let tok = raw_tok.trim_matches(|c: char| {
            matches!(c, '.' | ',' | ';' | ':' | '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'')
        });
        if tok.len() < 5 || tok.len() > 120 || tok.chars().any(|c| c.is_control()) {
            continue;
        }
        let Some((local, domain)) = tok.split_once('@') else {
            continue;
        };
        if !local.is_empty()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !domain.contains('@')
        {
            return Some(tok.to_string());
        }
    }
    None
}

/// Read-only probe against the host's default `agy` session (`profile_dir = None`).
pub fn probe_default_agy_login_with_bin(override_bin: Option<&Path>) -> Option<DefaultAgyProbe> {
    let bin = resolve_agy_bin(override_bin).ok()?;
    let out = run_agy_cmd(&bin, &["login", "--status"], None, Duration::from_secs(4)).ok()?;
    if !out.status.success() {
        return None;
    }
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    if is_auth_expired_output(&combined) {
        return None;
    }
    Some(DefaultAgyProbe {
        email: extract_email_from_agy_status(&combined),
    })
}

pub fn probe_default_agy_login() -> Option<DefaultAgyProbe> {
    probe_default_agy_login_with_bin(None)
}

/// Queries live 4-bucket quota directly from the host's default `agy` session (`profile_dir = None`).
pub fn fetch_default_agy_usage_with_bin(
    override_bin: Option<&Path>,
) -> Result<ParsedAgyUsageSnapshot, String> {
    let bin = resolve_agy_bin(override_bin)?;
    let mut out = run_agy_cmd(&bin, &["usage", "--json"], None, Duration::from_secs(18))?;
    if !out.status.success()
        && is_unknown_usage_subcommand(&format!("{}\n{}", out.stdout, out.stderr))
    {
        out = run_agy_cmd(
            &bin,
            &["-p", "/usage", "--output-format", "json"],
            None,
            Duration::from_secs(18),
        )?;
    }
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    if !out.status.success() {
        if is_auth_expired_output(&combined) {
            return Err(AGY_AUTH_EXPIRED_MSG.to_string());
        }
        return Err(format!(
            "本机默认 agy 配额查询失败: {}",
            summarize_msg(&combined)
        ));
    }
    let payload = if out.stdout.trim().is_empty() {
        &combined
    } else {
        &out.stdout
    };
    let mut snap = parse_agy_usage_output(payload).map_err(|err| {
        if is_auth_expired_output(&combined) {
            AGY_AUTH_EXPIRED_MSG.to_string()
        } else {
            err
        }
    })?;
    super::agy_isolated_scan::enrich_snapshot_with_agy_credits(&bin, None, &mut snap);
    Ok(snap)
}

pub fn fetch_default_agy_usage() -> Result<ParsedAgyUsageSnapshot, String> {
    fetch_default_agy_usage_with_bin(None)
}

fn default_tier_pricing(plan_tier: &str) -> (&'static str, f64) {
    match plan_tier.trim().to_ascii_lowercase().as_str() {
        "ultra" => ("ultra", 249.99),
        "plus" => ("plus", 7.99),
        "custom" => ("custom", 0.0),
        _ => ("pro", 19.99),
    }
}

/// Auto-discovers the host's signed-in default `agy` account and enrolls or links it into SQLite
/// without forcing a redundant OAuth flow. Once enrolled, subsequent calls return quickly without
/// re-running `agy usage` unless `force_import` is true or the card has never synced a snapshot.
pub fn auto_enroll_or_sync_default_agy_in_db(
    conn: &Connection,
    override_bin: Option<&Path>,
    force_import: bool,
    today: NaiveDate,
    now_rfc3339: &str,
    now_epoch_secs: i64,
) -> Result<DefaultAgyEnrollOutcome, String> {
    let Some(probe) = probe_default_agy_login_with_bin(override_bin) else {
        if force_import {
            return Err(
                "未检测到本机默认 agy 已登录账号，请先在终端或 Antigravity 完成登录".to_string(),
            );
        }
        return Ok(DefaultAgyEnrollOutcome::default());
    };

    let detected_email = probe.email;
    let dismiss_key = detected_email
        .as_deref()
        .unwrap_or(DEFAULT_AGY_FALLBACK_DISMISS_KEY);
    if force_import {
        remove_dismissed_default_email_in_db(conn, dismiss_key);
        remove_dismissed_default_email_in_db(conn, DEFAULT_AGY_FALLBACK_DISMISS_KEY);
    }

    let accounts = list_stored_accounts(conn)?;

    // 1. Check if an existing account already matches this email (or an unnamed default-mode slot).
    let matched_existing = if let Some(ref email) = detected_email {
        accounts
            .iter()
            .find(|a| !a.email_hint.trim().is_empty() && a.email_hint.trim().eq_ignore_ascii_case(email))
            .or_else(|| {
                accounts
                    .iter()
                    .find(|a| a.agy_profile_mode == "default" && a.email_hint.trim().is_empty())
            })
    } else {
        accounts.iter().find(|a| a.agy_profile_mode == "default")
    };

    if let Some(existing) = matched_existing {
        if let Some(ref email) = detected_email {
            if existing.email_hint.trim().is_empty() {
                let _ = conn.execute(
                    "UPDATE google_ai_subscriptions SET email_hint = ?2 WHERE id = ?1",
                    params![existing.id, email],
                );
            }
        }

        let already_default_bound =
            existing.agy_profile_mode == "default" && existing.agy_profile_enabled;
        let can_upgrade_unbound = !existing.agy_profile_enabled
            && existing.agy_auth_status == "unbound"
            && (force_import || !is_default_email_dismissed_in_db(conn, dismiss_key));

        if already_default_bound || can_upgrade_unbound || force_import {
            let needs_initial_fetch =
                force_import || can_upgrade_unbound || existing.last_agy_synced_at.is_none();
            let mut synced_snapshot = false;
            if needs_initial_fetch {
                match fetch_default_agy_usage_with_bin(override_bin) {
                    Ok(mut snap) => {
                        super::agy_isolated_scan::enrich_default_snapshot_with_local_capacity(conn, &mut snap, now_epoch_secs);
                        apply_agy_usage_snapshot_with_mode_in_db(
                            conn,
                            &existing.id,
                            &snap,
                            "default",
                            now_rfc3339,
                        )?;
                        synced_snapshot = true;
                    }
                    Err(err) => {
                        mark_agy_authorized_with_mode_warning_in_db(
                            conn,
                            &existing.id,
                            "default",
                            &err,
                        )?;
                    }
                }
            }
            if force_import && !existing.is_active_local {
                let _ = switch_active_account_in_db(conn, &existing.id, now_epoch_secs);
            }
            return Ok(DefaultAgyEnrollOutcome {
                enrolled_account_id: can_upgrade_unbound.then(|| existing.id.clone()),
                synced_snapshot,
                detected_email,
            });
        }

        return Ok(DefaultAgyEnrollOutcome {
            enrolled_account_id: None,
            synced_snapshot: false,
            detected_email,
        });
    }

    // 2. Not yet in SQLite: respect user dismissal unless `force_import` was explicitly requested.
    if !force_import
        && (is_default_email_dismissed_in_db(conn, dismiss_key)
            || is_default_email_dismissed_in_db(conn, DEFAULT_AGY_FALLBACK_DISMISS_KEY))
    {
        return Ok(DefaultAgyEnrollOutcome {
            enrolled_account_id: None,
            synced_snapshot: false,
            detected_email,
        });
    }

    if accounts.len() >= MAX_GOOGLE_AI_ACCOUNTS {
        if force_import {
            return Err(format!(
                "当前已达 {} 个 Google AI 订阅账号上限，请先移除闲置档案后再导入",
                MAX_GOOGLE_AI_ACCOUNTS
            ));
        }
        return Ok(DefaultAgyEnrollOutcome {
            enrolled_account_id: None,
            synced_snapshot: false,
            detected_email,
        });
    }

    // 3. Auto-enroll a brand-new card for the host's default `agy` account and pull initial usage.
    let mut snap_res = fetch_default_agy_usage_with_bin(override_bin);
    if let Ok(ref mut snap) = snap_res {
        super::agy_isolated_scan::enrich_default_snapshot_with_local_capacity(conn, snap, now_epoch_secs);
    }
    let detected_tier = snap_res
        .as_ref()
        .ok()
        .and_then(|s| s.normalized_plan_tier.as_deref())
        .unwrap_or("pro");
    let (tier, price) = default_tier_pricing(detected_tier);

    let default_alias_taken = accounts
        .iter()
        .any(|a| a.alias.trim() == "本机默认 Antigravity");
    let alias = if !default_alias_taken {
        "本机默认 Antigravity".to_string()
    } else if let Some(ref email) = detected_email {
        let prefix = email.split('@').next().unwrap_or("默认");
        format!("本机默认 Antigravity ({})", prefix)
    } else {
        format!("本机默认 Antigravity #{}", accounts.len() + 1)
    };

    let default_chrome_taken = accounts
        .iter()
        .any(|a| a.chrome_profile_dir.eq_ignore_ascii_case("Default"));
    let chrome_profile_dir = if default_chrome_taken {
        String::new()
    } else {
        "Default".to_string()
    };

    let id_candidate = if accounts.iter().any(|a| a.id == "zhm_local_default") {
        None
    } else {
        Some("zhm_local_default".to_string())
    };
    let start_of_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);

    let created_id = upsert_account_in_db(
        conn,
        GoogleAiAccountInput {
            id: id_candidate,
            alias,
            email_hint: detected_email.clone().unwrap_or_default(),
            plan_tier: tier.to_string(),
            billing_cycle: "monthly".to_string(),
            cycle_price_usd: price,
            subscribed_at: start_of_month.format("%Y-%m-%d").to_string(),
            renews_at: String::new(),
            auto_renew: true,
            primary_label: default_primary_label(),
            primary_window_hours: default_primary_window_hours(),
            secondary_label: default_secondary_label(),
            secondary_window_hours: default_secondary_window_hours(),
            credits_total: snap_res
                .as_ref()
                .ok()
                .and_then(|s| s.credits_total),
            chrome_profile_dir,
            notes: "自动发现并直连本机默认 agy 登录会话".to_string(),
            is_active_local: Some(true),
        },
        today,
        now_epoch_secs,
    )?;

    let synced_snapshot = match snap_res {
        Ok(snap) => {
            apply_agy_usage_snapshot_with_mode_in_db(
                conn,
                &created_id,
                &snap,
                "default",
                now_rfc3339,
            )?;
            true
        }
        Err(err) => {
            mark_agy_authorized_with_mode_warning_in_db(conn, &created_id, "default", &err)?;
            false
        }
    };

    Ok(DefaultAgyEnrollOutcome {
        enrolled_account_id: Some(created_id),
        synced_snapshot,
        detected_email,
    })
}

/// Explicitly binds an existing card to the host's default `agy` session and syncs live quota.
pub fn bind_existing_account_to_default_agy_in_db(
    conn: &Connection,
    account_id: &str,
    override_bin: Option<&Path>,
    now_rfc3339: &str,
    now_epoch_secs: i64,
) -> Result<Option<String>, String> {
    let aid = account_id.trim();
    let accounts = list_stored_accounts(conn)?;
    let Some(target) = accounts.iter().find(|a| a.id == aid) else {
        return Err("指定的 Google AI 订阅账号不存在".to_string());
    };
    let Some(probe) = probe_default_agy_login_with_bin(override_bin) else {
        return Err("未检测到本机默认 agy 登录态，请先在终端执行 agy login 登录".to_string());
    };

    if let Some(ref email) = probe.email {
        remove_dismissed_default_email_in_db(conn, email);
        if target.email_hint.trim().is_empty() {
            let _ = conn.execute(
                "UPDATE google_ai_subscriptions SET email_hint = ?2 WHERE id = ?1",
                params![aid, email],
            );
        }
    }
    remove_dismissed_default_email_in_db(conn, DEFAULT_AGY_FALLBACK_DISMISS_KEY);

    match fetch_default_agy_usage_with_bin(override_bin) {
        Ok(mut snap) => {
            super::agy_isolated_scan::enrich_default_snapshot_with_local_capacity(conn, &mut snap, now_epoch_secs);
            apply_agy_usage_snapshot_with_mode_in_db(conn, aid, &snap, "default", now_rfc3339)?;
        }
        Err(err) => {
            mark_agy_authorized_with_mode_warning_in_db(conn, aid, "default", &err)?;
        }
    }
    if !target.is_active_local {
        let _ = switch_active_account_in_db(conn, aid, now_epoch_secs);
    }
    Ok(probe.email)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_subscriptions::db::{delete_account_in_db, ensure_tables, list_stored_accounts};
    use std::fs;

    #[test]
    fn parses_clean_email_from_agy_login_status_line() {
        assert_eq!(
            extract_email_from_agy_status("Signed in as dev.owner@example.com (Google OAuth)."),
            Some("dev.owner@example.com".to_string())
        );
        assert_eq!(
            extract_email_from_agy_status("Account: <dev.team+pro@company.co.jp>; status=ok"),
            Some("dev.team+pro@company.co.jp".to_string())
        );
        assert_eq!(extract_email_from_agy_status("Not logged in."), None);
    }

    #[cfg(unix)]
    #[test]
    fn auto_enrolls_host_default_agy_protects_logout_and_respects_dismissal() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = std::env::temp_dir().join(format!(
            "zhihui_matrix_default_agy_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let logout_touched = tmp.join("global_logout_called");
        let script = tmp.join("mock-default-agy");
        let body = format!(
            "#!/bin/sh\nif [ -n \"$AGY_GEMINI_DIR\" ]; then exit 3; fi\ncase \"$1\" in\n  --version) echo \"agy 1.6.3\"; exit 0 ;;\n  login) [ \"$2\" = \"--status\" ] && echo \"Signed in as host.owner@example.com (Google OAuth).\" && exit 0 ;;\n  logout) touch \"{}\"; exit 0 ;;\n  usage)\n    echo '{{\"plan\":\"Google AI Pro\",\"command\":{{\"data\":{{\"groups\":[{{\"name\":\"Gemini Models\",\"buckets\":[{{\"id\":\"gemini-weekly\",\"name\":\"Weekly Limit Remaining\",\"window\":\"weekly\",\"remaining_fraction\":0.88,\"reset_time\":\"2026-12-30T00:00:00Z\"}},{{\"id\":\"gemini-5h\",\"name\":\"Five Hour Limit Remaining\",\"window\":\"5h\",\"remaining_fraction\":0.76,\"reset_time\":\"2026-12-25T05:00:00Z\"}}]}},{{\"name\":\"Claude and GPT models\",\"buckets\":[{{\"id\":\"3p-weekly\",\"name\":\"Weekly Limit Remaining\",\"window\":\"weekly\",\"remaining_fraction\":0.64,\"reset_time\":\"2026-12-29T00:00:00Z\"}},{{\"id\":\"3p-5h\",\"name\":\"Five Hour Limit Remaining\",\"window\":\"5h\",\"remaining_fraction\":1.0}}]}}]}}}}}}'\n    exit 0 ;;\nesac\nexit 1\n",
            logout_touched.display()
        );
        fs::write(&script, body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let conn = Connection::open_in_memory().unwrap();
        ensure_tables(&conn).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let now_iso = "2026-12-25T00:10:00Z";
        let now_ts = 1_798_157_400;

        let first = auto_enroll_or_sync_default_agy_in_db(
            &conn, Some(&script), false, today, now_iso, now_ts,
        )
        .unwrap();
        assert_eq!(first.enrolled_account_id.as_deref(), Some("zhm_local_default"));
        assert!(first.synced_snapshot);
        assert_eq!(first.detected_email.as_deref(), Some("host.owner@example.com"));

        let stored = list_stored_accounts(&conn).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].alias, "本机默认 Antigravity");
        assert_eq!(stored[0].email_hint, "host.owner@example.com");
        assert_eq!(stored[0].agy_profile_mode, "default");
        assert_eq!(stored[0].agy_auth_status, "authorized");
        assert!(stored[0].is_active_local);
        assert_eq!(stored[0].primary_remaining_pct, Some(76.0));
        assert_eq!(stored[0].secondary_remaining_pct, Some(64.0));

        let second = auto_enroll_or_sync_default_agy_in_db(
            &conn, Some(&script), false, today, now_iso, now_ts + 10,
        )
        .unwrap();
        assert!(second.enrolled_account_id.is_none());
        assert_eq!(list_stored_accounts(&conn).unwrap().len(), 1);

        delete_account_in_db(&conn, "zhm_local_default").unwrap();
        assert!(!logout_touched.exists(), "deleting default-mode card must never invoke global agy logout");
        assert!(list_stored_accounts(&conn).unwrap().is_empty());

        let after_dismiss = auto_enroll_or_sync_default_agy_in_db(
            &conn, Some(&script), false, today, now_iso, now_ts + 20,
        )
        .unwrap();
        assert!(after_dismiss.enrolled_account_id.is_none());
        assert!(list_stored_accounts(&conn).unwrap().is_empty());

        let forced = auto_enroll_or_sync_default_agy_in_db(
            &conn, Some(&script), true, today, now_iso, now_ts + 30,
        )
        .unwrap();
        assert_eq!(forced.enrolled_account_id.as_deref(), Some("zhm_local_default"));
        assert_eq!(list_stored_accounts(&conn).unwrap().len(), 1);

        let _ = fs::remove_dir_all(&tmp);
    }
}
