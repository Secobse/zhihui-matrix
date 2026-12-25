use super::discovery::{detect_clash_verge_dir, read_yaml_file};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;

#[derive(Debug, Clone)]
pub struct VergeRemoteProfile {
    pub name: String,
    pub url: String,
    pub user_agent: Option<String>,
    pub cached_yaml_path: Option<PathBuf>,
    pub upload_bytes: Option<u64>,
    pub download_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub expire_unix: Option<i64>,
    pub updated_unix: Option<i64>,
    pub is_current: bool,
}

pub fn read_verge_remote_profiles() -> Vec<VergeRemoteProfile> {
    let Some((dir, _)) = detect_clash_verge_dir() else {
        return Vec::new();
    };
    read_verge_remote_profiles_from_dir(&dir)
}

fn resolve_safe_verge_profile_file(clash_dir: &Path, raw_file: &str) -> Option<PathBuf> {
    let fname = raw_file.trim();
    if fname.is_empty()
        || fname.contains('/')
        || fname.contains('\\')
        || fname.contains("..")
    {
        return None;
    }
    let candidate = clash_dir.join("profiles").join(fname);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

pub fn read_verge_remote_profiles_from_dir(clash_dir: &Path) -> Vec<VergeRemoteProfile> {
    let Some(doc) = read_yaml_file(&clash_dir.join("profiles.yaml")) else {
        return Vec::new();
    };
    let current_uid = doc.get("current").and_then(|v| v.as_str()).unwrap_or("");
    let Some(items) = doc.get("items").and_then(|v| v.as_sequence()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let ptype = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let url = item
            .get("url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        if url.is_empty() || (!ptype.is_empty() && ptype != "remote") {
            continue;
        }
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            continue;
        }
        let uid = item.get("uid").and_then(|v| v.as_str()).unwrap_or("");
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Clash Verge 订阅 #{}", idx + 1));
        let user_agent = item
            .get("option")
            .and_then(|o| o.get("user_agent"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let cached_yaml_path = item
            .get("file")
            .and_then(|v| v.as_str())
            .and_then(|f| resolve_safe_verge_profile_file(clash_dir, f));
        let extra = item.get("extra");
        let upload_bytes = extra.and_then(|e| e.get("upload")).and_then(|v| v.as_u64());
        let download_bytes = extra
            .and_then(|e| e.get("download"))
            .and_then(|v| v.as_u64());
        let total_bytes = extra.and_then(|e| e.get("total")).and_then(|v| v.as_u64());
        let expire_unix = extra.and_then(|e| e.get("expire")).and_then(|v| v.as_i64());
        let updated_unix = item.get("updated").and_then(|v| v.as_i64());

        out.push(VergeRemoteProfile {
            name,
            url: url.to_string(),
            user_agent,
            cached_yaml_path,
            upload_bytes,
            download_bytes,
            total_bytes,
            expire_unix,
            updated_unix,
            is_current: !uid.is_empty() && uid == current_uid,
        });
    }

    // Disambiguate duplicate profile names (e.g. two 'CloudTransit' plans where one is exhausted)
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for p in &out {
        *name_counts.entry(p.name.clone()).or_insert(0) += 1;
    }
    for p in &mut out {
        if name_counts.get(&p.name).copied().unwrap_or(0) > 1 {
            let exhausted = match (p.upload_bytes, p.download_bytes, p.total_bytes) {
                (Some(u), Some(d), Some(t)) if t > 0 => u.saturating_add(d) >= t,
                _ => false,
            };
            if exhausted && !p.name.contains("耗尽") && !p.name.contains("备用") {
                p.name = format!("{}【流量已耗尽】", p.name);
            }
        }
    }
    out
}

/// Read-only inspection of `(enable_auto_launch, enable_proxy_guard, candidate_ports)` from Clash Verge.
/// Strictly read-only per P0-3: 智绘矩阵 NEVER rewrites or mutates `verge.yaml`.
pub fn read_verge_guard_and_port_info() -> (bool, bool, Vec<u16>) {
    let Some((dir, _)) = detect_clash_verge_dir() else {
        return (false, false, vec![7897, 7890]);
    };
    let verge_yaml = read_yaml_file(&dir.join("verge.yaml"));
    let config_yaml = read_yaml_file(&dir.join("config.yaml"));

    let auto_launch = verge_yaml
        .as_ref()
        .and_then(|v| v.get("enable_auto_launch"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let proxy_guard = verge_yaml
        .as_ref()
        .and_then(|v| v.get("enable_proxy_guard"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut ports = vec![7897u16, 7890u16];
    for key in ["verge_mixed_port", "verge_port", "verge_socks_port"] {
        if let Some(p) = verge_yaml
            .as_ref()
            .and_then(|v| v.get(key))
            .and_then(|v| v.as_u64())
            .and_then(|p| u16::try_from(p).ok())
        {
            if p > 0 && !ports.contains(&p) {
                ports.push(p);
            }
        }
    }
    if let Some(p) = config_yaml
        .as_ref()
        .and_then(|v| v.get("mixed-port"))
        .and_then(|v| v.as_u64())
        .and_then(|p| u16::try_from(p).ok())
    {
        if p > 0 && !ports.contains(&p) {
            ports.push(p);
        }
    }
    (auto_launch, proxy_guard, ports)
}

/// Reads Clash Verge `.original_dns/*` evidence files (`service_id_or_name -> recorded_value`, e.g. `"empty"`).
pub fn read_verge_original_dns_records() -> HashMap<String, String> {
    let Some((dir, _)) = detect_clash_verge_dir() else {
        return HashMap::new();
    };
    read_verge_original_dns_in_dir(&dir)
}

pub fn read_verge_original_dns_in_dir(clash_dir: &Path) -> HashMap<String, String> {
    let mut records = HashMap::new();
    let dns_dir = clash_dir.join(".original_dns");
    let Ok(entries) = fs::read_dir(&dns_dir) else {
        return records;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let (Some(name), Ok(raw)) = (
                path.file_name().and_then(|n| n.to_str()),
                fs::read_to_string(&path),
            ) {
                records.insert(name.to_string(), raw.trim().to_string());
            }
        }
    }
    records
}

pub fn quit_clash_verge_gracefully() {
    #[cfg(target_os = "macos")]
    {
        for app_name in ["Clash Verge", "Clash Verge Rev"] {
            let script = format!("tell application \"{}\" to quit", app_name);
            let _ = Command::new("osascript").args(["-e", &script]).output();
        }
    }
}
