use super::agy_parser::parse_agy_usage_output;
use super::types::{GoogleAiAgyCliStatus, ParsedAgyUsageSnapshot};
use super::validation::validate_chrome_profile_dir;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;

const LOGIN_SESSION_TTL: Duration = Duration::from_secs(300);
pub(super) const AGY_AUTH_EXPIRED_MSG: &str = "AGY_AUTH_EXPIRED: 本地 agy 授权未登录或已过期，请重新授权";

#[derive(Debug, Clone)]
pub struct AgyNoBrowserLoginStart {
    pub session_id: String,
    pub auth_url: String,
    pub opened_chrome_profile: Option<String>,
}

struct PendingLoginSession {
    account_id: String, child: Child, stdin: Option<ChildStdin>,
    output_buf: Arc<Mutex<String>>, created_at: Instant,
}

impl PendingLoginSession {
    fn terminate(&mut self) { self.stdin.take(); let _ = self.child.kill(); let _ = self.child.wait(); }
}

pub(super) struct CmdOutput {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

fn pending_sessions() -> &'static Mutex<HashMap<String, PendingLoginSession>> {
    static SESSIONS: OnceLock<Mutex<HashMap<String, PendingLoginSession>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_session_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!("agy_{:x}_{:x}_{}", nanos, std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
}

pub fn sanitize_agy_account_id(account_id: &str) -> Result<String, String> {
    let t = account_id.trim();
    if t.is_empty() || t.len() > 64 {
        return Err("账号标识长度无效（需为 1 ~ 64 字符）".to_string());
    }
    if !t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return Err("账号标识仅允许字母、数字、下划线与连字符".to_string());
    }
    Ok(t.to_string())
}

fn ensure_agy_profile_dir(dir: &Path) -> Result<(), String> {
    if fs::symlink_metadata(dir).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return Err("安全拒绝：agy 隔离配置目录不允许为符号链接".to_string());
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建 agy 父级目录失败: {}", e))?;
        #[cfg(unix)]
        if parent.file_name().and_then(|n| n.to_str()) == Some(".zhihui-matrix") {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    fs::create_dir_all(dir).map_err(|e| format!("创建 agy 隔离目录失败: {}", e))?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| format!("设置 agy 隔离目录 0700 权限失败: {}", e))?; }
    Ok(())
}

pub fn agy_profiles_root_dir_with_override(override_dir: Option<&Path>) -> Result<PathBuf, String> {
    let root = if let Some(dir) = override_dir {
        dir.to_path_buf()
    } else if let Some(env_dir) = std::env::var("ZHIHUI_MATRIX_AGY_PROFILES_DIR").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        PathBuf::from(env_dir)
    } else {
        dirs::home_dir().ok_or_else(|| "无法定位当前用户主目录".to_string())?.join(".zhihui-matrix").join("agy-profiles")
    };
    ensure_agy_profile_dir(&root)?;
    Ok(root)
}

pub(super) fn agy_profile_dir_with_root(account_id: &str, override_root: Option<&Path>) -> Result<PathBuf, String> {
    let safe_id = sanitize_agy_account_id(account_id)?;
    let primary = agy_profiles_root_dir_with_override(override_root)?.join(&safe_id);
    if override_root.is_none() && !primary.exists() {
        if let Some(ext) = crate::app_paths::readonly_legacy_pulsedeck_dir()
            .map(|d| d.join("agy-profiles").join(&safe_id))
            .filter(|p| fs::symlink_metadata(p).map(|m| !m.file_type().is_symlink() && m.is_dir()).unwrap_or(false))
        {
            return Ok(ext);
        }
    }
    ensure_agy_profile_dir(&primary)?;
    Ok(primary)
}

pub fn agy_profile_dir_for_account(account_id: &str) -> Result<PathBuf, String> {
    agy_profile_dir_with_root(account_id, None)
}

fn candidate_agy_binaries(override_bin: Option<&Path>) -> Vec<PathBuf> {
    if let Some(bin) = override_bin { return vec![bin.to_path_buf()]; }
    let mut out = Vec::new();
    let mut push = |p: PathBuf| { if !out.contains(&p) { out.push(p); } };
    if let Some(b) = std::env::var("AGY_BIN").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        push(PathBuf::from(b));
    }
    if let Some(path_os) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_os) { push(dir.join("agy")); }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [".local/bin/agy", ".antigravity/bin/agy"] { push(home.join(rel)); }
    }
    for fixed in ["/opt/homebrew/bin/agy", "/usr/local/bin/agy", "/Applications/Antigravity.app/Contents/Resources/app/bin/agy"] {
        push(PathBuf::from(fixed));
    }
    out
}

