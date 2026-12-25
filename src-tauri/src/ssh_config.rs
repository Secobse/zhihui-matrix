use crate::models::{GitHubSshApplyResult, GitHubSshStatus, GitHubSshTestResult};
use crate::security::{
    atomic_write_file, set_restrictive_dir_perms, set_restrictive_file_perms, sha256_bytes,
    sha256_file,
};
use chrono::Local;
use regex::Regex;
use std::fs;
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

static RE_GITHUB_GREETING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Hi\s+([A-Za-z0-9-]+)!\s+You've successfully authenticated")
        .expect("valid greeting regex")
});

const BLOCK_START: &str = "# >>> VergeBridge GitHub SSH 443 >>>";
const BLOCK_END: &str = "# <<< VergeBridge GitHub SSH 443 <<<";

pub fn managed_github_ssh_block() -> String {
    format!(
        "{}\nHost github.com\n  Hostname ssh.github.com\n  Port 443\n  User git\n  ServerAliveInterval 60\nMatch all\n{}",
        BLOCK_START, BLOCK_END
    )
}

fn default_ssh_config_path() -> Result<PathBuf, String> {
    Ok(dirs::home_dir().ok_or("无法获取用户主目录")?.join(".ssh/config"))
}

fn ssh_backups_dir() -> Result<PathBuf, String> {
    let base = dirs::home_dir().ok_or("无法获取用户主目录")?.join(".verge-bridge");
    let dir = base.join("ssh-backups");
    fs::create_dir_all(&dir).map_err(|e| format!("创建 SSH 备份目录失败: {}", e))?;
    set_restrictive_dir_perms(&base);
    set_restrictive_dir_perms(&dir);
    Ok(dir)
}

/// Inspects an OpenSSH config string respecting OpenSSH's "first match wins" rule for `Host github.com`.
pub fn parse_github_ssh_config(content: &str) -> (bool, bool, bool) {
    let has_managed_block = content.contains(BLOCK_START) && content.contains(BLOCK_END);
    let mut in_github_host = false;
    let mut has_existing_github_host = false;
    let mut first_hostname: Option<String> = None;
    let mut first_port: Option<u16> = None;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        if key.eq_ignore_ascii_case("Host") {
            in_github_host = rest.iter().any(|p| p.eq_ignore_ascii_case("github.com"));
            if in_github_host {
                has_existing_github_host = true;
            }
            continue;
        }
        if key.eq_ignore_ascii_case("Match") {
            in_github_host = false;
            continue;
        }
        if in_github_host {
            if key.eq_ignore_ascii_case("Hostname") && first_hostname.is_none() {
                if let Some(v) = rest.first() {
                    first_hostname = Some(v.trim_matches('"').to_lowercase());
                }
            } else if key.eq_ignore_ascii_case("Port") && first_port.is_none() {
                if let Some(v) = rest.first().and_then(|s| s.parse::<u16>().ok()) {
                    first_port = Some(v);
                }
            }
        }
    }

    let configured_443 = first_hostname.as_deref() == Some("ssh.github.com") && first_port == Some(443);
    (configured_443, has_existing_github_host, has_managed_block)
}

pub fn inspect_github_ssh_at(path: &Path) -> GitHubSshStatus {
    let content = fs::read_to_string(path).unwrap_or_default();
    let (configured_443, has_existing_github_host, has_managed_block) =
        parse_github_ssh_config(&content);
    GitHubSshStatus {
        ssh_config_path: path.to_string_lossy().to_string(),
        configured_443,
        has_existing_github_host,
        has_managed_block,
        managed_snippet: managed_github_ssh_block(),
    }
}

pub fn inspect_github_ssh() -> GitHubSshStatus {
    match default_ssh_config_path() {
        Ok(path) => inspect_github_ssh_at(&path),
        Err(_) => GitHubSshStatus {
            ssh_config_path: "~/.ssh/config".to_string(),
            configured_443: false,
            has_existing_github_host: false,
            has_managed_block: false,
            managed_snippet: managed_github_ssh_block(),
        },
    }
}

