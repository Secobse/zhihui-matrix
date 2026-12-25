use crate::models::{
    default_private_cidrs, ApplyResult, BridgeConfig, ConfigPreview, TailscaleStatus,
};
use crate::proxy_engine::active_engine::is_native_concord_active;
use crate::proxy_engine::lifecycle::synthesize_validate_and_reload_running;
use crate::proxy_engine::synthesizer::resolve_static_intranet_dns;
use crate::proxy_engine::sysproxy::enable_system_proxy_for_all_physical;
use crate::proxy_engine::types::{
    load_engine_state, save_engine_state, save_shared_bridge_config,
};
use crate::security::{validate_and_normalize_domain, validate_bridge_config};
use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::Command;

pub const TAILSCALE_DOMAINS: [&str; 3] = ["tailscale.com", "tailscale.io", "ts.net"];
pub const TAILSCALE_CIDR_V4: &str = "100.64.0.0/10";
pub const TAILSCALE_CIDR_V6: &str = "fd7a:115c:a1e0::/48";

/// Normalizes and deduplicates domain inputs while rejecting rule-injection payloads.
pub fn clean_domains(domains: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in domains {
        if let Ok(d) = validate_and_normalize_domain(raw) {
            if seen.insert(d.clone()) {
                out.push(d);
            }
        }
    }
    out
}

/// Checks whether a normalized domain belongs to Tailscale control plane or MagicDNS (`*.ts.net`).
pub fn is_tailscale_managed_domain(domain: &str) -> bool {
    let clean = domain
        .trim()
        .trim_start_matches("*.")
        .trim_start_matches("+.")
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    TAILSCALE_DOMAINS
        .iter()
        .any(|root| clean == *root || clean.ends_with(&format!(".{}", root)))
}

pub fn is_tailscale_cgnat_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (o[1] & 0xC0) == 64
}

/// Fast filesystem check for whether Tailscale is installed on this host.
pub fn is_tailscale_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        if Path::new("/Applications/Tailscale.app").exists()
            || Path::new("/opt/homebrew/bin/tailscale").exists()
            || Path::new("/usr/local/bin/tailscale").exists()
        {
            return true;
        }
        if let Some(home) = dirs::home_dir() {
            if home
                .join("Library/Group Containers/io.tailscale.ipn.macos")
                .exists()
            {
                return true;
            }
        }
        false
    }

    #[cfg(target_os = "linux")]
    {
        Path::new("/usr/bin/tailscale").exists()
            || Path::new("/usr/sbin/tailscaled").exists()
            || Path::new("/var/run/tailscale/tailscaled.sock").exists()
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

/// Parses `ifconfig` output to detect an active `utun*` or `tailscale*` tunnel carrying a
/// Tailscale CGNAT (`100.64.0.0/10`) IPv4 address.
pub fn parse_tailscale_utun_from_ifconfig(raw: &str) -> Option<(String, String)> {
    let mut current_iface: Option<String> = None;
    let mut iface_up = false;

    for line in raw.lines() {
        if !line.starts_with('\t') && !line.starts_with(' ') {
            if let Some((head, rest)) = line.split_once(':') {
                let name = head.trim();
                if name.starts_with("utun") || name.starts_with("tailscale") {
                    current_iface = Some(name.to_string());
                    iface_up = rest.contains("UP");
                } else {
                    current_iface = None;
                    iface_up = false;
                }
            }
            continue;
        }

        let Some(iface) = current_iface.as_ref() else {
            continue;
        };
        if !iface_up {
            continue;
        }
        let trimmed = line.trim();
        if let Some(after_inet) = trimmed.strip_prefix("inet ") {
            let ip_token = after_inet
                .split_whitespace()
                .next()
                .unwrap_or("")
                .split('/')
                .next()
                .unwrap_or("");
            if let Ok(v4) = ip_token.parse::<Ipv4Addr>() {
                if is_tailscale_cgnat_ipv4(v4) {
                    return Some((iface.clone(), v4.to_string()));
                }
            }
        }
    }
    None
}

/// Zero-blocking runtime detection of Tailscale installation and active tunnel connectivity.
pub fn detect_tailscale_status() -> TailscaleStatus {
    let installed_on_disk = is_tailscale_installed();
    let active_utun = Command::new("ifconfig")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_tailscale_utun_from_ifconfig(&String::from_utf8_lossy(&o.stdout)));

    if let Some((iface, ipv4)) = active_utun {
        TailscaleStatus {
            installed: true,
            running: true,
            ipv4: Some(ipv4),
            interface: Some(iface),
        }
    } else {
        TailscaleStatus {
            installed: installed_on_disk,
            running: false,
            ipv4: None,
            interface: None,
        }
    }
}

