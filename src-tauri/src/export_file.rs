use std::fs;
use std::path::{Path, PathBuf};
use tauri::ipc::{InvokeBody, Request};

const MAX_EXPORT_BYTES: usize = 256 * 1024 * 1024;

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Keeps only a safe single path component (no traversal, no hidden files, bounded length).
pub fn sanitize_export_file_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let mut cleaned: String = base
        .chars()
        .map(|c| match c {
            ':' | '\0' | '\n' | '\r' | '\t' => '_',
            _ => c,
        })
        .collect();
    cleaned = cleaned.trim().trim_start_matches('.').to_string();
    if cleaned.is_empty() {
        cleaned = "pulsedeck-export".to_string();
    }
    if cleaned.chars().count() > 120 {
        let (stem, ext) = match cleaned.rfind('.') {
            Some(idx) if cleaned.len() - idx <= 10 => (cleaned[..idx].to_string(), cleaned[idx..].to_string()),
            _ => (cleaned.clone(), String::new()),
        };
        let short: String = stem.chars().take(110).collect();
        cleaned = format!("{}{}", short, ext);
    }
    cleaned
}

/// Picks a non-existing path inside `dir`, appending ` (1)`, ` (2)` ... before the extension on collision.
pub fn unique_target_path(dir: &Path, file_name: &str) -> PathBuf {
    let first = dir.join(file_name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match file_name.rfind('.') {
        Some(idx) if idx > 0 => (&file_name[..idx], &file_name[idx..]),
        _ => (file_name, ""),
    };
    for n in 1..1000 {
        let candidate = dir.join(format!("{} ({}){}", stem, n, ext));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{}-{}{}", stem, chrono::Utc::now().timestamp_millis(), ext))
}

fn export_dir() -> Result<PathBuf, String> {
    let dir = dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .ok_or_else(|| "无法定位「下载」文件夹".to_string())?;
    fs::create_dir_all(&dir).map_err(|e| format!("创建下载目录失败: {}", e))?;
    Ok(dir)
}

/// Saves exported bytes (raw IPC body) into `~/Downloads` and returns the absolute path.
/// Replaces `<a download>` which WKWebView silently cancels inside Tauri windows.
#[tauri::command]
pub fn save_export_file(request: Request<'_>) -> Result<String, String> {
    let raw_name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| "缺少导出文件名".to_string())?;
    let file_name = sanitize_export_file_name(&percent_decode(raw_name));

    let bytes: Vec<u8> = match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        InvokeBody::Json(v) => v
            .as_str()
            .map(|s| s.as_bytes().to_vec())
            .ok_or_else(|| "导出内容格式无效".to_string())?,
    };
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err("导出文件超过 256 MB 上限".to_string());
    }

    let target = unique_target_path(&export_dir()?, &file_name);
    fs::write(&target, &bytes).map_err(|e| format!("写入导出文件失败: {}", e))?;
    Ok(target.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_export_file_name_sanitize_decode_and_unique_path() {
        assert_eq!(percent_decode("%E8%B4%A6%E5%8D%95.json"), "账单.json");
        assert_eq!(sanitize_export_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_export_file_name(".hidden.json"), "hidden.json");
        assert_eq!(sanitize_export_file_name("   "), "pulsedeck-export");
        assert_eq!(sanitize_export_file_name("a:b.png"), "a_b.png");
        let long = format!("{}.json", "x".repeat(300));
        let s = sanitize_export_file_name(&long);
        assert!(s.ends_with(".json") && s.chars().count() <= 120);

        let dir = std::env::temp_dir().join(format!("pd_export_test_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p1 = unique_target_path(&dir, "qr.png");
        fs::write(&p1, b"1").unwrap();
        let p2 = unique_target_path(&dir, "qr.png");
        assert!(p2.to_string_lossy().ends_with("qr (1).png"));
        let _ = fs::remove_dir_all(&dir);
    }
}