pub fn try_strip_managed_block(content: &str) -> Result<String, String> {
    if content.contains(BLOCK_START) {
        let start_pos = content.find(BLOCK_START).unwrap_or(0);
        let after_start = &content[start_pos + BLOCK_START.len()..];
        if !after_start.contains(BLOCK_END) {
            return Err(
                "检测到 ~/.ssh/config 中托管区块缺少结束标记，已中止自动修改以防误删后续配置"
                    .to_string(),
            );
        }
    }
    let mut out_lines: Vec<&str> = Vec::new();
    let mut skipping = false;
    let mut just_closed = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == BLOCK_START {
            skipping = true;
            continue;
        }
        if skipping {
            if trimmed == BLOCK_END {
                skipping = false;
                just_closed = true;
            }
            continue;
        }
        if just_closed {
            just_closed = false;
            if trimmed.is_empty() && out_lines.last().is_some_and(|prev| prev.trim().is_empty()) {
                continue;
            }
        }
        out_lines.push(line);
    }
    let joined = out_lines.join("\n");
    let trimmed = joined.trim_start_matches('\n');
    if trimmed.is_empty() {
        Ok(String::new())
    } else if trimmed.ends_with('\n') {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{}\n", trimmed))
    }
}

pub fn strip_managed_block(content: &str) -> String {
    try_strip_managed_block(content).unwrap_or_else(|_| content.to_string())
}

/// Inserts managed `Host github.com` block after top-level global directives and before first `Host`/`Match`.
fn insert_managed_block_preserving_globals(remainder: &str) -> String {
    let block = managed_github_ssh_block();
    if remainder.trim().is_empty() {
        return format!("{}\n", block);
    }
    let lines: Vec<&str> = remainder.lines().collect();
    let first_section_idx = lines.iter().position(|line| {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            return false;
        }
        let kw = t.split_whitespace().next().unwrap_or("");
        kw.eq_ignore_ascii_case("Host") || kw.eq_ignore_ascii_case("Match")
    });

    match first_section_idx {
        Some(0) => format!("{}\n\n{}", block, remainder),
        Some(idx) => {
            let globals = lines[..idx].join("\n").trim_end().to_string();
            let rest = lines[idx..].join("\n");
            let suffix = if remainder.ends_with('\n') && !rest.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            format!("{}\n\n{}\n\n{}{}", globals, block, rest, suffix)
        }
        None => {
            let globals = remainder.trim_end();
            format!("{}\n\n{}\n", globals, block)
        }
    }
}