/// Splits effective CIDRs into `(ipv4, ipv6)` lists, deduplicated in order,
/// always preserving RFC1918 private CIDRs and appending Tailscale CGNAT/ULA when enabled.
pub fn split_effective_cidrs(
    base_cidrs: &[String],
    tailscale_coexistence: bool,
) -> (Vec<String>, Vec<String>) {
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    let mut seen_v4 = HashSet::new();
    let mut seen_v6 = HashSet::new();

    for builtin in default_private_cidrs() {
        if seen_v4.insert(builtin.clone()) {
            v4.push(builtin);
        }
    }

    for raw in base_cidrs {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains(':') {
            let key = trimmed.to_ascii_lowercase();
            if seen_v6.insert(key) {
                v6.push(trimmed.to_string());
            }
        } else if seen_v4.insert(trimmed.to_string()) {
            v4.push(trimmed.to_string());
        }
    }

    if tailscale_coexistence {
        if seen_v4.insert(TAILSCALE_CIDR_V4.to_string()) {
            v4.push(TAILSCALE_CIDR_V4.to_string());
        }
        if seen_v6.insert(TAILSCALE_CIDR_V6.to_ascii_lowercase()) {
            v6.push(TAILSCALE_CIDR_V6.to_string());
        }
    }

    (v4, v6)
}

/// Returns the combined `tun.route-exclude-address` CIDR list (IPv4 + IPv6).
pub fn effective_tun_exclude_cidrs(
    base_cidrs: &[String],
    tailscale_coexistence: bool,
) -> Vec<String> {
    let (mut v4, v6) = split_effective_cidrs(base_cidrs, tailscale_coexistence);
    v4.extend(v6);
    v4
}

pub fn effective_tailscale_domains(tailscale_coexistence: bool) -> Vec<String> {
    if tailscale_coexistence {
        TAILSCALE_DOMAINS.iter().map(|d| (*d).to_string()).collect()
    } else {
        vec![]
    }
}

/// Builds the full list of top-priority DIRECT rules for Concord synthesis.
pub fn effective_direct_rules(
    internal_domains: &[String],
    base_cidrs: &[String],
    tailscale_coexistence: bool,
) -> Vec<String> {
    let mut rules = Vec::new();
    let mut seen = HashSet::new();

    for d in internal_domains {
        if tailscale_coexistence && is_tailscale_managed_domain(d) {
            continue;
        }
        let rule = format!("DOMAIN-SUFFIX,{},DIRECT", d);
        if seen.insert(rule.clone()) {
            rules.push(rule);
        }
    }
    if tailscale_coexistence {
        for d in TAILSCALE_DOMAINS {
            let rule = format!("DOMAIN-SUFFIX,{},DIRECT", d);
            if seen.insert(rule.clone()) {
                rules.push(rule);
            }
        }
    }

    let (v4, v6) = split_effective_cidrs(base_cidrs, tailscale_coexistence);
    for c in v4 {
        let rule = format!("IP-CIDR,{},DIRECT,no-resolve", c);
        if seen.insert(rule.clone()) {
            rules.push(rule);
        }
    }
    for c6 in v6 {
        let rule = format!("IP-CIDR6,{},DIRECT,no-resolve", c6);
        if seen.insert(rule.clone()) {
            rules.push(rule);
        }
    }

    rules
}

