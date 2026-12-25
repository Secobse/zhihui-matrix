use crate::models::{HostEntry, NetworkOverview, PhysicalInterfaceInfo};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::process::Command;
use std::sync::LazyLock;

static RE_YIADDR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"yiaddr\s*=\s*([0-9.]+)").expect("valid yiaddr regex"));
static RE_ROUTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"router\s*\([^)]+\):\s*\{([^}]+)\}").expect("valid router regex"));
static RE_DNS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"domain_name_server\s*\([^)]+\):\s*\{([^}]+)\}").expect("valid dns regex")
});
static RE_DOMAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"domain_name\s*\(string\):\s*(\S+)").expect("valid domain regex")
});
static RE_SCUTIL_NS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"nameserver\[\d+\]\s*:\s*(\S+)").expect("valid ns regex"));

pub(crate) fn run_cmd(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        if !stdout.trim().is_empty() {
            Some(stdout)
        } else {
            None
        }
    }
}

pub fn is_private_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10
        || (o[0] == 172 && (16..=31).contains(&o[1]))
        || (o[0] == 192 && o[1] == 168)
        || (o[0] == 100 && (64..=127).contains(&o[1]))
}

pub fn is_fake_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 198 && (o[1] == 18 || o[1] == 19)
}

pub fn classify_ip(ip_str: &str) -> String {
    match ip_str.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            if v4.is_loopback() {
                "loopback".to_string()
            } else if is_private_ipv4(v4) {
                "private".to_string()
            } else {
                "public".to_string()
            }
        }
        Ok(IpAddr::V6(v6)) => {
            if v6.is_loopback() {
                "loopback".to_string()
            } else {
                "public".to_string()
            }
        }
        Err(_) => "public".to_string(),
    }
}

pub fn parse_hosts_content(content: &str) -> Vec<HostEntry> {
    let mut entries = Vec::new();
    for (idx, raw_line) in content.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(ip) = parts.next() else {
            continue;
        };
        if ip.parse::<IpAddr>().is_err() {
            continue;
        }
        let category = classify_ip(ip);
        for domain in parts {
            let clean = domain.trim().trim_end_matches('.').to_lowercase();
            if clean.is_empty() {
                continue;
            }
            entries.push(HostEntry {
                ip: ip.to_string(),
                domain: clean,
                category: category.clone(),
                line_number: idx + 1,
            });
        }
    }
    entries
}

pub fn parse_etc_hosts() -> Vec<HostEntry> {
    let Ok(content) = fs::read_to_string("/etc/hosts") else {
        return vec![];
    };
    parse_hosts_content(&content)
}

pub fn extract_root_domain(domain: &str) -> String {
    let clean = domain
        .trim()
        .trim_start_matches("*.")
        .trim_start_matches("+.")
        .trim_end_matches('.');
    if clean.parse::<IpAddr>().is_ok() {
        return clean.to_string();
    }
    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() <= 2 {
        return clean.to_string();
    }
    let two_level_tlds = [
        "com.cn", "net.cn", "org.cn", "gov.cn", "edu.cn", "co.uk", "co.jp", "com.hk", "com.tw",
    ];
    let last_two = format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]);
    if two_level_tlds.contains(&last_two.as_str()) && parts.len() >= 3 {
        format!("{}.{}", parts[parts.len() - 3], last_two)
    } else {
        last_two
    }
}

