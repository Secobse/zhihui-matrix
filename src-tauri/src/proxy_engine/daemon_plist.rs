use super::{DAEMON_LABEL, ROOT_APP_SUPPORT_DIR, ROOT_CONCORD_DIR, ROOT_PLIST_PATH};
use crate::proxy_engine::nethelper::build_nethelper_deploy_clause;
use std::path::Path;

/// 128 MiB memory ceiling passed to Concord's native `--memory-watchdog` so idle buffers are reclaimed.
pub const CONCORD_MEMORY_LIMIT_BYTES: u64 = 134_217_728;

/// Strict POSIX single-quote escaping for interpolating paths into privileged shell commands.
/// Rejects NUL/CR/LF control characters so interpolated arguments can never break command lines.
pub fn posix_single_quote(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("路径参数不能为空".to_string());
    }
    if raw.chars().any(|c| matches!(c, '\0' | '\n' | '\r')) {
        return Err("路径参数包含非法控制字符".to_string());
    }
    Ok(format!("'{}'", raw.replace('\'', "'\\''")))
}

/// Boot/crash-recovery baseline `-c safe-idle.yaml`:
/// Note: NEVER use Rust trailing-backslash line continuations here, as Rust strips leading
/// indentation spaces on continued lines and would flatten `enable: false` into duplicate root keys!
pub fn render_safe_idle_yaml(mixed_port: u16, controller_port: u16, secret: &str) -> String {
    [
        format!("mixed-port: {mixed_port}"),
        "allow-lan: false".to_string(),
        "mode: direct".to_string(),
        "log-level: warning".to_string(),
        "ipv6: false".to_string(),
        format!("external-controller: 127.0.0.1:{controller_port}"),
        format!("secret: \"{secret}\""),
        "dns:".to_string(),
        "  enable: false".to_string(),
        "tun:".to_string(),
        "  enable: false".to_string(),
        "proxies: []".to_string(),
        "proxy-groups: []".to_string(),
        "rules:".to_string(),
        "  - MATCH,DIRECT".to_string(),
        String::new(),
    ]
    .join("\n")
}

/// In-memory idle sleep config pushed on user "Off" or full quit (`⌘Q`):
/// Releases `utun`, ephemeral DNS, `mixed-port` (`0`), and outbound proxy memory while
/// preserving `external-controller` + `secret` for instant passwordless wake-up.
pub fn render_idle_sleep_yaml(controller_port: u16, secret: &str) -> String {
    render_safe_idle_yaml(0, controller_port, secret)
}

pub fn render_daemon_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{dir}/concord</string>
    <string>run</string>
    <string>-d</string>
    <string>{dir}/workdir</string>
    <string>-c</string>
    <string>{dir}/workdir/safe-idle.yaml</string>
    <string>--memory-watchdog</string>
    <string>--memory-limit</string>
    <string>{mem_limit}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ThrottleInterval</key>
  <integer>3</integer>
  <key>StandardOutPath</key>
  <string>/var/log/zhihui-matrix-concord.log</string>
  <key>StandardErrorPath</key>
  <string>/var/log/zhihui-matrix-concord.log</string>
</dict>
</plist>
"#,
        label = DAEMON_LABEL,
        dir = ROOT_CONCORD_DIR,
        mem_limit = CONCORD_MEMORY_LIMIT_BYTES,
    )
}

#[cfg(test)]
pub(crate) fn build_daemon_deploy_shell_script(
    user_bin: &Path,
    reuse_existing_root_bin: bool,
    user_workdir: &Path,
    staged_idle: &Path,
    staged_plist: &Path,
) -> Result<String, String> {
    build_full_daemon_stack_script(
        user_bin,
        reuse_existing_root_bin,
        user_workdir,
        staged_idle,
        staged_plist,
        None,
    )
}

