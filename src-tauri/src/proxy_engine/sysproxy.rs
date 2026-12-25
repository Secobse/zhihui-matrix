#[cfg(target_os = "macos")]
use super::nethelper::{call_nethelper, NetHelperAction};
#[cfg(target_os = "macos")]
use super::types::{load_engine_prefs, load_or_create_controller_secret};
#[cfg(target_os = "macos")]
use crate::net_first_aid::inspect_system_proxy;
use crate::tailscale_coexistence::{effective_tailscale_domains, effective_tun_exclude_cidrs};
use std::collections::HashMap;
#[cfg(target_os = "macos")]
use std::process::Command;

pub const DEFAULT_MACOS_BYPASS: [&str; 2] = ["*.local", "169.254/16"];
pub type BypassBackupMap = HashMap<String, Vec<String>>;

/// Pure filter determining whether a macOS network service name is a physical/user service
/// rather than disabled (`*`) or a virtual VPN/Tailscale tunnel.
pub fn should_manage_network_service(raw_line: &str) -> Option<String> {
    let line = raw_line.trim();
    if line.is_empty()
        || line.starts_with('*')
        || line.starts_with("An asterisk")
        || line.to_lowercase().contains("asterisk (*)")
    {
        return None;
    }
    let low = line.to_lowercase();
    if low.contains("tailscale")
        || low.starts_with("utun")
        || low.contains("wireguard")
        || low.contains("clash")
        || low.contains("concord")
        || low == "lo0"
    {
        return None;
    }
    Some(line.to_string())
}

pub fn parse_networksetup_services_output(raw: &str) -> Vec<String> {
    raw.lines()
        .filter_map(should_manage_network_service)
        .collect()
}

pub fn list_physical_network_services() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("networksetup")
            .arg("-listallnetworkservices")
            .output()
        {
            if out.status.success() {
                return parse_networksetup_services_output(&String::from_utf8_lossy(&out.stdout));
            }
        }
        Vec::new()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

pub fn parse_networksetup_lines(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty()
            || t.to_lowercase().contains("aren't any")
            || t.to_lowercase().contains("there aren't")
        {
            continue;
        }
        out.push(t.to_string());
    }
    out
}

pub fn get_service_bypass_domains(service: &str) -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("networksetup")
            .args(["-getproxybypassdomains", service])
            .output()
        {
            if out.status.success() {
                return parse_networksetup_lines(&String::from_utf8_lossy(&out.stdout));
            }
        }
        Vec::new()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        DEFAULT_MACOS_BYPASS.iter().map(|s| s.to_string()).collect()
    }
}

pub fn get_service_persistent_dns(service: &str) -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("networksetup")
            .args(["-getdnsservers", service])
            .output()
        {
            if out.status.success() {
                return parse_networksetup_lines(&String::from_utf8_lossy(&out.stdout));
            }
        }
        Vec::new()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        Vec::new()
    }
}

pub(crate) fn reset_service_persistent_dns_local(service: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("networksetup")
            .args(["-setdnsservers", service, "Empty"])
            .output()
            .map_err(|e| format!("调用 networksetup 重置 {} DNS 失败: {}", service, e))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "重置 {} 持久化 DNS 返回非零状态: {}",
                service,
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        Ok(())
    }
}

pub fn reset_service_persistent_dns_to_dhcp(service: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let prefs = load_engine_prefs();
        if let Ok(secret) = load_or_create_controller_secret() {
            if let Ok(resp) = call_nethelper(
                prefs.controller_port,
                &secret,
                NetHelperAction::ResetDhcpDns {
                    service: service.to_string(),
                },
            ) {
                if resp.ok {
                    return Ok(());
                }
            }
        }
    }
    reset_service_persistent_dns_local(service)
}

fn clean_original_bypass_snapshot(raw: &[String]) -> Vec<String> {
    let cleaned: Vec<String> = raw
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.is_empty() {
        DEFAULT_MACOS_BYPASS.iter().map(|s| s.to_string()).collect()
    } else {
        cleaned
    }
}