/// Builds `fake-ip-filter` wildcard patterns (`+.domain`) for internal + optional Tailscale domains.
pub fn effective_fake_ip_filter_patterns(
    internal_domains: &[String],
    tailscale_coexistence: bool,
) -> Vec<String> {
    let mut patterns = Vec::new();
    let mut seen = HashSet::new();
    for d in internal_domains {
        if tailscale_coexistence && is_tailscale_managed_domain(d) {
            continue;
        }
        let pat = format!("+.{}", d);
        if seen.insert(pat.clone()) {
            patterns.push(pat);
        }
    }
    if tailscale_coexistence {
        for d in TAILSCALE_DOMAINS {
            let pat = format!("+.{}", d);
            if seen.insert(pat.clone()) {
                patterns.push(pat);
            }
        }
    }
    patterns
}

/// Generates a clean preview of the Concord native YAML split-horizon rules and terminal `NO_PROXY`.
pub fn generate_native_bridge_preview(
    cfg: &BridgeConfig,
    detected_dhcp_dns: &[String],
) -> ConfigPreview {
    let domains: Vec<String> = clean_domains(&cfg.internal_domains)
        .into_iter()
        .filter(|d| !(cfg.tailscale_coexistence && is_tailscale_managed_domain(d)))
        .collect();
    let cidrs: Vec<String> = cfg
        .exclude_cidrs
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let effective_cidrs = effective_tun_exclude_cidrs(&cidrs, cfg.tailscale_coexistence);
    let fake_ip_filters = effective_fake_ip_filter_patterns(&domains, cfg.tailscale_coexistence);
    let direct_rules = effective_direct_rules(&domains, &cidrs, cfg.tailscale_coexistence);
    let intranet_dns = resolve_static_intranet_dns(cfg, detected_dhcp_dns);

    let mut lines = Vec::new();
    lines.push("# 智绘矩阵 Concord 原生内网与环境兼容合成摘要".to_string());
    lines.push("dns:".to_string());
    lines.push(format!("  use-system-hosts: {}", cfg.use_system_hosts));
    lines.push("  fake-ip-filter:".to_string());
    lines.push("    - +.lan".to_string());
    lines.push("    - +.local".to_string());
    for pat in &fake_ip_filters {
        lines.push(format!("    - {}", pat));
    }
    if !domains.is_empty() && !intranet_dns.is_empty() {
        lines.push("  nameserver-policy:".to_string());
        let dns_inline = format!("[{}]", intranet_dns.join(", "));
        for d in &domains {
            lines.push(format!("    '+.{}': {}", d, dns_inline));
        }
    }
    lines.push("tun:".to_string());
    lines.push("  route-exclude-address:".to_string());
    for c in &effective_cidrs {
        lines.push(format!("    - {}", c));
    }
    lines.push("rules:".to_string());
    for r in &direct_rules {
        lines.push(format!("  - {}", r));
    }

    let mut no_proxy_items = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    no_proxy_items.extend(effective_cidrs);
    for d in &domains {
        no_proxy_items.push(format!(".{}", d));
    }
    for d in effective_tailscale_domains(cfg.tailscale_coexistence) {
        let pat = format!(".{}", d);
        if !no_proxy_items.contains(&pat) {
            no_proxy_items.push(pat);
        }
    }
    let no_proxy_export = format!("export NO_PROXY=\"{}\"", no_proxy_items.join(","));

    ConfigPreview {
        concord_yaml_snippet: lines.join("\n"),
        no_proxy_export,
    }
}

/// Persists validated native Concord split-horizon config (`~/.zhihui-matrix/proxy/bridge_config.json`)
/// and zero-downtime hot-reloads Concord (+ macOS sysproxy Bypass) if currently active.
pub fn apply_native_bridge_config(cfg: &BridgeConfig) -> Result<ApplyResult, String> {
    let sanitized = validate_bridge_config(cfg)?;
    save_shared_bridge_config(&sanitized)?;

    if is_native_concord_active() {
        let reload_msg = synthesize_validate_and_reload_running()?;
        let _ = sync_system_proxy_bypass(&sanitized);
        Ok(ApplyResult {
            success: true,
            reloaded: true,
            message: format!("原生分流策略已保存，{}", reload_msg),
        })
    } else {
        Ok(ApplyResult {
            success: true,
            reloaded: false,
            message: "已保存至 Concord 原生分流策略（将在启用 Concord 引擎时自动合成生效）"
                .to_string(),
        })
    }
}

