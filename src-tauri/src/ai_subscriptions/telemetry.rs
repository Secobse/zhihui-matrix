use super::types::{GoogleAiAccountTelemetry, StoredGoogleAiAccount};
use super::validation::validate_chrome_profile_dir;
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, TimeZone};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Converts mixed RFC3339 or local `"YYYY-MM-DD HH:MM:SS"` strings into UTC epoch seconds.
pub fn parse_timestamp_to_epoch_secs(raw: &str, fallback_date: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            if let Some(local_dt) = Local.from_local_datetime(&ndt).earliest() {
                return Some(local_dt.timestamp());
            }
            return Some(ndt.and_utc().timestamp());
        }
    }
    if let Ok(nd) = NaiveDate::parse_from_str(fallback_date.trim(), "%Y-%m-%d") {
        if let Some(ndt) = nd.and_hms_opt(12, 0, 0) {
            if let Some(local_dt) = Local.from_local_datetime(&ndt).earliest() {
                return Some(local_dt.timestamp());
            }
            return Some(ndt.and_utc().timestamp());
        }
    }
    None
}

pub fn mask_email_hint(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return trimmed.to_string();
    };
    let chars: Vec<char> = local.chars().collect();
    if chars.len() <= 2 {
        format!("{}***@{}", chars.first().copied().unwrap_or('*'), domain)
    } else {
        format!("{}***{}@{}", chars[0], chars[chars.len() - 1], domain)
    }
}

/// Strictly read-only inspection of `~/.gemini/google_accounts.json` (plain email registry from Apache-2.0 Gemini CLI).
/// Never touches `oauth_creds.json` or any token/secret file.
pub fn detect_readonly_gemini_cli_active_email(home_dir: &Path) -> Option<String> {
    let path = home_dir.join(".gemini").join("google_accounts.json");
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 32 * 1024 {
        return None;
    }
    let content = fs::read_to_string(&path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&content).ok()?;
    let active = val.get("active")?.as_str()?.trim();
    if active.is_empty()
        || active.len() > 120
        || !active.contains('@')
        || active.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    Some(active.to_string())
}

pub fn aggregate_google_telemetry_by_account(
    conn: &Connection,
    accounts: &[StoredGoogleAiAccount],
    cycle_starts: &HashMap<String, i64>,
    now_epoch_secs: i64,
) -> HashMap<String, GoogleAiAccountTelemetry> {
    let mut result: HashMap<String, GoogleAiAccountTelemetry> = HashMap::new();
    if accounts.is_empty() {
        return result;
    }

    let mut spans: Vec<(String, i64, i64)> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT account_id, started_epoch_secs, COALESCE(ended_epoch_secs, ?1)
         FROM google_ai_activity_spans
         ORDER BY started_epoch_secs ASC",
    ) {
        if let Ok(rows) = stmt.query_map(params![now_epoch_secs + 60], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        }) {
            for sp in rows.flatten() {
                spans.push(sp);
            }
        }
    }

    let fallback_active_id = accounts
        .iter()
        .find(|a| a.is_active_local)
        .map(|a| a.id.clone());

    let min_date = (Local::now().date_naive() - Duration::days(370))
        .format("%Y-%m-%d")
        .to_string();

    let Ok(mut ev_stmt) = conn.prepare(
        "SELECT date, timestamp, request_count, total_tokens, cost_usd
         FROM usage_events
         WHERE date >= ?1
           AND (provider = 'Google' OR agent IN ('antigravity', 'gemini-cli'))",
    ) else {
        return result;
    };

    let cutoff_5h = now_epoch_secs - 5 * 3600;
    let cutoff_7d = now_epoch_secs - 7 * 86400;

    if let Ok(rows) = ev_stmt.query_map(params![min_date], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?.max(1) as u64,
            r.get::<_, i64>(3)?.max(0) as u64,
            r.get::<_, f64>(4)?.max(0.0),
        ))
    }) {
        for (date, ts_str, reqs, tokens, cost_usd) in rows.flatten() {
            let Some(ev_ts) = parse_timestamp_to_epoch_secs(&ts_str, &date) else {
                continue;
            };
            let owner_id = spans
                .iter()
                .rev()
                .find(|(_, s, e)| ev_ts >= *s && ev_ts <= *e)
                .map(|(aid, _, _)| aid.clone())
                .or_else(|| {
                    if spans.is_empty() {
                        fallback_active_id.clone()
                    } else {
                        spans.first().and_then(|(first_aid, first_start, _)| {
                            (ev_ts < *first_start).then(|| first_aid.clone())
                        })
                    }
                });

            let Some(aid) = owner_id else {
                continue;
            };
            let entry = result.entry(aid.clone()).or_default();
            if ev_ts >= cutoff_5h {
                entry.window_5h_tokens += tokens;
                entry.window_5h_requests += reqs;
            }
            if ev_ts >= cutoff_7d {
                entry.window_7d_tokens += tokens;
                entry.window_7d_requests += reqs;
            }
            let cycle_start_ts = cycle_starts.get(&aid).copied().unwrap_or(cutoff_7d);
            if ev_ts >= cycle_start_ts {
                entry.billing_cycle_tokens += tokens;
                entry.billing_cycle_requests += reqs;
                entry.billing_cycle_equivalent_usd += cost_usd;
            }
        }
    }
    result
}

/// Opens an official Google AI / Google One page using a strictly whitelisted URL and optional Chrome Profile.
pub fn open_google_ai_portal_safe(target: &str, chrome_profile_dir: &str) -> Result<(), String> {
    let url = match target.trim() {
        "google_one" => "https://one.google.com/about/plans",
        "subscriptions" => "https://myaccount.google.com/subscriptions",
        "gemini" => "https://gemini.google.com/app",
        "aistudio" => "https://aistudio.google.com/",
        other => return Err(format!("不支持的官方门户标识: {}", other)),
    };
    let profile = validate_chrome_profile_dir(chrome_profile_dir)?;

    #[cfg(target_os = "macos")]
    {
        if !profile.is_empty() && Path::new("/Applications/Google Chrome.app").exists() {
            Command::new("open")
                .args([
                    "-na",
                    "Google Chrome",
                    "--args",
                    &format!("--profile-directory={}", profile),
                    url,
                ])
                .spawn()
                .map_err(|e| format!("启动指定 Chrome Profile 失败: {}", e))?;
            return Ok(());
        }
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("打开官方订阅页面失败: {}", e))?;
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = Path::new("");
        if !profile.is_empty() {
            for bin in ["google-chrome", "google-chrome-stable", "chromium"] {
                if Command::new(bin)
                    .args([&format!("--profile-directory={}", profile), url])
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
            }
        }
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("打开官方订阅页面失败: {}", e))?;
        Ok(())
    }
}