/// Builds deduplicated macOS Proxy Bypass domains combining original defaults,
/// RFC1918 / Tailscale CIDRs, Tailscale domains, and corporate intranet domains.
pub fn build_effective_bypass_domains(
    base_bypass: &[String],
    internal_domains: &[String],
    exclude_cidrs: &[String],
    tailscale_coexistence: bool,
) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    let mut push_unique = |item: String| {
        let t = item.trim().to_string();
        if !t.is_empty() && !list.contains(&t) {
            list.push(t);
        }
    };

    if base_bypass.is_empty() {
        for d in DEFAULT_MACOS_BYPASS {
            push_unique(d.to_string());
        }
    } else {
        for d in base_bypass {
            push_unique(d.clone());
        }
    }
    push_unique("127.0.0.1".to_string());
    push_unique("localhost".to_string());

    for cidr in effective_tun_exclude_cidrs(exclude_cidrs, tailscale_coexistence) {
        push_unique(cidr);
    }
    for dom in internal_domains {
        let clean = dom.trim().trim_start_matches("*.").trim_start_matches('.');
        if !clean.is_empty() {
            push_unique(clean.to_string());
            push_unique(format!("*.{}", clean));
        }
    }
    for ts in effective_tailscale_domains(tailscale_coexistence) {
        push_unique(ts.to_string());
        push_unique(format!("*.{}", ts));
    }
    list
}