/// Re-applies the macOS system-proxy bypass list (intranet suffixes / CIDRs / Tailscale) while the
/// native engine owns the system proxy (both `sysproxy` and `tun` modes set it).
pub fn sync_system_proxy_bypass(cfg: &BridgeConfig) -> Result<(), String> {
    let state = load_engine_state();
    if state.owner != "native" || state.access_mode == "off" {
        return Ok(());
    }
    let (touched, orig_bypass) = enable_system_proxy_for_all_physical(
        state.mixed_port,
        &cfg.internal_domains,
        &cfg.exclude_cidrs,
        cfg.tailscale_coexistence,
        &state.original_bypass_by_service,
    )?;
    let mut next_state = state;
    next_state.touched_services = touched;
    next_state.original_bypass_by_service = orig_bypass;
    save_engine_state(&next_state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_cidrs_appends_tailscale_and_preserves_rfc1918_without_duplicates() {
        let base = vec!["100.64.0.0/10".to_string(), "100.120.0.0/16".to_string()];
        let (v4, v6) = split_effective_cidrs(&base, true);
        assert_eq!(
            v4,
            vec![
                "10.0.0.0/8",
                "172.16.0.0/12",
                "192.168.0.0/16",
                "100.64.0.0/10",
                "100.120.0.0/16",
            ]
        );
        assert_eq!(v6, vec!["fd7a:115c:a1e0::/48"]);
    }

    #[test]
    fn parse_tailscale_utun_detects_active_cgnat_tunnel() {
        let sample = r#"lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384
	inet 127.0.0.1 netmask 0xff000000
utun4: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1500
	inet 198.18.0.1 --> 198.18.0.1 netmask 0xffff0000
utun8: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1280
	inet 100.82.27.114 --> 100.82.27.114 netmask 0xffffffff
	inet6 fd7a:115c:a1e0::1234 prefixlen 128
"#;
        assert_eq!(
            parse_tailscale_utun_from_ifconfig(sample),
            Some(("utun8".to_string(), "100.82.27.114".to_string()))
        );
        assert_eq!(
            parse_tailscale_utun_from_ifconfig(
                "utun4: flags=8051<UP>\n\tinet 198.18.0.1 netmask 0xffff0000\n"
            ),
            None
        );
    }

    #[test]
    fn tailscale_domains_isolated_from_intranet_nameserver_policy_in_preview() {
        assert!(is_tailscale_managed_domain("login.tailscale.com"));
        assert!(is_tailscale_managed_domain("dev-box.tail123.ts.net"));
        assert!(!is_tailscale_managed_domain("assets.xgoing.cc"));

        let cfg = BridgeConfig {
            internal_domains: vec![
                "assets.xgoing.cc".to_string(),
                "login.tailscale.com".to_string(),
            ],
            dns_mode: "dhcp".to_string(),
            internal_dns: vec![],
            dhcp_interface: "en0".to_string(),
            exclude_cidrs: default_private_cidrs(),
            use_system_hosts: true,
            tailscale_coexistence: true,
        };
        let preview = generate_native_bridge_preview(&cfg, &["192.168.2.1".to_string()]);
        assert!(preview.concord_yaml_snippet.contains("'+.assets.xgoing.cc': [192.168.2.1]"));
        assert!(!preview.concord_yaml_snippet.contains("'+.login.tailscale.com'"));
        assert!(preview.concord_yaml_snippet.contains("- +.ts.net"));
        assert!(preview.concord_yaml_snippet.contains("- 100.64.0.0/10"));
        assert!(preview.no_proxy_export.contains(".assets.xgoing.cc"));
        assert!(preview.no_proxy_export.contains(".ts.net"));
    }
}
