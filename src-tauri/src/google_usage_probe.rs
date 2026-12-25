use crate::app_paths::app_data_dir;
use crate::model_pricing;
use crate::security::{set_restrictive_dir_perms, set_restrictive_file_perms};
use chrono::{DateTime, Local, TimeZone, Utc};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

fn scan_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn usage_db_path() -> PathBuf {
    app_data_dir().join("usage.db")
}

pub fn open_db_at(db_path: &Path) -> Result<Connection, String> {
    if let Some(parent) = db_path.parent() {
        let _ = fs::create_dir_all(parent);
        set_restrictive_dir_perms(parent);
    }
    let conn =
        Connection::open(db_path).map_err(|e| format!("打开本地算力数据库失败: {}", e))?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        CREATE TABLE IF NOT EXISTS scanned_files (
            path TEXT PRIMARY KEY,
            agent TEXT NOT NULL,
            mtime_ns INTEGER NOT NULL,
            size INTEGER NOT NULL,
            last_scanned_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS usage_events (
            event_key TEXT PRIMARY KEY,
            agent TEXT NOT NULL,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            project TEXT NOT NULL DEFAULT '',
            date TEXT NOT NULL,
            timestamp TEXT NOT NULL,
            request_count INTEGER NOT NULL DEFAULT 1,
            input_tokens INTEGER NOT NULL,
            output_tokens INTEGER NOT NULL,
            cache_read_tokens INTEGER NOT NULL,
            cache_write_tokens INTEGER NOT NULL,
            reasoning_tokens INTEGER NOT NULL,
            total_tokens INTEGER NOT NULL,
            cost_usd REAL NOT NULL,
            cost_known INTEGER NOT NULL DEFAULT 1,
            source_file TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_usage_date ON usage_events(date);
        CREATE INDEX IF NOT EXISTS idx_usage_provider ON usage_events(provider);
        CREATE INDEX IF NOT EXISTS idx_usage_agent ON usage_events(agent);
        ",
    )
    .map_err(|e| format!("初始化本地算力数据库表结构失败: {}", e))?;
    set_restrictive_file_perms(db_path);
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{}", db_path.to_string_lossy(), suffix));
        if sidecar.exists() {
            set_restrictive_file_perms(&sidecar);
        }
    }
    Ok(conn)
}

#[derive(Debug, Clone)]
struct ParsedUsageEvent {
    event_key: String,
    agent: String,
    provider: String,
    model: String,
    date: String,
    timestamp: String,
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    total_tokens: u64,
    cost_usd: f64,
    cost_known: bool,
    source_file: String,
}

fn short_hash(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    digest[..8].iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn infer_provider(model: &str, default_provider: &str) -> String {
    let m = model_pricing::normalize_model_key(model);
    if m.contains("claude") || m.contains("opus") || m.contains("sonnet") || m.contains("haiku") {
        "Anthropic".to_string()
    } else if m.starts_with("gpt-")
        || m.starts_with("o1")
        || m.starts_with("o3")
        || m.starts_with("o4")
    {
        "OpenAI".to_string()
    } else if m.contains("gemini")
        || m.contains("neon")
        || m.contains("hydrogen")
        || m.contains("helium")
        || m.contains("carbon")
    {
        "Google".to_string()
    } else {
        default_provider.to_string()
    }
}

fn parse_timestamp_to_local_date(raw_ts: Option<&str>, fallback_secs: i64) -> (String, String) {
    if let Some(s) = raw_ts.map(str::trim).filter(|v| !v.is_empty()) {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
            let local = dt.with_timezone(&Local);
            return (local.format("%Y-%m-%d").to_string(), dt.to_rfc3339());
        }
    }
    let dt = Utc
        .timestamp_opt(fallback_secs, 0)
        .single()
        .unwrap_or_else(Utc::now);
    let local = dt.with_timezone(&Local);
    (local.format("%Y-%m-%d").to_string(), dt.to_rfc3339())
}

