use super::agy_cli::{
    agy_profiles_root_dir_with_override, fetch_agy_account_usage_with_bin, is_auth_expired_output,
    resolve_agy_bin, run_agy_cmd, sanitize_agy_account_id,
};
use super::agy_default::extract_email_from_agy_status;
use super::agy_parser::apply_credits_command_output;
use super::db::{list_stored_accounts, upsert_account_in_db};
use super::db_agy::{
    apply_agy_usage_snapshot_with_mode_in_db, is_default_email_dismissed_in_db,
    mark_agy_authorized_with_mode_warning_in_db,
};
use super::refresh::parse_rfc3339_epoch;
use super::telemetry::parse_timestamp_to_epoch_secs;
use super::types::{
    default_primary_label, default_primary_window_hours, default_secondary_label,
    default_secondary_window_hours, GoogleAiAccountInput, ParsedAgyUsageSnapshot,
    MAX_GOOGLE_AI_ACCOUNTS,
};
use chrono::{Datelike, NaiveDate};
use rusqlite::Connection;
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Queries `agy -p "/credits" --output-format json` best-effort to populate real `remaining_credits`
/// and detect top-tier `Google AI Ultra` accounts (4-pool accounts with no `g1-upgrade` URI).
pub(super) fn enrich_snapshot_with_agy_credits(
    bin: &Path,
    profile_dir: Option<&Path>,
    snap: &mut ParsedAgyUsageSnapshot,
) {
    let is_single_starter =
        snap.buckets.len() == 1 && snap.normalized_plan_tier.as_deref() == Some("custom");
    if is_single_starter || (snap.credits_remaining.is_some() && snap.normalized_plan_tier.is_some())
    {
        return;
    }
    let args = &["--no-server", "-p", "/credits", "--output-format", "json"];
    if let Ok(out) = run_agy_cmd(bin, args, profile_dir, Duration::from_secs(10)) {
        if out.status.success() {
            let payload = if out.stdout.trim().is_empty() {
                format!("{}\n{}", out.stdout, out.stderr)
            } else {
                out.stdout
            };
            apply_credits_command_output(&payload, snap);
        }
    }
}

/// Infers `Google AI Ultra` (5x Pro baseline quota) for the host's active `default` `agy` account
/// when `agy -p "/credits"` still includes the generic `g1-upgrade` purchase link (`remaining_credits == 0`).
/// Compares local `antigravity` API-equivalent spend inside each active bucket window against `2.5x Pro`
/// midpoint ceilings (`3p-5h >= $8`, `3p-7d >= $55`, `gemini-5h >= $25`, `gemini-7d >= $180`).
pub(super) fn enrich_default_snapshot_with_local_capacity(
    conn: &Connection,
    snap: &mut ParsedAgyUsageSnapshot,
    now_epoch_secs: i64,
) {
    let multi_paid = snap.buckets.len() >= 2 && snap.buckets.iter().any(|b| b.window == "5h");
    if !multi_paid || snap.normalized_plan_tier.is_some() {
        return;
    }
    let min_date = chrono::DateTime::from_timestamp(now_epoch_secs - 8 * 86_400, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string());
    let Ok(mut stmt) = conn.prepare(
        "SELECT provider, date, timestamp, cost_usd
         FROM usage_events
         WHERE date >= ?1 AND agent = 'antigravity' AND cost_usd > 0",
    ) else {
        return;
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![min_date], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, f64>(3)?,
        ))
    }) else {
        return;
    };
    let events: Vec<(bool, i64, f64)> = rows
        .flatten()
        .filter_map(|(prov, d, ts, cost)| {
            let ep = parse_timestamp_to_epoch_secs(&ts, &d)?;
            let is_gemini = prov.eq_ignore_ascii_case("Google");
            Some((is_gemini, ep, cost))
        })
        .collect();
    if events.is_empty() {
        return;
    }

    for b in &snap.buckets {
        let used_frac = ((100.0 - b.remaining_pct) / 100.0).clamp(0.0, 1.0);
        if used_frac < 0.10 {
            continue;
        }
        let (win_secs, is_gemini, ultra_midpoint_usd) = match (
            b.label.to_ascii_lowercase().contains("gemini"),
            b.window.as_str(),
        ) {
            (true, "5h") => (5 * 3600i64, true, 25.0),
            (true, "7d") => (7 * 86_400, true, 180.0),
            (false, "5h") => (5 * 3600, false, 8.0),
            (false, "7d") => (7 * 86_400, false, 55.0),
            _ => continue,
        };
        let win_start = parse_rfc3339_epoch(b.resets_at.as_deref())
            .filter(|rt| *rt > now_epoch_secs)
            .map(|rt| rt - win_secs)
            .unwrap_or(now_epoch_secs - win_secs);
        let spent_usd: f64 = events
            .iter()
            .filter(|(gem, ep, _)| *gem == is_gemini && *ep >= win_start && *ep <= now_epoch_secs + 60)
            .map(|(_, _, c)| *c)
            .sum();
        if spent_usd / used_frac >= ultra_midpoint_usd {
            snap.normalized_plan_tier = Some("ultra".to_string());
            snap.detected_plan_label = Some("Google AI Ultra".to_string());
            return;
        }
    }
}