pub fn detect_agy_cli_status_with_bin(override_bin: Option<&Path>) -> GoogleAiAgyCliStatus {
    for bin in candidate_agy_binaries(override_bin) {
        if !bin.is_file() { continue; }
        let Ok(out) = run_agy_cmd(&bin, &["--version"], None, Duration::from_secs(3)) else { continue };
        if !out.status.success() { continue; }
        let text = if out.stdout.trim().is_empty() { &out.stderr } else { &out.stdout };
        let version = text.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| {
            l.strip_prefix("agy ").or_else(|| l.strip_prefix("antigravity ")).unwrap_or(l)
                .chars().filter(|c| !c.is_control()).take(64).collect::<String>()
        }).filter(|s| !s.is_empty());
        let probe = super::agy_default::probe_default_agy_login_with_bin(Some(&bin));
        return GoogleAiAgyCliStatus {
            installed: true, binary_path: Some(bin.to_string_lossy().to_string()), version,
            supports_isolated_profile: true, default_logged_in: probe.is_some(),
            default_email_hint: probe.and_then(|p| p.email).map(|e| super::telemetry::mask_email_hint(&e)),
        };
    }
    GoogleAiAgyCliStatus::default()
}

pub fn detect_agy_cli_status() -> GoogleAiAgyCliStatus { detect_agy_cli_status_with_bin(None) }

pub(super) fn resolve_agy_bin(override_bin: Option<&Path>) -> Result<PathBuf, String> {
    candidate_agy_binaries(override_bin).into_iter().find(|b| b.is_file())
        .ok_or_else(|| "未检测到本地 agy CLI，请先安装 Antigravity / agy 命令行工具".to_string())
}

fn apply_isolated_agy_env(cmd: &mut Command, profile_dir: &Path) {
    cmd.env("HOME", profile_dir)
        .env("AGY_GEMINI_DIR", profile_dir)
        .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "true");
}

pub(super) fn run_agy_cmd(bin: &Path, args: &[&str], profile_dir: Option<&Path>, timeout: Duration) -> Result<CmdOutput, String> {
    let mut cmd = Command::new(bin);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = profile_dir { apply_isolated_agy_env(&mut cmd, dir); }
    let mut child = cmd.spawn().map_err(|e| format!("启动本地 agy 进程失败: {}", e))?;
    let (mut out_pipe, mut err_pipe) = (child.stdout.take(), child.stderr.take());
    let out_h = thread::spawn(move || { let mut s = String::new(); if let Some(ref mut r) = out_pipe { let _ = r.read_to_string(&mut s); } s });
    let err_h = thread::spawn(move || { let mut s = String::new(); if let Some(ref mut r) = err_pipe { let _ = r.read_to_string(&mut s); } s });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill(); let _ = child.wait();
                return Err(format!("本地 agy 命令执行超时（>{}s）", timeout.as_secs()));
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                let _ = child.kill(); let _ = child.wait();
                return Err(format!("等待 agy 子进程状态失败: {}", e));
            }
        }
    };
    Ok(CmdOutput { status, stdout: out_h.join().unwrap_or_default(), stderr: err_h.join().unwrap_or_default() })
}

fn reap_sessions_locked(map: &mut HashMap<String, PendingLoginSession>, kill_account_id: Option<&str>) {
    let ids: Vec<String> = map.iter()
        .filter(|(_, s)| s.created_at.elapsed() > LOGIN_SESSION_TTL || kill_account_id == Some(s.account_id.as_str()))
        .map(|(k, _)| k.clone()).collect();
    for id in ids { if let Some(mut s) = map.remove(&id) { s.terminate(); } }
}

fn validate_google_auth_url(raw: &str) -> Option<String> {
    if !raw.starts_with("https://") || raw.chars().any(|c| c.is_whitespace() || c.is_control()) { return None; }
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() { return None; }
    let host = parsed.host_str()?.to_ascii_lowercase();
    (host == "google.com" || host.ends_with(".google.com")).then(|| raw.to_string())
}