pub fn inspect_network() -> NetworkOverview {
    let mut default_interface = None;
    let mut default_gateway = None;

    if let Some(route_out) = run_cmd("route", &["-n", "get", "default"]) {
        for line in route_out.lines() {
            let trimmed = line.trim();
            if let Some(val) = trimmed.strip_prefix("interface:") {
                default_interface = Some(val.trim().to_string());
            } else if let Some(val) = trimmed.strip_prefix("gateway:") {
                default_gateway = Some(val.trim().to_string());
            }
        }
    }

    let default_is_tun = default_interface
        .as_deref()
        .map(|s| s.starts_with("utun") || s.starts_with("tun"))
        .unwrap_or(false);

    let ifaces: Vec<String> = run_cmd("ifconfig", &["-l"])
        .unwrap_or_default()
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();

    let mut physical_interfaces = Vec::new();
    let mut active_tun_interfaces = Vec::new();

    for iface in &ifaces {
        if iface.starts_with("en") {
            let mut ipv4 = None;
            let mut router = None;
            let mut dns_servers = Vec::new();
            let mut search_domain = None;

            if let Some(pkt) = run_cmd("ipconfig", &["getpacket", iface]) {
                if let Some(cap) = RE_YIADDR.captures(&pkt) {
                    ipv4 = Some(cap[1].to_string());
                }
                if let Some(cap) = RE_ROUTER.captures(&pkt) {
                    router = cap[1]
                        .split(',')
                        .map(|s| s.trim())
                        .find(|s| !s.is_empty())
                        .map(|s| s.to_string());
                }
                if let Some(cap) = RE_DNS.captures(&pkt) {
                    dns_servers = cap[1]
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| s.parse::<IpAddr>().is_ok())
                        .collect();
                }
                if let Some(cap) = RE_DOMAIN.captures(&pkt) {
                    search_domain = Some(cap[1].to_string());
                }
            }

            if ipv4.is_none() {
                if let Some(ip) = run_cmd("ipconfig", &["getifaddr", iface]) {
                    let trimmed = ip.trim();
                    if trimmed.parse::<IpAddr>().is_ok() {
                        ipv4 = Some(trimmed.to_string());
                    }
                }
            }

            if ipv4.is_some() || !dns_servers.is_empty() {
                physical_interfaces.push(PhysicalInterfaceInfo {
                    name: iface.clone(),
                    ipv4,
                    router,
                    dns_servers,
                    search_domain,
                });
            }
        } else if iface.starts_with("utun") {
            if let Some(out) = run_cmd("ifconfig", &[iface]) {
                if out.contains("inet 198.18.")
                    || out.contains("inet 198.19.")
                    || out.contains("inet 10.")
                {
                    active_tun_interfaces.push(iface.clone());
                }
            }
        }
    }

    let mut system_dns_servers = Vec::new();
    if let Some(scutil) = run_cmd("scutil", &["--dns"]) {
        let mut in_first_resolver = false;
        for line in scutil.lines() {
            let t = line.trim();
            if t == "resolver #1" {
                in_first_resolver = true;
                continue;
            }
            if in_first_resolver {
                if t.starts_with("resolver #") || t.is_empty() {
                    break;
                }
                if let Some(cap) = RE_SCUTIL_NS.captures(t) {
                    system_dns_servers.push(cap[1].to_string());
                }
            }
        }
    }

    let mut detected_internal_dns = Vec::new();
    let mut seen_dns = HashSet::new();

    for p in &physical_interfaces {
        for dns in &p.dns_servers {
            if let Ok(IpAddr::V4(v4)) = dns.parse::<IpAddr>() {
                if !is_fake_ipv4(v4) && !v4.is_loopback() && seen_dns.insert(dns.clone()) {
                    detected_internal_dns.push(dns.clone());
                }
            }
        }
    }
    for dns in &system_dns_servers {
        if let Ok(IpAddr::V4(v4)) = dns.parse::<IpAddr>() {
            if is_private_ipv4(v4) && seen_dns.insert(dns.clone()) {
                detected_internal_dns.push(dns.clone());
            }
        }
    }

    let suggested_dhcp_iface = default_interface
        .as_ref()
        .filter(|i| i.starts_with("en"))
        .cloned()
        .or_else(|| physical_interfaces.first().map(|p| p.name.clone()));

    NetworkOverview {
        default_interface,
        default_gateway,
        default_is_tun,
        physical_interfaces,
        active_tun_interfaces,
        system_dns_servers,
        detected_internal_dns,
        suggested_dhcp_iface,
    }
}

pub(crate) fn domain_matches_pattern(domain: &str, pattern: &str) -> bool {
    let d = domain.to_lowercase();
    let p = pattern.trim().to_lowercase();
    if p == "*" {
        return true;
    }
    if let Some(suffix) = p.strip_prefix("+.") {
        return d == suffix || d.ends_with(&format!(".{}", suffix));
    }
    if let Some(suffix) = p.strip_prefix("*.") {
        return d.ends_with(&format!(".{}", suffix));
    }
    d == p || d.ends_with(&format!(".{}", p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ip_classification_and_fake_ip() {
        assert_eq!(classify_ip("10.20.30.40"), "private");
        assert_eq!(classify_ip("172.20.1.5"), "private");
        assert_eq!(classify_ip("192.168.1.1"), "private");
        assert_eq!(classify_ip("100.64.1.1"), "private");
        assert_eq!(classify_ip("127.0.0.1"), "loopback");
        assert_eq!(classify_ip("::1"), "loopback");
        assert_eq!(classify_ip("8.8.8.8"), "public");
        assert!(is_fake_ipv4(Ipv4Addr::new(198, 18, 0, 12)));
        assert!(is_fake_ipv4(Ipv4Addr::new(198, 19, 255, 1)));
        assert!(!is_fake_ipv4(Ipv4Addr::new(10, 0, 0, 1)));
    }

    #[test]
    fn test_extract_root_domain_and_hosts_parser() {
        assert_eq!(extract_root_domain("api.test.company.com"), "company.com");
        assert_eq!(
            extract_root_domain("admin.staging.example.com.cn"),
            "example.com.cn"
        );
        assert_eq!(extract_root_domain("10.1.2.3"), "10.1.2.3");

        let sample = "127.0.0.1 localhost\n10.10.20.30 api.test.corp.com\n";
        let entries = parse_hosts_content(sample);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].category, "private");
    }

    #[test]
    fn test_domain_matches_pattern() {
        assert!(domain_matches_pattern("corp.com", "+.corp.com"));
        assert!(domain_matches_pattern("a.b.corp.com", "+.corp.com"));
        assert!(!domain_matches_pattern("evilcorp.com", "+.corp.com"));

    }
}