/// Returns `true` only for 智绘矩阵-generated internal account IDs (`zhm_*`).
/// External profile directories return `false` so removing their card never destroys disk credentials.
pub fn is_managed_internal_profile_id(account_id: &str) -> bool {
    account_id.trim().starts_with("zhm_")
}

pub fn isolated_profile_dismiss_key(profile_id: &str) -> String {
    format!("profile:{}", profile_id.trim().to_ascii_lowercase())
}

fn has_agy_credentials_footprint(dir: &Path) -> bool {
    dir.join(".gemini").is_dir()
        || dir.join("antigravity-cli").is_dir()
        || dir.join(".ready").is_file()
}

fn build_alias_for_external_profile(profile_id: &str) -> String {
    let low = profile_id.to_ascii_lowercase();
    if low.starts_with("bak") || low.starts_with("backup") {
        format!("备用账号 ({})", profile_id)
    } else {
        format!("隔离环境 ({})", profile_id)
    }
}

fn derive_tier_and_pricing(
    snap: Option<&ParsedAgyUsageSnapshot>,
) -> (&'static str, &'static str, f64, String, u32) {
    let single_weekly = snap
        .map(|s| s.buckets.len() == 1 && s.buckets[0].window == "7d" && s.secondary_remaining_pct.is_none())
        .unwrap_or(false);
    let (p_label, p_hours) = if single_weekly {
        ("Gemini 周度总池 (7d 窗口)".to_string(), 168)
    } else {
        (default_primary_label(), default_primary_window_hours())
    };
    let tier_hint = snap
        .and_then(|s| s.normalized_plan_tier.as_deref())
        .unwrap_or(if single_weekly { "custom" } else { "pro" });
    match tier_hint {
        "ultra" => ("ultra", "monthly", 249.99, p_label, p_hours),
        "plus" => ("plus", "monthly", 7.99, p_label, p_hours),
        "custom" => ("custom", "trial", 0.0, p_label, p_hours),
        _ => ("pro", "monthly", 19.99, p_label, p_hours),
    }
}