fn extract_google_auth_url_from_text(text: &str, include_tail: bool) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let count = if include_tail { lines.len() } else { lines.len().saturating_sub(1) };
    for line in lines.into_iter().take(count) {
        for tok in line.split_whitespace() {
            if let Some(pos) = tok.find("https://") {
                let cand = tok[pos..].trim_end_matches([')', ']', '>', '"', '\'', ',']);
                if let Some(valid) = validate_google_auth_url(cand) { return Some(valid); }
            }
        }
    }
    None
}

fn spawn_detached_browser(bin: &str, args: &[&str]) -> bool {
    Command::new(bin).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

fn open_auth_url_in_chrome_profile(auth_url: &str, profile: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        if !profile.is_empty() && Path::new("/Applications/Google Chrome.app").exists() {
            let p_arg = format!("--profile-directory={}", profile);
            if spawn_detached_browser("open", &["-na", "Google Chrome", "--args", &p_arg, auth_url]) {
                return Some(profile.to_string());
            }
        }
        let _ = spawn_detached_browser("open", &[auth_url]);
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !profile.is_empty() {
            let p_arg = format!("--profile-directory={}", profile);
            for bin in ["google-chrome", "google-chrome-stable", "chromium"] {
                if spawn_detached_browser(bin, &[&p_arg, auth_url]) { return Some(profile.to_string()); }
            }
        }
        let _ = spawn_detached_browser("xdg-open", &[auth_url]);
        None
    }
}

fn spawn_stream_collector<R: Read + Send + 'static>(mut reader: R, buf: Arc<Mutex<String>>, tx: mpsc::Sender<()>) {
    thread::spawn(move || {
        let mut chunk = [0u8; 512];
        while let Ok(n) = reader.read(&mut chunk) {
            if n == 0 { break; }
            if let Ok(mut g) = buf.lock() { if g.len() < 16_384 { g.push_str(&String::from_utf8_lossy(&chunk[..n])); } }
            let _ = tx.send(());
        }
    });
}

