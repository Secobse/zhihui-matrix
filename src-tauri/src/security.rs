#[path = "security_io.rs"]
mod security_io;

#[cfg(test)]
#[path = "security_tests.rs"]
mod tests;

pub use security_io::{
    atomic_write_file, set_restrictive_dir_perms, set_restrictive_file_perms, sha256_bytes,
    sha256_file, validate_clash_mode, validate_local_controller, validate_unix_socket_path,
};

use crate::models::{default_private_cidrs, BridgeConfig};
use crate::tailscale_coexistence::is_tailscale_managed_domain;
use regex::Regex;
use security_io::contains_forbidden_chars;
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

static RE_INTERFACE_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z][a-zA-Z0-9_-]{0,15}$").expect("valid iface regex"));

pub const MAX_DOMAINS: usize = 200;
pub const MAX_CIDRS: usize = 100;
pub const MAX_DNS_SERVERS: usize = 20;
pub const MAX_DIAGNOSTIC_TARGETS: usize = 50;

pub fn validate_hostname_strict(host: &str) -> Result<String, String> {
    let clean = host.trim().trim_end_matches('.').to_lowercase();
    if clean.is_empty() || clean.len() > 253 {
        return Err(format!("无效域名长度：'{}'", host));
    }
    if clean.starts_with('-') || clean.starts_with('.') || clean.contains("..") {
        return Err(format!("无效域名格式：'{}'", host));
    }
    if contains_forbidden_chars(&clean) {
        return Err(format!("域名包含非法字符：'{}'", host));
    }
    for label in clean.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(format!("域名标签长度非法：'{}'", host));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(format!("域名标签不能以连字符开头或结尾：'{}'", host));
        }
        if !label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(format!("域名仅允许字母、数字、连字符与点号：'{}'", host));
        }
    }
    Ok(clean)
}

pub fn validate_and_normalize_domain(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("域名不能为空".to_string());
    }
    if contains_forbidden_chars(trimmed) {
        return Err(format!("域名包含非法或注入风险字符：'{}'", raw));
    }

    let stripped = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let authority = stripped.split('/').next().unwrap_or("");
    let host_part = authority.split(':').next().unwrap_or("");
    let no_wildcard = host_part
        .strip_prefix("*.")
        .or_else(|| host_part.strip_prefix("+."))
        .or_else(|| host_part.strip_prefix('.'))
        .unwrap_or(host_part);

    if no_wildcard.parse::<IpAddr>().is_ok() {
        return Err(format!("请将 IP 地址 '{}' 添加到网段排除列表而非域名列表", raw));
    }

    validate_hostname_strict(no_wildcard)
}

pub fn validate_cidr(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || contains_forbidden_chars(trimmed) {
        return Err(format!("无效 CIDR 网段：'{}'", raw));
    }
    let Some((ip_str, prefix_str)) = trimmed.split_once('/') else {
        return Err(format!("CIDR 缺少掩码前缀（如 /8、/16、/24）：'{}'", raw));
    };
    let prefix: u8 = prefix_str
        .parse()
        .map_err(|_| format!("CIDR 前缀长度非法：'{}'", raw))?;

    if prefix == 0 {
        return Err(format!(
            "安全限制：禁止排除全网段 '{}'（会导致所有流量绕过 TUN）",
            trimmed
        ));
    }

    if let Ok(v4) = ip_str.parse::<Ipv4Addr>() {
        if prefix > 32 {
            return Err(format!("IPv4 CIDR 前缀不能超过 32：'{}'", raw));
        }
        return Ok(format!("{}/{}", v4, prefix));
    }
    if let Ok(v6) = ip_str.parse::<Ipv6Addr>() {
        if prefix > 128 {
            return Err(format!("IPv6 CIDR 前缀不能超过 128：'{}'", raw));
        }
        return Ok(format!("{}/{}", v6, prefix));
    }

    Err(format!("CIDR 中的 IP 地址无效：'{}'", raw))
}

pub fn validate_interface_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if !RE_INTERFACE_NAME.is_match(trimmed) {
        return Err(format!("非法网卡名称（仅允许如 en0、en1）：'{}'", raw));
    }
    Ok(trimmed.to_string())
}