/// Scans `~/.zhihui-matrix/agy-profiles/*` for pre-authenticated isolated `agy` directories
/// (such as `bak1`, `bak2`, `bak3`) and auto-enrolls any newly discovered profiles into SQLite.
/// Fast-paths in <0.1ms with zero subprocess spawns when all existing directories are already tracked.
pub fn auto_discover_isolated_agy_profiles_in_db(
    conn: &Connection,
    override_bin: Option<&Path>,
    override_profiles_root: Option<&Path>,
    today: NaiveDate,
    now_rfc3339: &str,
    now_epoch_secs: i64,
) -> Result<usize, String> {
    let Ok(primary_root) = agy_profiles_root_dir_with_override(override_profiles_root) else {
        return Ok(0);
    };
    let mut scan_roots = vec![primary_root];
    if override_profiles_root.is_none() {
        if let Some(ext_root) = crate::app_paths::readonly_legacy_pulsedeck_dir().map(|d| d.join("agy-profiles")) {
            if ext_root.is_dir() && !scan_roots.contains(&ext_root) {
                scan_roots.push(ext_root);
            }
        }
    }

    let accounts = list_stored_accounts(conn)?;
    if accounts.len() >= MAX_GOOGLE_AI_ACCOUNTS {
        return Ok(0);
    }

    let mut candidate_dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
    for root in &scan_roots {
        let Ok(entries) = fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() || !meta.is_dir() { continue; }
            let Some(raw_name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            if raw_name.starts_with('.') { continue; }
            let Ok(profile_id) = sanitize_agy_account_id(raw_name) else { continue };
            if accounts.iter().any(|a| a.id == profile_id) || candidate_dirs.iter().any(|(id, _)| id == &profile_id) {
                continue;
            }
            if is_default_email_dismissed_in_db(conn, &isolated_profile_dismiss_key(&profile_id)) {
                continue;
            }
            if !has_agy_credentials_footprint(&path) { continue; }
            candidate_dirs.push((profile_id, path));
        }
    }

    if candidate_dirs.is_empty() {
        return Ok(0);
    }
    let Ok(bin) = resolve_agy_bin(override_bin) else {
        return Ok(0);
    };
    candidate_dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut enrolled = 0usize;
    let start_of_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);

    for (profile_id, dir_path) in candidate_dirs {
        if accounts.len() + enrolled >= MAX_GOOGLE_AI_ACCOUNTS {
            break;
        }
        let Ok(status_out) = run_agy_cmd(
            &bin,
            &["login", "--status"],
            Some(&dir_path),
            Duration::from_secs(5),
        ) else {
            continue;
        };
        if !status_out.status.success() {
            continue;
        }
        let combined = format!("{}\n{}", status_out.stdout, status_out.stderr);
        if is_auth_expired_output(&combined) {
            continue;
        }
        let email = extract_email_from_agy_status(&combined);
        if let Some(ref em) = email {
            let dup_isolated = accounts.iter().any(|a| {
                a.agy_profile_mode == "isolated"
                    && a.agy_profile_enabled
                    && a.email_hint.trim().eq_ignore_ascii_case(em)
            });
            if dup_isolated {
                continue;
            }
        }

        let snap_res = fetch_agy_account_usage_with_bin(
            &profile_id,
            Some(&bin),
            override_profiles_root,
        );
        let (tier, cycle, price, p_label, p_hours) =
            derive_tier_and_pricing(snap_res.as_ref().ok());

        let has_any_active = accounts.iter().any(|a| a.is_active_local) || enrolled > 0;
        let created_id = upsert_account_in_db(
            conn,
            GoogleAiAccountInput {
                id: Some(profile_id.clone()),
                alias: build_alias_for_external_profile(&profile_id),
                email_hint: email.unwrap_or_default(),
                plan_tier: tier.to_string(),
                billing_cycle: cycle.to_string(),
                cycle_price_usd: price,
                subscribed_at: start_of_month.format("%Y-%m-%d").to_string(),
                renews_at: String::new(),
                auto_renew: cycle != "trial",
                primary_label: p_label,
                primary_window_hours: p_hours,
                secondary_label: default_secondary_label(),
                secondary_window_hours: default_secondary_window_hours(),
                credits_total: snap_res.as_ref().ok().and_then(|s| s.credits_total),
                chrome_profile_dir: String::new(),
                notes: String::new(),
                is_active_local: Some(!has_any_active),
            },
            today,
            now_epoch_secs,
        )?;

        match snap_res {
            Ok(snap) => {
                apply_agy_usage_snapshot_with_mode_in_db(
                    conn,
                    &created_id,
                    &snap,
                    "isolated",
                    now_rfc3339,
                )?;
            }
            Err(err) => {
                mark_agy_authorized_with_mode_warning_in_db(
                    conn,
                    &created_id,
                    "isolated",
                    &err,
                )?;
            }
        }
        enrolled += 1;
    }

    Ok(enrolled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_subscriptions::agy_parser::parse_agy_usage_output;
    use crate::ai_subscriptions::db::{delete_account_in_db, ensure_tables};

    #[test]
    fn infers_ultra_when_credits_command_has_no_g1_upgrade_uri() {
        let usage_raw = r#"{"command":{"data":{"groups":[
            {"name":"Gemini Models","buckets":[
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.96,"reset_time":"2026-12-25T05:00:00Z"},
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.98,"reset_time":"2026-12-27T02:13:32Z"}
            ]},
            {"name":"Claude and GPT models","buckets":[
                {"id":"3p-weekly","window":"weekly","remaining_fraction":0.252,"reset_time":"2026-12-28T08:25:45Z"},
                {"id":"3p-5h","window":"5h","remaining_fraction":1.0}
            ]}
        ]}}}"#;
        let mut ultra_snap = parse_agy_usage_output(usage_raw).unwrap();
        assert!(ultra_snap.normalized_plan_tier.is_none());
        apply_credits_command_output(
            r#"{"status":"SUCCESS","command":{"name":"credits","data":{"remaining_credits":0}}}"#,
            &mut ultra_snap,
        );
        assert_eq!(ultra_snap.credits_remaining, Some(0));
        assert_eq!(ultra_snap.normalized_plan_tier.as_deref(), Some("ultra"));
        assert_eq!(ultra_snap.detected_plan_label.as_deref(), Some("Google AI Ultra"));

        let mut upgradable_snap = parse_agy_usage_output(usage_raw).unwrap();
        apply_credits_command_output(
            r#"{"status":"SUCCESS","command":{"name":"credits","data":{"remaining_credits":350,"upgrade_uri":"https://antigravity.google/g1-upgrade"}}}"#,
            &mut upgradable_snap,
        );
        assert_eq!(upgradable_snap.credits_remaining, Some(350));
        assert!(upgradable_snap.normalized_plan_tier.is_none());

        // Even when `upgrade_uri` is returned (e.g. 0 overage credits on 5x Pro Ultra),
        // >1000 remaining credits OR 5x local window spend deterministically promotes to Ultra.
        let mut high_credit_snap = parse_agy_usage_output(usage_raw).unwrap();
        apply_credits_command_output(
            r#"{"status":"SUCCESS","command":{"name":"credits","data":{"remaining_credits":12500,"upgrade_uri":"https://antigravity.google/g1-upgrade"}}}"#,
            &mut high_credit_snap,
        );
        assert_eq!(high_credit_snap.normalized_plan_tier.as_deref(), Some("ultra"));

        let conn = crate::google_usage_probe::open_db_at(
            &std::env::temp_dir().join(format!("zhihui_matrix_ultra_cap_{}.db", std::process::id())),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO usage_events (
                event_key, agent, provider, model, project, date, timestamp,
                request_count, input_tokens, output_tokens, cache_read_tokens,
                cache_write_tokens, reasoning_tokens, total_tokens, cost_usd, cost_known, source_file
             ) VALUES ('u_5x_1', 'antigravity', 'Anthropic', 'claude-opus-5-5-medium', 'zhihui-matrix',
                       '2026-12-25', '2026-12-25T05:00:00Z', 18, 10000000, 0, 0, 0, 0, 10000000, 68.75, 1, 'local')",
            [],
        )
        .unwrap();
        enrich_default_snapshot_with_local_capacity(&conn, &mut upgradable_snap, 1_798_177_200);
        assert_eq!(upgradable_snap.normalized_plan_tier.as_deref(), Some("ultra"));
        assert_eq!(upgradable_snap.detected_plan_label.as_deref(), Some("Google AI Ultra"));
    }

    #[cfg(unix)]
    #[test]
    fn discovers_external_isolated_profiles_and_never_deletes_disk_dir_on_card_removal() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = std::env::temp_dir().join(format!(
            "zhihui_matrix_iso_scan_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp);
        let profiles = tmp.join("agy-profiles");
        fs::create_dir_all(profiles.join("bak1/.gemini/antigravity-cli")).unwrap();
        fs::create_dir_all(profiles.join("bak2/.gemini/antigravity-cli")).unwrap();
        let script = tmp.join("mock-iso-agy");
        let body = concat!(
            "#!/bin/sh\n",
            "BASE=$(basename \"$HOME\")\n",
            "if [ \"$1\" = \"login\" ] && [ \"$2\" = \"--status\" ]; then\n",
            "  [ \"$BASE\" = \"bak1\" ] && echo \"Signed in as ultra.bak1@example.com (Google OAuth).\" && exit 0\n",
            "  [ \"$BASE\" = \"bak2\" ] && echo \"Signed in as starter.bak2@example.com (Google OAuth).\" && exit 0\n",
            "  exit 1\n",
            "fi\n",
            "if [ \"$1\" = \"--no-server\" ] && [ \"$2\" = \"usage\" ]; then\n",
            "  if [ \"$BASE\" = \"bak1\" ]; then\n",
            "    echo '{\"plan\":\"Google AI Ultra\",\"command\":{\"data\":{\"groups\":[{\"name\":\"Gemini Models\",\"buckets\":[{\"id\":\"gemini-5h\",\"window\":\"5h\",\"remaining_fraction\":0.76,\"reset_time\":\"2026-12-25T05:00:00Z\"},{\"id\":\"gemini-weekly\",\"window\":\"weekly\",\"remaining_fraction\":0.034,\"reset_time\":\"2026-12-28T01:00:00Z\"}]}]}}}'\n",
            "    exit 0\n",
            "  fi\n",
            "  if [ \"$BASE\" = \"bak2\" ]; then\n",
            "    echo '{\"command\":{\"data\":{\"groups\":[{\"name\":\"Gemini Models\",\"description\":\"Models within this group: Gemini Helium, Gemini Hydrogen\",\"buckets\":[{\"id\":\"gemini-weekly\",\"window\":\"weekly\",\"remaining_fraction\":0.973,\"reset_time\":\"2026-12-31T05:20:44Z\"}]}]}}}'\n",
            "    exit 0\n",
            "  fi\n",
            "fi\n",
            "if [ \"$1\" = \"logout\" ]; then touch \"$HOME/LOGOUT_CALLED\"; exit 0; fi\n",
            "exit 1\n"
        );
        fs::write(&script, body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let conn = Connection::open_in_memory().unwrap();
        ensure_tables(&conn).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();

        let count = auto_discover_isolated_agy_profiles_in_db(
            &conn, Some(&script), Some(&profiles), today, "2026-12-25T01:00:00Z", 1_798_160_000,
        )
        .unwrap();
        assert_eq!(count, 2);

        let list = list_stored_accounts(&conn).unwrap();
        assert_eq!(list.len(), 2);
        let b1 = list.iter().find(|a| a.id == "bak1").unwrap();
        assert_eq!(b1.email_hint, "ultra.bak1@example.com");
        assert_eq!(b1.plan_tier, "ultra");
        assert_eq!(b1.agy_profile_mode, "isolated");
        assert_eq!(b1.primary_remaining_pct, Some(76.0));

        let b2 = list.iter().find(|a| a.id == "bak2").unwrap();
        assert_eq!(b2.email_hint, "starter.bak2@example.com");
        assert_eq!(b2.plan_tier, "custom");
        assert_eq!(b2.agy_detected_plan.as_deref(), Some("Antigravity Starter Quota"));
        assert_eq!(b2.primary_label, "Gemini 周度总池 (7d 窗口)");
        assert_eq!(b2.primary_window_hours, 168);
        assert_eq!(b2.primary_remaining_pct, Some(97.3));

        delete_account_in_db(&conn, "bak2").unwrap();
        assert!(profiles.join("bak2/.gemini/antigravity-cli").exists());
        assert!(!profiles.join("bak2/LOGOUT_CALLED").exists());

        let rescan = auto_discover_isolated_agy_profiles_in_db(
            &conn, Some(&script), Some(&profiles), today, "2026-12-25T01:05:00Z", 1_798_160_300,
        )
        .unwrap();
        assert_eq!(rescan, 0);
        assert_eq!(list_stored_accounts(&conn).unwrap().len(), 1);

        let _ = fs::remove_dir_all(&tmp);
    }
}