fn start_no_browser_login_inner(
    account_id: &str, chrome_profile_dir: &str, open_chrome_profile: bool,
    override_bin: Option<&Path>, override_root: Option<&Path>,
) -> Result<AgyNoBrowserLoginStart, String> {
    let safe_id = sanitize_agy_account_id(account_id)?;
    let validated_profile = validate_chrome_profile_dir(chrome_profile_dir)?;
    let bin = resolve_agy_bin(override_bin)?;
    let profile_dir = agy_profile_dir_with_root(&safe_id, override_root)?;
    if let Ok(mut map) = pending_sessions().lock() { reap_sessions_locked(&mut map, Some(&safe_id)); }

    let mut cmd = Command::new(&bin);
    cmd.args(["login", "--no-browser"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    apply_isolated_agy_env(&mut cmd, &profile_dir);

    let mut child = cmd.spawn().map_err(|e| format!("启动 agy login --no-browser 失败: {}", e))?;
    let stdin = child.stdin.take().ok_or_else(|| "无法打开 agy 授权子进程标准输入".to_string())?;
    let output_buf = Arc::new(Mutex::new(String::new()));
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() { spawn_stream_collector(out, Arc::clone(&output_buf), tx.clone()); }
    if let Some(err) = child.stderr.take() { spawn_stream_collector(err, Arc::clone(&output_buf), tx); }

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last_io_at = Instant::now();
    let auth_url = loop {
        let quiet = last_io_at.elapsed() >= Duration::from_millis(350);
        if let Some(url) = output_buf.lock().ok().and_then(|g| extract_google_auth_url_from_text(&g, quiet)) { break url; }
        if let Ok(Some(st)) = child.try_wait() {
            let tail = output_buf.lock().map(|g| summarize_msg(&g)).unwrap_or_default();
            return Err(format!("agy login 提前退出 (exit {:?}): {}", st.code(), tail));
        }
        if Instant::now() >= deadline {
            let _ = child.kill(); let _ = child.wait();
            return Err("等待本地 agy 生成 Google 授权链接超时（10s）".to_string());
        }
        if rx.recv_timeout(Duration::from_millis(120)).is_ok() { last_io_at = Instant::now(); }
    };

    let opened_chrome_profile = open_chrome_profile.then(|| open_auth_url_in_chrome_profile(&auth_url, &validated_profile)).flatten();
    let session_id = next_session_id();
    let mut map = pending_sessions().lock().map_err(|_| "agy 授权会话锁异常".to_string())?;
    map.insert(session_id.clone(), PendingLoginSession {
        account_id: safe_id, child, stdin: Some(stdin), output_buf, created_at: Instant::now(),
    });
    Ok(AgyNoBrowserLoginStart { session_id, auth_url, opened_chrome_profile })
}

pub fn start_agy_no_browser_login(account_id: &str, chrome_profile_dir: &str, open_chrome_profile: bool) -> Result<AgyNoBrowserLoginStart, String> {
    start_no_browser_login_inner(account_id, chrome_profile_dir, open_chrome_profile, None, None)
}

pub fn submit_agy_no_browser_code(account_id: &str, session_id: &str, code: &str) -> Result<(), String> {
    let safe_id = sanitize_agy_account_id(account_id)?;
    let (sid, trimmed_code) = (session_id.trim(), code.trim());
    if sid.is_empty() { return Err("授权会话 ID 不能为空".to_string()); }
    if trimmed_code.is_empty() || trimmed_code.len() > 512 || trimmed_code.chars().any(|c| c.is_control()) {
        return Err("授权码格式无效（需为非空且不超过 512 字符的无控制符文本）".to_string());
    }

    let mut session = {
        let mut map = pending_sessions().lock().map_err(|_| "agy 授权会话锁异常".to_string())?;
        reap_sessions_locked(&mut map, None);
        match map.get(sid) {
            None => return Err("授权会话不存在或已过期，请重新发起免切号授权".to_string()),
            Some(s) if s.account_id != safe_id => return Err("授权会话与当前订阅账号不匹配".to_string()),
            Some(_) => map.remove(sid).unwrap(),
        }
    };

    if let Some(mut stdin) = session.stdin.take() {
        stdin.write_all(format!("{}\n", trimmed_code).as_bytes()).and_then(|_| stdin.flush()).map_err(|e| {
            session.terminate();
            format!("向本地 agy 进程写入授权码失败: {}", e)
        })?;
    }

    let start = Instant::now();
    loop {
        match session.child.try_wait() {
            Ok(Some(st)) => {
                thread::sleep(Duration::from_millis(20));
                if st.success() { return Ok(()); }
                let detail = session.output_buf.lock().map(|g| summarize_msg(&g)).unwrap_or_default();
                return Err(format!("agy 授权校验未通过 (exit {:?}): {}", st.code(), detail));
            }
            Ok(None) if start.elapsed() >= Duration::from_secs(25) => {
                session.terminate();
                return Err("等待本地 agy 完成授权交换超时（25s），请重试".to_string());
            }
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                session.terminate();
                return Err(format!("查询 agy 授权子进程状态失败: {}", e));
            }
        }
    }
}

pub fn cancel_agy_login_session(session_id: &str) -> Result<(), String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty() { return Ok(()); }
    let removed = {
        let mut map = pending_sessions().lock().map_err(|_| "agy 授权会话锁异常".to_string())?;
        reap_sessions_locked(&mut map, None);
        map.remove(trimmed)
    };
    if let Some(mut s) = removed { s.terminate(); }
    Ok(())
}

pub fn run_agy_browser_login_blocking(account_id: &str) -> Result<(), String> {
    let safe_id = sanitize_agy_account_id(account_id)?;
    if let Ok(mut map) = pending_sessions().lock() { reap_sessions_locked(&mut map, Some(&safe_id)); }
    let bin = resolve_agy_bin(None)?;
    let profile_dir = agy_profile_dir_for_account(&safe_id)?;
    let out = run_agy_cmd(&bin, &["login"], Some(&profile_dir), Duration::from_secs(180))?;
    if out.status.success() { Ok(()) }
    else { Err(format!("默认浏览器 agy 授权未完成: {}", summarize_msg(&format!("{}\n{}", out.stdout, out.stderr)))) }
}