pub fn validate_dns_server(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || contains_forbidden_chars(trimmed) {
        return Err(format!("DNS 地址包含非法字符或格式错误：'{}'", raw));
    }

    if trimmed.eq_ignore_ascii_case("system") {
        return Ok("system".to_string());
    }

    if let Some(iface) = trimmed.strip_prefix("dhcp://") {
        let valid_iface = validate_interface_name(iface)?;
        return Ok(format!("dhcp://{}", valid_iface));
    }

    if trimmed.parse::<IpAddr>().is_ok() {
        return Ok(trimmed.to_string());
    }

    if let Some((ip_str, port_str)) = trimmed.rsplit_once(':') {
        if ip_str.parse::<Ipv4Addr>().is_ok() {
            let port: u16 = port_str
                .parse()
                .map_err(|_| format!("DNS 端口无效：'{}'", raw))?;
            if port == 0 {
                return Err(format!("DNS 端口不能为 0：'{}'", raw));
            }
            return Ok(trimmed.to_string());
        }
        if ip_str.starts_with('[') && ip_str.ends_with(']') {
            let inner = &ip_str[1..ip_str.len() - 1];
            if inner.parse::<Ipv6Addr>().is_ok() {
                let port: u16 = port_str
                    .parse()
                    .map_err(|_| format!("DNS 端口无效：'{}'", raw))?;
                if port == 0 {
                    return Err(format!("DNS 端口不能为 0：'{}'", raw));
                }
                return Ok(trimmed.to_string());
            }
        }
    }

    let allowed_schemes = ["udp://", "tcp://", "tls://", "https://", "quic://"];
    if let Some(scheme) = allowed_schemes.iter().find(|s| trimmed.starts_with(**s)) {
        let rest = &trimmed[scheme.len()..];
        let (authority, path_opt) = match rest.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (rest, None),
        };
        if authority.is_empty() {
            return Err(format!("DNS 地址缺少主机名：'{}'", raw));
        }
        let (host_part, port_opt) = if let Some(stripped) = authority.strip_prefix('[') {
            let Some((inner, after_bracket)) = stripped.split_once(']') else {
                return Err(format!("DNS IPv6 地址缺少闭合括号：'{}'", raw));
            };
            let port_part = match after_bracket {
                "" => None,
                s if s.starts_with(':') => Some(&s[1..]),
                _ => return Err(format!("DNS 地址格式非法：'{}'", raw)),
            };
            (inner, port_part)
        } else {
            match authority.split_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            }
        };
        if let Some(port_str) = port_opt {
            let port: u16 = port_str
                .parse()
                .map_err(|_| format!("DNS 端口无效：'{}'", raw))?;
            if port == 0 {
                return Err(format!("DNS 端口不能为 0：'{}'", raw));
            }
        }
        if host_part.parse::<IpAddr>().is_err() {
            validate_hostname_strict(host_part)?;
        }
        if let Some(path) = path_opt {
            if !path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '?' | '='))
            {
                return Err(format!("DNS URL 路径包含非法字符：'{}'", raw));
            }
        }
        return Ok(trimmed.to_string());
    }

    Err(format!(
        "不支持的 DNS 格式 '{}'（支持内网 IP、IP:端口、dhcp://en0、system 或 DoH/DoT 地址）",
        raw
    ))
}

pub fn validate_bridge_config(cfg: &BridgeConfig) -> Result<BridgeConfig, String> {
    if cfg.internal_domains.len() > MAX_DOMAINS {
        return Err(format!("内网域名数量超过上限（最多 {} 条）", MAX_DOMAINS));
    }
    if cfg.exclude_cidrs.len() > MAX_CIDRS {
        return Err(format!("排除网段数量超过上限（最多 {} 条）", MAX_CIDRS));
    }
    if cfg.internal_dns.len() > MAX_DNS_SERVERS {
        return Err(format!("内网 DNS 数量超过上限（最多 {} 条）", MAX_DNS_SERVERS));
    }

    let normalized_mode = match cfg.dns_mode.trim() {
        "static" => "static".to_string(),
        "dhcp" | "auto" => "dhcp".to_string(),
        other => return Err(format!("非法的 DNS 模式：'{}'", other)),
    };

    let mut clean_domains = Vec::new();
    let mut seen_domains = HashSet::new();
    for raw in &cfg.internal_domains {
        if raw.trim().is_empty() {
            continue;
        }
        let d = validate_and_normalize_domain(raw)?;
        if cfg.tailscale_coexistence && is_tailscale_managed_domain(&d) {
            continue;
        }
        if seen_domains.insert(d.clone()) {
            clean_domains.push(d);
        }
    }

    let mut clean_cidrs = Vec::new();
    let mut seen_cidrs = HashSet::new();
    for builtin in default_private_cidrs() {
        if seen_cidrs.insert(builtin.clone()) {
            clean_cidrs.push(builtin);
        }
    }
    for raw in &cfg.exclude_cidrs {
        if raw.trim().is_empty() {
            continue;
        }
        let c = validate_cidr(raw)?;
        if seen_cidrs.insert(c.clone()) {
            clean_cidrs.push(c);
        }
    }

    let mut clean_dns = Vec::new();
    let mut seen_dns = HashSet::new();
    for raw in &cfg.internal_dns {
        if raw.trim().is_empty() {
            continue;
        }
        let s = validate_dns_server(raw)?;
        if seen_dns.insert(s.clone()) {
            clean_dns.push(s);
        }
    }

    let clean_iface = if cfg.dhcp_interface.trim().is_empty() {
        "en0".to_string()
    } else {
        validate_interface_name(&cfg.dhcp_interface)?
    };

    Ok(BridgeConfig {
        internal_domains: clean_domains,
        dns_mode: normalized_mode,
        internal_dns: clean_dns,
        dhcp_interface: clean_iface,
        exclude_cidrs: clean_cidrs,
        use_system_hosts: cfg.use_system_hosts,
        tailscale_coexistence: cfg.tailscale_coexistence,
    })
}