fn parse_antigravity_transcript(path: &Path, fallback_mtime_secs: i64) -> Vec<ParsedUsageEvent> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let reader = BufReader::new(file);
    let source_file = path.to_string_lossy().to_string();
    let file_hash = short_hash(&source_file);
    let mut events_by_key: HashMap<String, ParsedUsageEvent> = HashMap::new();

    for (idx, line) in reader.lines().enumerate() {
        let Ok(line) = line else { continue };
        if !line.contains("\"input_tokens\"") && !line.contains("\"output_tokens\"") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let input_tokens = val.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
        let cache_read_tokens = val
            .get("cache_read_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output_tokens = val
            .get("output_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let total_tokens = input_tokens + cache_read_tokens + output_tokens;
        if total_tokens == 0 {
            continue;
        }

        let model = val
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("gemini")
            .to_string();
        let provider = infer_provider(&model, "Google");
        let (date, timestamp) = parse_timestamp_to_local_date(
            val.get("created_at").and_then(|v| v.as_str()),
            fallback_mtime_secs,
        );
        let step_index = val
            .get("step_index")
            .and_then(|v| v.as_u64())
            .unwrap_or(idx as u64);
        let event_key = format!("antigravity:{}:{}", file_hash, step_index);
        let pricing = model_pricing::estimate_cost_with_coverage(
            &model,
            &provider,
            input_tokens,
            output_tokens,
            cache_read_tokens,
            0,
        );
        events_by_key.insert(
            event_key.clone(),
            ParsedUsageEvent {
                event_key,
                agent: "antigravity".to_string(),
                provider,
                model,
                date,
                timestamp,
                input_tokens,
                output_tokens,
                cache_read_tokens,
                total_tokens,
                cost_usd: pricing.cost_usd,
                cost_known: pricing.cost_known,
                source_file: source_file.clone(),
            },
        );
    }

    events_by_key.into_values().collect()
}

fn collect_transcript_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 5 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_transcript_files(&path, depth + 1, out);
        } else if path.file_name().and_then(|n| n.to_str()) == Some("transcript.jsonl") {
            out.push(path);
        }
    }
}