pub fn fetch_agy_account_usage_with_bin(
    account_id: &str, override_bin: Option<&Path>, override_profiles_root: Option<&Path>,
) -> Result<ParsedAgyUsageSnapshot, String> {
    let safe_id = sanitize_agy_account_id(account_id)?;
    let bin = resolve_agy_bin(override_bin)?;
    let profile_dir = agy_profile_dir_with_root(&safe_id, override_profiles_root)?;

    let mut out = run_agy_cmd(&bin, &["--no-server", "usage", "--json"], Some(&profile_dir), Duration::from_secs(20))?;
    if !out.status.success() && !is_auth_expired_output(&format!("{}\n{}", out.stdout, out.stderr)) {
        out = run_agy_cmd(&bin, &["usage", "--json"], Some(&profile_dir), Duration::from_secs(18))?;
    }
    if !out.status.success() && is_unknown_usage_subcommand(&format!("{}\n{}", out.stdout, out.stderr)) {
        out = run_agy_cmd(&bin, &["-p", "/usage", "--output-format", "json"], Some(&profile_dir), Duration::from_secs(18))?;
    }

    let combined = format!("{}\n{}", out.stdout, out.stderr);
    if !out.status.success() {
        if is_auth_expired_output(&combined) { return Err(AGY_AUTH_EXPIRED_MSG.to_string()); }
        return Err(format!("本地 agy 配额查询失败: {}", summarize_msg(&combined)));
    }
    let payload = if out.stdout.trim().is_empty() { &combined } else { &out.stdout };
    let mut snap = parse_agy_usage_output(payload).map_err(|err| if is_auth_expired_output(&combined) { AGY_AUTH_EXPIRED_MSG.to_string() } else { err })?;
    super::agy_isolated_scan::enrich_snapshot_with_agy_credits(&bin, Some(&profile_dir), &mut snap);
    Ok(snap)
}

pub fn fetch_agy_account_usage(account_id: &str) -> Result<ParsedAgyUsageSnapshot, String> {
    fetch_agy_account_usage_with_bin(account_id, None, None)
}

pub fn logout_and_remove_agy_profile(account_id: &str) -> Result<(), String> {
    logout_and_remove_profile_inner(account_id, None, None)
}

fn logout_and_remove_profile_inner(account_id: &str, override_bin: Option<&Path>, override_root: Option<&Path>) -> Result<(), String> {
    let safe_id = sanitize_agy_account_id(account_id)?;
    if let Ok(mut map) = pending_sessions().lock() { reap_sessions_locked(&mut map, Some(&safe_id)); }
    let profile_dir = agy_profiles_root_dir_with_override(override_root)?.join(&safe_id);
    if let Ok(meta) = fs::symlink_metadata(&profile_dir) {
        if meta.file_type().is_symlink() {
            fs::remove_file(&profile_dir).map_err(|e| format!("移除异常符号链接失败: {}", e))?;
            return Ok(());
        }
        if let Ok(bin) = resolve_agy_bin(override_bin) {
            let _ = run_agy_cmd(&bin, &["logout"], Some(&profile_dir), Duration::from_secs(4));
        }
        fs::remove_dir_all(&profile_dir).map_err(|e| format!("清理本地 agy 隔离目录失败: {}", e))?;
    }
    Ok(())
}

pub(super) fn is_unknown_usage_subcommand(text: &str) -> bool {
    let l = text.to_ascii_lowercase();
    l.contains("usage") && ["unknown command", "unrecognized", "unknown argument", "unknown option", "unknown flag", "invalid subcommand", "no such subcommand", "unexpected argument", "not a valid command"].iter().any(|k| l.contains(k))
}

pub(super) fn is_auth_expired_output(text: &str) -> bool {
    let l = text.to_ascii_lowercase();
    ["not logged in", "login required", "unauthenticated", "token expired", "please login", "please log in", "sign in", "invalid_grant", "authentication required"].iter().any(|k| l.contains(k))
}

