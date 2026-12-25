use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, PermissionsExt};

pub(super) fn contains_forbidden_chars(s: &str) -> bool {
    s.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(
                c,
                ',' | ';' | '"' | '\'' | '`' | '\\' | '$' | '(' | ')' | '{' | '}' | '<' | '>' | '|' | '&'
            )
    })
}

/// Ensures proxy HTTP controller requests strictly target loopback addresses only (anti-SSRF / secret leak guard).
pub fn validate_local_controller(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || contains_forbidden_chars(trimmed) {
        return Err(format!("非法外部控制器地址：'{}'", raw));
    }

    let rest = trimmed
        .strip_prefix("http://")
        .unwrap_or(trimmed)
        .trim_end_matches('/');

    if rest.contains('/') || rest.contains('@') {
        return Err(format!("外部控制器地址不能包含路径或凭证：'{}'", raw));
    }

    let (host, port_str) = if rest.starts_with('[') {
        let Some(end) = rest.find("]:") else {
            return Err(format!("IPv6 控制器格式无效：'{}'", raw));
        };
        (&rest[1..end], &rest[end + 2..])
    } else {
        rest.rsplit_once(':')
            .ok_or_else(|| format!("外部控制器缺少端口：'{}'", raw))?
    };

    let port: u16 = port_str
        .parse()
        .map_err(|_| format!("外部控制器端口无效：'{}'", raw))?;
    if port == 0 {
        return Err("外部控制器端口不能为 0".to_string());
    }

    let safe_host = match host.to_lowercase().as_str() {
        "127.0.0.1" | "localhost" | "0.0.0.0" => "127.0.0.1",
        "::1" => "[::1]",
        _ => {
            return Err(format!(
                "安全限制：拒绝向非本机回环地址 '{}' 发送控制密钥",
                host
            ));
        }
    };

    Ok(format!("http://{}:{}", safe_host, port))
}

pub fn validate_unix_socket_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err(format!("非法 Unix Socket 路径：'{}'", raw));
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err(format!("Unix Socket 必须是绝对路径：'{}'", raw));
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!("Unix Socket 路径不允许包含 '..'：'{}'", raw));
        }
    }
    let meta = fs::metadata(&path).map_err(|_| "Unix Socket 文件不存在".to_string())?;
    #[cfg(unix)]
    if !meta.file_type().is_socket() {
        return Err("目标路径不是有效的 Unix Domain Socket".to_string());
    }
    Ok(path)
}

pub fn validate_clash_mode(raw: &str) -> Result<String, String> {
    let clean = raw.trim().to_lowercase();
    match clean.as_str() {
        "rule" | "global" | "direct" => Ok(clean),
        _ => Err(format!(
            "非法的代理模式 '{}'（仅允许 rule / global / direct）",
            raw
        )),
    }
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        hex.push_str(&format!("{:02x}", b));
    }
    hex
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("计算文件哈希失败 ({}): {}", path.display(), e))?;
    Ok(sha256_bytes(&bytes))
}

pub fn set_restrictive_dir_perms(path: &Path) {
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
}

pub fn set_restrictive_file_perms(path: &Path) {
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
}

pub fn atomic_write_file(
    path: &Path,
    content: &[u8],
    restrictive_mode: bool,
) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("目标路径缺少父目录：{}", path.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_name = format!(
        ".{}.vb-tmp-{}-{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        std::process::id(),
        nonce
    );
    let tmp_path = parent.join(tmp_name);

    {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
            .map_err(|e| format!("创建临时文件失败: {}", e))?;
        if restrictive_mode {
            set_restrictive_file_perms(&tmp_path);
        }
        file.write_all(content)
            .map_err(|e| format!("写入临时文件失败: {}", e))?;
        file.sync_all()
            .map_err(|e| format!("落盘同步失败: {}", e))?;
    }

    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("原子替换文件 {} 失败: {}", path.display(), e)
    })?;

    Ok(())
}