pub fn scan_into_db(conn: &mut Connection, home: &Path) -> Result<(u64, usize, usize), String> {
    let mut files = Vec::new();
    for sub in ["antigravity", "antigravity-cli", "antigravity-ide"] {
        let brain_dir = home.join(".gemini").join(sub).join("brain");
        if brain_dir.is_dir() {
            collect_transcript_files(&brain_dir, 0, &mut files);
        }
    }

    let mut known: HashMap<String, (i64, i64)> = HashMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT path, mtime_ns, size FROM scanned_files")
            .map_err(|e| format!("读取已扫描索引失败: {}", e))?;
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        }) {
            for (p, m, s) in rows.flatten() {
                known.insert(p, (m, s));
            }
        };
    }

    let mut changed_files = Vec::new();
    for path in &files {
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let size = meta.len() as i64;
        let dur = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .unwrap_or_default();
        let mtime_ns = dur.as_nanos().min(i64::MAX as u128) as i64;
        let mtime_secs = dur.as_secs() as i64;
        let key = path.to_string_lossy().to_string();
        if known.get(&key).copied() == Some((mtime_ns, size)) {
            continue;
        }
        changed_files.push((path.clone(), key, mtime_ns, mtime_secs, size));
    }

    if changed_files.is_empty() {
        return Ok((0, files.len(), 0));
    }

    let now_str = Utc::now().to_rfc3339();
    let tx = conn
        .transaction()
        .map_err(|e| format!("开启算力扫描事务失败: {}", e))?;
    let mut upserted: u64 = 0;

    for (path, key, mtime_ns, mtime_secs, size) in &changed_files {
        let events = parse_antigravity_transcript(path, *mtime_secs);
        for ev in events {
            tx.execute(
                "INSERT INTO usage_events (
                    event_key, agent, provider, model, project, date, timestamp,
                    request_count, input_tokens, output_tokens, cache_read_tokens,
                    cache_write_tokens, reasoning_tokens, total_tokens, cost_usd, cost_known, source_file
                 ) VALUES (?1, ?2, ?3, ?4, '', ?5, ?6, 1, ?7, ?8, ?9, 0, 0, ?10, ?11, ?12, ?13)
                 ON CONFLICT(event_key) DO UPDATE SET
                    provider = excluded.provider,
                    model = excluded.model,
                    date = excluded.date,
                    timestamp = excluded.timestamp,
                    input_tokens = excluded.input_tokens,
                    output_tokens = excluded.output_tokens,
                    cache_read_tokens = excluded.cache_read_tokens,
                    total_tokens = excluded.total_tokens,
                    cost_usd = excluded.cost_usd,
                    cost_known = excluded.cost_known",
                params![
                    ev.event_key,
                    ev.agent,
                    ev.provider,
                    ev.model,
                    ev.date,
                    ev.timestamp,
                    ev.input_tokens as i64,
                    ev.output_tokens as i64,
                    ev.cache_read_tokens as i64,
                    ev.total_tokens as i64,
                    ev.cost_usd,
                    i64::from(ev.cost_known),
                    ev.source_file,
                ],
            )
            .map_err(|e| format!("写入本地算力事件失败: {}", e))?;
            upserted += 1;
        }
        tx.execute(
            "INSERT INTO scanned_files (path, agent, mtime_ns, size, last_scanned_at)
             VALUES (?1, 'antigravity', ?2, ?3, ?4)
             ON CONFLICT(path) DO UPDATE SET
                mtime_ns = excluded.mtime_ns,
                size = excluded.size,
                last_scanned_at = excluded.last_scanned_at",
            params![key, mtime_ns, size, now_str],
        )
        .map_err(|e| format!("更新扫描索引失败: {}", e))?;
    }

    tx.commit()
        .map_err(|e| format!("提交算力扫描事务失败: {}", e))?;
    Ok((upserted, files.len(), changed_files.len()))
}

pub fn scan_and_persist_usage() -> Result<(u64, usize, usize), String> {
    let _guard = scan_lock().lock().unwrap_or_else(|e| e.into_inner());
    let Some(home) = dirs::home_dir() else {
        return Ok((0, 0, 0));
    };
    let mut conn = open_db_at(&usage_db_path())?;
    scan_into_db(&mut conn, &home)
}

#[tauri::command]
pub async fn scan_google_usage_now(app: tauri::AppHandle) -> Result<u64, String> {
    use tauri::Emitter;
    let (upserted, _, changed) = tokio::task::spawn_blocking(scan_and_persist_usage)
        .await
        .map_err(|e| format!("后台算力探针任务异常: {}", e))??;
    if changed > 0 {
        let _ = app.emit("usage-updated", true);
    }
    Ok(upserted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_antigravity_transcript_incrementally() {
        let tmp = std::env::temp_dir().join(format!(
            "zhm_usage_probe_test_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let log_dir = tmp
            .join(".gemini/antigravity/brain/conv-1/.system_generated/logs");
        fs::create_dir_all(&log_dir).unwrap();
        fs::write(
            log_dir.join("transcript.jsonl"),
            r#"{"step_index":1,"created_at":"2026-12-20T01:04:35Z","model":"gemini-4-hydrogen-medium","input_tokens":20000,"cache_read_tokens":5000,"output_tokens":400}"#,
        )
        .unwrap();

        let mut conn = open_db_at(&tmp.join("usage.db")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(tmp.join("usage.db")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let (upserted, total, changed) = scan_into_db(&mut conn, &tmp).unwrap();
        assert_eq!((upserted, total, changed), (1, 1, 1));

        let (_, _, changed_second) = scan_into_db(&mut conn, &tmp).unwrap();
        assert_eq!(changed_second, 0);

        let _ = fs::remove_dir_all(&tmp);
    }
}