pub(super) fn summarize_msg(raw: &str) -> String {
    raw.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("https://"))
        .unwrap_or("无详细输出").chars().filter(|c| !c.is_control()).take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_account_ids_and_google_oauth_urls() {
        assert_eq!(sanitize_agy_account_id(" google-pro_01 ").unwrap(), "google-pro_01");
        assert!(sanitize_agy_account_id("").is_err() && sanitize_agy_account_id("../escape").is_err() && sanitize_agy_account_id(&"a".repeat(65)).is_err());
        for ok in ["https://accounts.google.com/o/oauth2/v2/auth?client_id=abc", "https://google.com/device"] {
            assert!(validate_google_auth_url(ok).is_some(), "expected valid: {}", ok);
        }
        for bad in ["http://accounts.google.com/o/oauth2/auth", "https://accounts.google.com.evil.example/auth", "https://notgoogle.com/auth", "https://user@accounts.google.com/auth"] {
            assert!(validate_google_auth_url(bad).is_none(), "expected invalid: {}", bad);
        }
    }

    #[cfg(unix)]
    #[test]
    fn mock_agy_cli_end_to_end_login_usage_fallback_and_cleanup() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("zhihui_matrix_agy_cli_test_{}", next_session_id()));
        let profiles = base.join("profiles");
        fs::create_dir_all(&base).unwrap();
        let script = base.join("mock-agy");
        let body = concat!(
            "#!/usr/bin/env bash\nset -e\n",
            "if [ \"$1\" = \"--version\" ]; then echo \"agy 1.9.4\"; exit 0; fi\n",
            "if [ -z \"$AGY_GEMINI_DIR\" ] || [ \"$AGY_CLI_FORCE_FILE_TOKEN_STORAGE\" != \"true\" ]; then echo \"missing env\" >&2; exit 2; fi\n",
            "if [ \"$1\" = \"login\" ] && [ \"$2\" = \"--no-browser\" ]; then echo \"Open URL: https://accounts.google.com/o/oauth2/v2/auth?client_id=mock\"; read -r CODE; [ \"$CODE\" = \"VALID_CODE_123\" ] && touch \"$AGY_GEMINI_DIR/.ready\" && exit 0; echo \"bad code\" >&2; exit 1; fi\n",
            "if [ \"$1\" = \"usage\" ]; then [ ! -f \"$AGY_GEMINI_DIR/.ready\" ] && echo \"Error: Not logged in. Please sign in.\" >&2 && exit 1; [ -f \"$AGY_GEMINI_DIR/.legacy\" ] && echo \"unknown command: usage\" >&2 && exit 1; echo '{\"plan\":\"Google AI Pro\",\"buckets\":[{\"id\":\"gemini-5h\",\"window\":\"5h\",\"remaining_fraction\":0.88,\"reset_time\":\"2027-05-01T10:00:00Z\"},{\"id\":\"3p-weekly\",\"window\":\"7d\",\"remaining_fraction\":1.0,\"reset_time\":\"1970-01-01T00:00:00Z\"}]}'; exit 0; fi\n",
            "if [ \"$1\" = \"-p\" ]; then echo '{\"buckets\":[{\"id\":\"gemini-5h\",\"window\":\"5h\",\"remainingFraction\":0.61,\"resetTime\":\"2027-05-01T12:00:00Z\"}]}'; exit 0; fi\n",
            "if [ \"$1\" = \"logout\" ]; then rm -f \"$AGY_GEMINI_DIR/.ready\"; exit 0; fi\nexit 1\n"
        );
        fs::write(&script, body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let st = detect_agy_cli_status_with_bin(Some(&script));
        assert!(st.installed && st.supports_isolated_profile && st.version.as_deref() == Some("1.9.4"));
        assert!(fetch_agy_account_usage_with_bin("acc-1", Some(&script), Some(&profiles)).unwrap_err().starts_with("AGY_AUTH_EXPIRED:"));

        let login = start_no_browser_login_inner("acc-1", "Profile 2", false, Some(&script), Some(&profiles)).unwrap();
        assert!(login.auth_url.starts_with("https://accounts.google.com/"));
        submit_agy_no_browser_code("acc-1", &login.session_id, "VALID_CODE_123").unwrap();

        let snap = fetch_agy_account_usage_with_bin("acc-1", Some(&script), Some(&profiles)).unwrap();
        assert_eq!((snap.primary_remaining_pct, snap.secondary_resets_at), (Some(88.0), None));

        fs::write(profiles.join("acc-1/.legacy"), "1").unwrap();
        let snap_fb = fetch_agy_account_usage_with_bin("acc-1", Some(&script), Some(&profiles)).unwrap();
        assert_eq!(snap_fb.primary_remaining_pct, Some(61.0));

        logout_and_remove_profile_inner("acc-1", Some(&script), Some(&profiles)).unwrap();
        assert!(!profiles.join("acc-1").exists());
        let _ = fs::remove_dir_all(&base);
    }
}