pub(super) fn build_full_daemon_stack_script(
    user_bin: &Path,
    reuse_existing_root_bin: bool,
    user_workdir: &Path,
    staged_idle: &Path,
    staged_plist: &Path,
    nethelper_bundle: Option<(&Path, &Path, &Path)>,
) -> Result<String, String> {
    let q_rparent = posix_single_quote(ROOT_APP_SUPPORT_DIR)?;
    let q_root = posix_single_quote(ROOT_CONCORD_DIR)?;
    let q_rwork = posix_single_quote(&format!("{}/workdir", ROOT_CONCORD_DIR))?;
    let q_rbin = posix_single_quote(&format!("{}/concord", ROOT_CONCORD_DIR))?;
    let q_ridle = posix_single_quote(&format!("{}/workdir/safe-idle.yaml", ROOT_CONCORD_DIR))?;
    let q_rplist = posix_single_quote(ROOT_PLIST_PATH)?;
    let q_uwork = posix_single_quote(&user_workdir.to_string_lossy())?;
    let q_sidle = posix_single_quote(&staged_idle.to_string_lossy())?;
    let q_splist = posix_single_quote(&staged_plist.to_string_lossy())?;

    let copy_bin_clause = if reuse_existing_root_bin {
        String::new()
    } else {
        let q_ubin = posix_single_quote(&user_bin.to_string_lossy())?;
        format!("cp -f {ubin} {rbin}; ", ubin = q_ubin, rbin = q_rbin)
    };

    let helper_clause = if let Some((src_cli, staged_sec, staged_nh_plist)) = nethelper_bundle {
        build_nethelper_deploy_clause(src_cli, staged_sec, staged_nh_plist)?
    } else {
        String::new()
    };

    Ok(format!(
        "set -e; \
         mkdir -p {rwork}; \
         chown root:wheel {rparent}; \
         chown -R root:wheel {root}; \
         chmod 0755 {rparent} {root} {rwork}; \
         {copy_bin}\
         chown root:wheel {rbin}; \
         chmod 0755 {rbin}; \
         xattr -d com.apple.quarantine {rbin} 2>/dev/null || true; \
         codesign --verify --strict {rbin} >/dev/null 2>&1 || codesign --force --sign - {rbin}; \
         for g in Country.mmdb geoip.metadb ASN.mmdb GeoSite.dat; do \
           if [ -f {uwork}/\"$g\" ]; then \
             cp -f {uwork}/\"$g\" {rwork}/\"$g\"; \
             chown root:wheel {rwork}/\"$g\"; \
             chmod 0644 {rwork}/\"$g\"; \
           fi; \
         done; \
         cp -f {sidle} {ridle}; \
         chown root:wheel {ridle}; \
         chmod 0600 {ridle}; \
         cp -f {splist} {rplist}; \
         chown root:wheel {rplist}; \
         chmod 0644 {rplist}; \
         : > /var/log/zhihui-matrix-concord.log; \
         if launchctl print system/{label} >/dev/null 2>&1; then \
           launchctl bootout system/{label} 2>/dev/null || true; \
           for _i in 1 2 3 4 5 6 7 8 9 10; do \
             launchctl print system/{label} >/dev/null 2>&1 || break; \
             sleep 0.1; \
           done; \
         fi; \
         launchctl bootstrap system {rplist}; \
         launchctl kickstart system/{label} 2>/dev/null || true; \
         {helper}",
        rparent = q_rparent,
        root = q_root,
        rwork = q_rwork,
        rbin = q_rbin,
        copy_bin = copy_bin_clause,
        uwork = q_uwork,
        sidle = q_sidle,
        ridle = q_ridle,
        splist = q_splist,
        rplist = q_rplist,
        label = DAEMON_LABEL,
        helper = helper_clause,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_daemon_plist_enables_memory_watchdog_and_clean_sigterm_sleep() {
        let plist = render_daemon_plist();
        assert!(plist.contains("<string>--memory-watchdog</string>"));
        assert!(plist.contains("<string>--memory-limit</string>"));
        assert!(plist.contains("<string>134217728</string>"));
        assert!(plist.contains("<key>KeepAlive</key>\n  <dict>\n    <key>SuccessfulExit</key>\n    <false/>\n  </dict>"));
        assert!(!plist.contains("<key>KeepAlive</key>\n  <true/>"));
    }
}