pub fn validate_diagnostic_target(raw: &str) -> Result<(String, String, u16, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err("诊断目标为空或超出最大长度（512 字符）".to_string());
    }
    if trimmed.starts_with('-') {
        return Err(format!("诊断目标不能以 '-' 开头：'{}'", raw));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("诊断目标包含非法空白或控制字符：'{}'", raw));
    }

    let (scheme, rest) = if let Some(idx) = trimmed.find("://") {
        let sc = trimmed[..idx].to_lowercase();
        if sc != "http" && sc != "https" {
            return Err(format!(
                "安全限制：仅允许 http/https 协议，拒绝协议 '{}://'",
                sc
            ));
        }
        (sc, &trimmed[idx + 3..])
    } else {
        ("http".to_string(), trimmed)
    };

    let (authority, path_suffix) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    if authority.is_empty() || authority.contains('@') {
        return Err(format!("诊断目标主机格式非法（不支持内嵌凭证）：'{}'", raw));
    }

    let default_port = if scheme == "https" { 443 } else { 80 };

    let (host, port) = if authority.starts_with('[') {
        let Some(end_bracket) = authority.find(']') else {
            return Err(format!("IPv6 地址缺少闭合括号：'{}'", raw));
        };
        let ip_part = &authority[1..end_bracket];
        let v6: Ipv6Addr = ip_part
            .parse()
            .map_err(|_| format!("无效 IPv6 地址：'{}'", raw))?;
        let remainder = &authority[end_bracket + 1..];
        let port = if remainder.is_empty() {
            default_port
        } else if let Some(p_str) = remainder.strip_prefix(':') {
            let p: u16 = p_str
                .parse()
                .map_err(|_| format!("无效端口号：'{}'", raw))?;
            if p == 0 {
                return Err("端口号不能为 0".to_string());
            }
            p
        } else {
            return Err(format!("主机端口格式无效：'{}'", raw));
        };
        (v6.to_string(), port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port: u16 = p_str
            .parse()
            .map_err(|_| format!("无效端口号：'{}'", raw))?;
        if port == 0 {
            return Err("端口号不能为 0".to_string());
        }
        let normalized_host = if h.parse::<Ipv4Addr>().is_ok() {
            h.to_string()
        } else {
            validate_hostname_strict(h)?
        };
        (normalized_host, port)
    } else {
        let normalized_host = if authority.parse::<Ipv4Addr>().is_ok() {
            authority.to_string()
        } else {
            validate_hostname_strict(authority)?
        };
        (normalized_host, default_port)
    };

    if !path_suffix.is_empty()
        && !path_suffix.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '/' | '-' | '_' | '.' | '~' | '?' | '=' | '&' | '%' | ':' | '+')
        })
    {
        return Err(format!("目标路径包含非法字符：'{}'", raw));
    }

    let safe_host = if host.contains(':') {
        format!("[{}]", host)
    } else {
        host.clone()
    };
    let probe_url = if (scheme == "http" && port == 80) || (scheme == "https" && port == 443) {
        format!("{}://{}{}", scheme, safe_host, path_suffix)
    } else {
        format!("{}://{}:{}{}", scheme, safe_host, port, path_suffix)
    };

    Ok((scheme, host, port, probe_url))
}