fn prune_duplicate_ssh_backups(backup_dir: &Path, keep_path: &Path, target_hash: &str) {
    let Ok(entries) = fs::read_dir(backup_dir) else {
        return;
    };
    for item in entries.flatten() {
        let p = item.path();
        if p == keep_path || !p.is_file() {
            continue;
        }
        if p.extension().and_then(|e| e.to_str()) != Some("bak") {
            continue;
        }
        if let Ok(h) = sha256_file(&p) {
            if h == target_hash {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

pub fn apply_github_ssh_443_at(
    ssh_config_path: &Path,
    backup_dir: &Path,
) -> Result<GitHubSshApplyResult, String> {
    if let Some(ssh_dir) = ssh_config_path.parent() {
        fs::create_dir_all(ssh_dir).map_err(|e| format!("创建 ~/.ssh 目录失败: {}", e))?;
        set_restrictive_dir_perms(ssh_dir);
    }

    let existing = if ssh_config_path.exists() {
        fs::read_to_string(ssh_config_path)
            .map_err(|e| format!("读取 ~/.ssh/config 失败: {}", e))?
    } else {
        String::new()
    };

    // Insert managed block after top-level global directives (e.g. Include) and before first Host/Match
    let remainder = try_strip_managed_block(&existing)?;
    let next_content = insert_managed_block_preserving_globals(&remainder);

    // Skip creating redundant backups when ~/.ssh/config is already identical
    if ssh_config_path.exists() && existing == next_content {
        return Ok(GitHubSshApplyResult {
            success: true,
            ssh_config_path: ssh_config_path.to_string_lossy().to_string(),
            backup_path: None,
            message: "~/.ssh/config 已是最新 GitHub SSH 443 配置，无需重复写入与备份".to_string(),
        });
    }

    let mut backup_path = None;
    if ssh_config_path.exists() {
        fs::create_dir_all(backup_dir).map_err(|e| format!("创建 SSH 备份目录失败: {}", e))?;
        set_restrictive_dir_perms(backup_dir);
        let bpath = backup_dir.join(format!("config-{}.bak", Local::now().format("%Y%m%d-%H%M%S")));
        let raw_hash = sha256_bytes(existing.as_bytes());
        atomic_write_file(&bpath, existing.as_bytes(), true)?;
        set_restrictive_file_perms(&bpath);
        prune_duplicate_ssh_backups(backup_dir, &bpath, &raw_hash);
        backup_path = Some(bpath.to_string_lossy().to_string());
    }
    atomic_write_file(ssh_config_path, next_content.as_bytes(), true)?;
    set_restrictive_file_perms(ssh_config_path);
    Ok(GitHubSshApplyResult {
        success: true,
        ssh_config_path: ssh_config_path.to_string_lossy().to_string(),
        backup_path,
        message: "已写入 GitHub SSH 443 通道配置（保留你原有的 IdentityFile 等自定义项并设 0600 权限），现在可直接用 SourceTree / Git 推送代码！".to_string(),
    })
}

pub fn apply_github_ssh_443() -> Result<GitHubSshApplyResult, String> {
    apply_github_ssh_443_at(&default_ssh_config_path()?, &ssh_backups_dir()?)
}

pub fn revert_github_ssh_443_at(ssh_config_path: &Path, backup_dir: &Path) -> Result<GitHubSshApplyResult, String> {
    if !ssh_config_path.exists() {
        return Ok(GitHubSshApplyResult {
            success: true,
            ssh_config_path: ssh_config_path.to_string_lossy().to_string(),
            backup_path: None,
            message: "~/.ssh/config 不存在，无需撤销".to_string(),
        });
    }
    let existing = fs::read_to_string(ssh_config_path).map_err(|e| format!("读取 ~/.ssh/config 失败: {}", e))?;
    if !existing.contains(BLOCK_START) {
        return Ok(GitHubSshApplyResult {
            success: true,
            ssh_config_path: ssh_config_path.to_string_lossy().to_string(),
            backup_path: None,
            message: "未找到 智绘矩阵 托管的 GitHub SSH 区块".to_string(),
        });
    }
    let restored = try_strip_managed_block(&existing)?;
    fs::create_dir_all(backup_dir).map_err(|e| format!("创建 SSH 备份目录失败: {}", e))?;
    set_restrictive_dir_perms(backup_dir);
    let bpath = backup_dir.join(format!("config-before-revert-{}.bak", Local::now().format("%Y%m%d-%H%M%S")));
    atomic_write_file(&bpath, existing.as_bytes(), true)?;
    atomic_write_file(ssh_config_path, restored.as_bytes(), true)?;
    set_restrictive_file_perms(ssh_config_path);
    Ok(GitHubSshApplyResult {
        success: true,
        ssh_config_path: ssh_config_path.to_string_lossy().to_string(),
        backup_path: Some(bpath.to_string_lossy().to_string()),
        message: "已安全移除 智绘矩阵 托管的 GitHub SSH 443 配置，你的其余 SSH 配置保持不变".to_string(),
    })
}

pub fn revert_github_ssh_443() -> Result<GitHubSshApplyResult, String> {
    revert_github_ssh_443_at(&default_ssh_config_path()?, &ssh_backups_dir()?)
}

/// Probes whether a remote SSH endpoint accepts TCP AND actually sends an SSH-2.0 banner
/// (critical because Clash TUN Fake-IP accepts TCP locally before the proxy node drops port 22!).
fn probe_ssh_banner(host: &str, port: u16) -> (bool, Option<u64>) {
    let Some(addr) = (host, port).to_socket_addrs().ok().and_then(|mut a| a.next()) else {
        return (false, None);
    };
    let start = Instant::now();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(2500)) else {
        return (false, None);
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(2500)));
    let mut buf = [0u8; 32];
    match stream.read(&mut buf) {
        Ok(n) if n >= 4 && buf[..n].starts_with(b"SSH-") => (true, Some(start.elapsed().as_millis() as u64)),
        _ => (false, None),
    }
}

pub(crate) fn parse_github_ssh_greeting(output: &str) -> (bool, Option<String>) {
    RE_GITHUB_GREETING
        .captures(output)
        .map_or((false, None), |cap| (true, Some(cap[1].to_string())))
}

pub fn test_github_ssh() -> GitHubSshTestResult {
    let (port22_ok, port22_latency_ms) = probe_ssh_banner("github.com", 22);
    let (port443_ok, port443_latency_ms) = probe_ssh_banner("ssh.github.com", 443);

    let ssh_out = Command::new("ssh")
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=4",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "git@github.com",
        ])
        .output();

    let raw_output = match ssh_out {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            format!("{}{}", stdout, stderr).trim().to_string()
        }
        Err(e) => format!("执行 ssh 测试失败: {}", e),
    };

    let (ssh_auth_ok, authenticated_user) = parse_github_ssh_greeting(&raw_output);

    let summary = if ssh_auth_ok {
        format!(
            "GitHub SSH 认证成功（账号 {}），SourceTree / Git 可正常推送代码！",
            authenticated_user.as_deref().unwrap_or("-")
        )
    } else if !port22_ok && port443_ok {
        "实测确认：当前代理节点阻断了 22 端口，但 ssh.github.com:443 通道畅通！请点击「一键切 443 修复」。"
            .to_string()
    } else if port443_ok {
        "ssh.github.com:443 通道可达，但本机 SSH 密钥认证未通过（请检查 ~/.ssh 密钥是否已添加到 GitHub）。"
            .to_string()
    } else {
        "22 与 443 端口当前均未收到 SSH 响应，请检查网络或代理节点状态。".to_string()
    };

    GitHubSshTestResult {
        port22_ok,
        port22_latency_ms,
        port443_ok,
        port443_latency_ms,
        ssh_auth_ok,
        authenticated_user,
        summary,
        raw_output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let d = env::temp_dir().join(format!("vb_ssh_{}_{}_{}", tag, std::process::id(), nanos));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_parse_github_ssh_config_variants() {
        assert_eq!(parse_github_ssh_config(""), (false, false, false));

        let custom_22 = "Host github.com\n  IdentityFile ~/.ssh/id_ed25519\n";
        assert_eq!(parse_github_ssh_config(custom_22), (false, true, false));

        let valid_443 = "Host github.com\n  HostName ssh.github.com\n  Port 443\n";
        assert_eq!(parse_github_ssh_config(valid_443), (true, true, false));
    }

    #[test]
    fn test_apply_preserves_identity_file_idempotently_and_reverts_cleanly() {
        let root = temp_dir("apply");
        let ssh_cfg = root.join(".ssh").join("config");
        let backups = root.join("backups");
        fs::create_dir_all(ssh_cfg.parent().unwrap()).unwrap();

        let original = "Host github.com\n  IdentityFile ~/.ssh/id_work\n\nHost gitlab.corp\n  User git\n";
        fs::write(&ssh_cfg, original).unwrap();

        // First apply
        let r1 = apply_github_ssh_443_at(&ssh_cfg, &backups).unwrap();
        assert!(r1.success);
        assert!(r1.backup_path.is_some());

        let status = inspect_github_ssh_at(&ssh_cfg);
        assert!(status.configured_443);
        assert!(status.has_managed_block);

        let content = fs::read_to_string(&ssh_cfg).unwrap();
        assert!(content.contains("IdentityFile ~/.ssh/id_work"));
        assert!(content.contains("Host gitlab.corp"));

        #[cfg(unix)]
        {
            let mode = fs::metadata(&ssh_cfg).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Second apply should be idempotent (single managed block) AND skip redundant backup
        let r2 = apply_github_ssh_443_at(&ssh_cfg, &backups).unwrap();
        assert!(r2.backup_path.is_none());
        let content2 = fs::read_to_string(&ssh_cfg).unwrap();
        assert_eq!(content2.matches(BLOCK_START).count(), 1);
        let bak_count = fs::read_dir(&backups).unwrap().count();
        assert_eq!(bak_count, 1);

        // Revert restores original cleanly
        let rev = revert_github_ssh_443_at(&ssh_cfg, &backups).unwrap();
        assert!(rev.success);
        assert_eq!(fs::read_to_string(&ssh_cfg).unwrap(), original);
        assert!(!inspect_github_ssh_at(&ssh_cfg).configured_443);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_parse_github_ssh_greeting() {
        let ok_msg = "Hi octocat! You've successfully authenticated, but GitHub does not provide shell access.";
        assert_eq!(
            parse_github_ssh_greeting(ok_msg),
            (true, Some("octocat".to_string()))
        );
        let err_msg = "Connection closed by 198.18.0.79 port 22";
        assert_eq!(parse_github_ssh_greeting(err_msg), (false, None));
    }

    #[test]
    fn test_preserves_top_level_global_include_and_rejects_unclosed_block() {
        let root = temp_dir("globals");
        let ssh_cfg = root.join(".ssh").join("config");
        let backups = root.join("backups");
        fs::create_dir_all(ssh_cfg.parent().unwrap()).unwrap();

        let original = "Include ~/.colima/ssh_config\nAddKeysToAgent yes\n\nHost devbox\n  HostName 10.0.0.2\n";
        fs::write(&ssh_cfg, original).unwrap();

        apply_github_ssh_443_at(&ssh_cfg, &backups).unwrap();
        let applied = fs::read_to_string(&ssh_cfg).unwrap();
        assert!(applied.starts_with("Include ~/.colima/ssh_config\nAddKeysToAgent yes\n\n# >>>"));
        assert!(applied.contains("Match all\n# <<<"));

        revert_github_ssh_443_at(&ssh_cfg, &backups).unwrap();
        assert_eq!(fs::read_to_string(&ssh_cfg).unwrap(), original);

        fs::write(&ssh_cfg, format!("{}\nHost github.com\nHost keep-me\n", BLOCK_START)).unwrap();
        assert!(revert_github_ssh_443_at(&ssh_cfg, &backups).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