/// Local execution of `networksetup` proxy enablement (runs zero-prompt when invoked inside root `zhihui-matrix-nethelper`).
pub(crate) fn enable_system_proxy_local(
    mixed_port: u16,
    internal_domains: &[String],
    exclude_cidrs: &[String],
    tailscale_coexistence: bool,
    existing_original_bypass: &BypassBackupMap,
) -> Result<(Vec<String>, BypassBackupMap), String> {
    let services = list_physical_network_services();
    let mut touched = Vec::new();
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut saved_bypass = existing_original_bypass.clone();

    #[cfg(target_os = "macos")]
    {
        let port_str = mixed_port.to_string();
        for svc in &services {
            let orig_bypass = saved_bypass
                .entry(svc.clone())
                .or_insert_with(|| clean_original_bypass_snapshot(&get_service_bypass_domains(svc)))
                .clone();
            let bypass = build_effective_bypass_domains(
                &orig_bypass,
                internal_domains,
                exclude_cidrs,
                tailscale_coexistence,
            );

            let ok_web = Command::new("networksetup")
                .args(["-setwebproxy", svc, "127.0.0.1", &port_str])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            let _ = Command::new("networksetup")
                .args(["-setwebproxystate", svc, "on"])
                .status();
            let _ = Command::new("networksetup")
                .args(["-setsecurewebproxy", svc, "127.0.0.1", &port_str])
                .status();
            let _ = Command::new("networksetup")
                .args(["-setsecurewebproxystate", svc, "on"])
                .status();
            let _ = Command::new("networksetup")
                .args(["-setsocksfirewallproxy", svc, "127.0.0.1", &port_str])
                .status();
            let _ = Command::new("networksetup")
                .args(["-setsocksfirewallproxystate", svc, "on"])
                .status();

            let mut bypass_cmd = Command::new("networksetup");
            bypass_cmd.args(["-setproxybypassdomains", svc]);
            for item in &bypass {
                bypass_cmd.arg(item);
            }
            let _ = bypass_cmd.status();

            if ok_web {
                touched.push(svc.clone());
            }
        }
        if !services.is_empty() && touched.is_empty() {
            return Err("设置 macOS 系统代理失败（当前标准账户可能需要网络配置授权）".to_string());
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (
            mixed_port,
            internal_domains,
            exclude_cidrs,
            tailscale_coexistence,
            &services,
            clean_original_bypass_snapshot,
        );
        touched.push("linux-stub".to_string());
    }

    Ok((touched, saved_bypass))
}

/// Applies loopback HTTP, HTTPS, and SOCKS5 proxy across all active physical network services
/// via the root `zhihui-matrix-nethelper` daemon first so macOS `authenticate-admin-nonshared` never prompts again.
pub fn enable_system_proxy_for_all_physical(
    mixed_port: u16,
    internal_domains: &[String],
    exclude_cidrs: &[String],
    tailscale_coexistence: bool,
    existing_original_bypass: &BypassBackupMap,
) -> Result<(Vec<String>, BypassBackupMap), String> {
    #[cfg(target_os = "macos")]
    {
        let prefs = load_engine_prefs();
        if let Ok(secret) = load_or_create_controller_secret() {
            if let Ok(resp) = call_nethelper(
                prefs.controller_port,
                &secret,
                NetHelperAction::EnableSysproxy {
                    mixed_port,
                    internal_domains: internal_domains.to_vec(),
                    exclude_cidrs: exclude_cidrs.to_vec(),
                    tailscale_coexistence,
                    existing_original_bypass: existing_original_bypass.clone(),
                },
            ) {
                return Ok((resp.touched_services, resp.saved_bypass));
            }
        }
    }
    enable_system_proxy_local(
        mixed_port,
        internal_domains,
        exclude_cidrs,
        tailscale_coexistence,
        existing_original_bypass,
    )
}

#[cfg(target_os = "macos")]
fn has_any_loopback_system_proxy_active() -> bool {
    let sp = inspect_system_proxy();
    let pairs = [
        (sp.http_enabled, sp.http_server.as_deref()),
        (sp.https_enabled, sp.https_server.as_deref()),
        (sp.socks_enabled, sp.socks_server.as_deref()),
    ];
    pairs.iter().any(|(en, srv)| {
        *en && srv
            .map(|s| {
                let low = s.trim().to_lowercase();
                low.starts_with("127.") || low.starts_with("localhost") || low.starts_with("[::1]")
            })
            .unwrap_or(false)
    })
}

/// Restores Web, Secure Web, SOCKS, AutoProxy, and original Bypass domains locally.
pub(crate) fn restore_services_proxy_local(
    touched_services: &[String],
    original_bypass_by_service: &BypassBackupMap,
) -> Vec<String> {
    let mut targets: Vec<String> = list_physical_network_services();
    for s in touched_services {
        if s != "linux-stub" && !targets.contains(s) {
            targets.push(s.clone());
        }
    }

    #[cfg(target_os = "macos")]
    {
        let mut restored = Vec::new();
        for svc in &targets {
            let _ = Command::new("networksetup")
                .args(["-setwebproxystate", svc, "off"])
                .status();
            let _ = Command::new("networksetup")
                .args(["-setsecurewebproxystate", svc, "off"])
                .status();
            let _ = Command::new("networksetup")
                .args(["-setsocksfirewallproxystate", svc, "off"])
                .status();
            let _ = Command::new("networksetup")
                .args(["-setautoproxystate", svc, "off"])
                .status();

            let base_bypass: Vec<String> = original_bypass_by_service
                .get(svc)
                .filter(|b| !b.is_empty())
                .cloned()
                .unwrap_or_else(|| DEFAULT_MACOS_BYPASS.iter().map(|s| s.to_string()).collect());

            let mut bypass_cmd = Command::new("networksetup");
            bypass_cmd.args(["-setproxybypassdomains", svc]);
            for item in &base_bypass {
                bypass_cmd.arg(item);
            }
            let _ = bypass_cmd.status();
            restored.push(svc.clone());
        }
        restored
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (&original_bypass_by_service, &targets);
        Vec::new()
    }
}

/// Passwordless restoration of system proxy settings:
/// - Fast no-op when no services were touched and `scutil --proxy` already shows zero loopback proxies;
/// - Otherwise delegates to root `zhihui-matrix-nethelper` (`is-root` rule) so switching to TUN / Off / Quit never triggers macOS auth dialogs.
pub fn restore_services_proxy(
    touched_services: &[String],
    original_bypass_by_service: &BypassBackupMap,
) -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        if touched_services.is_empty() && !has_any_loopback_system_proxy_active() {
            return Vec::new();
        }
        let prefs = load_engine_prefs();
        if let Ok(secret) = load_or_create_controller_secret() {
            if let Ok(resp) = call_nethelper(
                prefs.controller_port,
                &secret,
                NetHelperAction::RestoreSysproxy {
                    touched_services: touched_services.to_vec(),
                    original_bypass_by_service: original_bypass_by_service.clone(),
                },
            ) {
                return resp.restored_services;
            }
        }
    }
    restore_services_proxy_local(touched_services, original_bypass_by_service)
}
