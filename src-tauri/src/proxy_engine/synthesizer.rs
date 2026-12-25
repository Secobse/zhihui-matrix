#[path = "synthesizer_rules.rs"]
mod synthesizer_rules;

pub use synthesizer_rules::{
    backup_before_edit, format_user_rule_line, is_builtin_ai_domain, is_low_multiplier_budget_node,
    load_user_rules, resolve_rule_outbound, undo_backup_path, user_rules_path,
    validate_and_save_user_rules, validate_user_rules, AI_DEDICATED_DOMAINS,
    AI_DEDICATED_KEYWORDS, DOMESTIC_REAL_IP_PATTERNS, SYSTEM_FAKE_IP_BYPASS_PATTERNS,
    USER_RULE_TARGET_CODES,
};

use super::overlay::{assemble_rules, build_overlay_groups, native_rules_of, RuleInputs};
use super::types::ProxyUserRule;
use crate::models::BridgeConfig;
use crate::tailscale_coexistence::{
    clean_domains, effective_direct_rules, effective_fake_ip_filter_patterns,
    effective_tun_exclude_cidrs, is_tailscale_managed_domain,
};
use serde_yaml::{Mapping, Value};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

/// Top-level subscription keys carried over verbatim; everything else (ports, controller, DNS,
/// sniffer, TUN, profile) is owned by 智绘矩阵 so subscriptions can never break local networking.
const PASSTHROUGH_KEYS: [&str; 5] = ["proxies", "proxy-providers", "rule-providers", "sub-rules", "hosts"];

#[derive(Debug, Clone)]
pub struct SynthesisParams<'a> {
    pub subscription_doc: &'a Value,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub controller_secret: &'a str,
    pub tun_enabled: bool,
    pub outbound_mode: &'a str,
    /// Preferred region placed first inside the `🤖 AI` selector (e.g. `JP`).
    pub ai_region: &'a str,
    pub bridge_cfg: &'a BridgeConfig,
    pub detected_dhcp_dns: &'a [String],
    pub user_rules: &'a [ProxyUserRule],
    pub has_geosite: bool,
    /// Active Tailscale tunnel interface (e.g. `utun8`). Concord binds DNS/outbound sockets to the
    /// physical uplink, so MagicDNS `100.100.100.100` must be pinned to this interface explicitly.
    pub tailscale_iface: Option<&'a str>,
}

fn is_lan_or_cgnat_dns_ip(s: &str) -> bool {
    match s.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            let oct = v4.octets();
            v4.is_private()
                || v4.is_link_local()
                || (oct[0] == 100 && (64..=127).contains(&oct[1]))
        }
        Ok(IpAddr::V6(v6)) => v6.is_unique_local() || v6.is_unicast_link_local(),
        Err(_) => false,
    }
}

/// Resolves static intranet DNS IPs for Concord `nameserver-policy` (never emit `dhcp://en0`!).
/// When any private/LAN DNS IP (e.g. `10.0.255.1`) is present, public secondary DHCP DNS
/// (e.g. `114.114.114.114`) is dropped so split-horizon company domains are never poisoned.
pub fn resolve_static_intranet_dns(
    bridge_cfg: &BridgeConfig,
    detected_dhcp_dns: &[String],
) -> Vec<String> {
    let source: &[String] = if bridge_cfg.dns_mode == "static" && !bridge_cfg.internal_dns.is_empty() {
        &bridge_cfg.internal_dns
    } else {
        detected_dhcp_dns
    };
    let raw: Vec<String> = source
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.starts_with("dhcp://"))
        .collect();
    let private_only: Vec<String> = raw.iter().filter(|ip| is_lan_or_cgnat_dns_ip(ip)).cloned().collect();
    if private_only.is_empty() {
        raw
    } else {
        private_only
    }
}

fn s(val: &str) -> Value {
    Value::String(val.to_string())
}

fn seq(items: &[&str]) -> Value {
    Value::Sequence(items.iter().map(|i| s(i)).collect())
}

/// Intranet suffixes the user added, minus anything Tailscale manages itself.
pub fn effective_intranet_domains(cfg: &BridgeConfig) -> Vec<String> {
    clean_domains(&cfg.internal_domains)
        .into_iter()
        .filter(|d| !(cfg.tailscale_coexistence && is_tailscale_managed_domain(d)))
        .collect()
}

fn subscription_fake_ip_filters(doc: &Value) -> Vec<String> {
    doc.get("dns")
        .and_then(|d| d.get("fake-ip-filter"))
        .and_then(Value::as_sequence)
        .map(|seq| seq.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn build_fake_ip_filters(params: &SynthesisParams<'_>, domains: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let candidates = SYSTEM_FAKE_IP_BYPASS_PATTERNS
        .iter()
        .chain(DOMESTIC_REAL_IP_PATTERNS.iter())
        .map(|p| (*p).to_string())
        .chain(effective_fake_ip_filter_patterns(domains, params.bridge_cfg.tailscale_coexistence))
        .chain(subscription_fake_ip_filters(params.subscription_doc));
    for pat in candidates {
        let trimmed = pat.trim().to_string();
        if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
            out.push(trimmed);
        }
    }
    out
}

fn build_dns_map(params: &SynthesisParams<'_>, domains: &[String], fake_ip_filters: &[String]) -> Mapping {
    let mut dns = Mapping::new();
    dns.insert(s("enable"), Value::Bool(true));
    dns.insert(s("ipv6"), Value::Bool(false));
    dns.insert(s("use-hosts"), Value::Bool(true));
    dns.insert(s("use-system-hosts"), Value::Bool(params.bridge_cfg.use_system_hosts));
    dns.insert(s("enhanced-mode"), s("fake-ip"));
    dns.insert(s("fake-ip-range"), s("198.18.0.1/16"));
    // 1s TTL stops Chromium / Electron WebViews from caching stale Fake-IPs across reloads.
    dns.insert(s("fake-ip-ttl"), Value::Number(1.into()));
    dns.insert(
        s("fake-ip-filter"),
        Value::Sequence(fake_ip_filters.iter().map(|p| s(p)).collect()),
    );
    dns.insert(s("cache-algorithm"), s("lru"));
    dns.insert(s("cache-max-size"), Value::Number(4096.into()));
    // Encrypted IP-literal AliDNS DoH prevents bootstrap circularity, avoids DNSPod 502/timeouts on
    // enterprise Wi-Fi, and shields DNS from transparent UDP:53 interception or external TUN any:53 hijack.
    dns.insert(s("default-nameserver"), seq(&["223.5.5.5", "119.29.29.29"]));
    dns.insert(
        s("proxy-server-nameserver"),
        seq(&["https://223.5.5.5/dns-query", "https://223.6.6.6/dns-query"]),
    );
    dns.insert(
        s("direct-nameserver"),
        seq(&["https://223.5.5.5/dns-query", "https://223.6.6.6/dns-query"]),
    );
    // Critical: without `direct-nameserver-follow-policy: true`, Concord's DIRECT dialer ignores
    // `nameserver-policy` (company split-horizon intranet DNS & Tailscale `100.100.100.100#utunX`)!
    dns.insert(s("direct-nameserver-follow-policy"), Value::Bool(true));
    dns.insert(
        s("nameserver"),
        seq(&["https://223.5.5.5/dns-query", "https://223.6.6.6/dns-query"]),
    );

    let mut policy = Mapping::new();
    let intranet_dns = resolve_static_intranet_dns(params.bridge_cfg, params.detected_dhcp_dns);
    if !intranet_dns.is_empty() {
        let servers = Value::Sequence(intranet_dns.iter().map(|ip| s(ip)).collect());
        for d in domains {
            policy.insert(s(&format!("+.{}", d)), servers.clone());
        }
    }
    if params.bridge_cfg.tailscale_coexistence {
        if let Some(iface) = params.tailscale_iface.filter(|i| !i.trim().is_empty()) {
            policy.insert(
                s("+.ts.net"),
                Value::Sequence(vec![s(&format!("100.100.100.100#{}", iface.trim()))]),
            );
        }
    }
    if !policy.is_empty() {
        dns.insert(s("nameserver-policy"), Value::Mapping(policy));
    }
    dns
}

fn build_sniffer_map(domains: &[String], tailscale: bool) -> Mapping {
    let mut protocols = Mapping::new();
    let mut http = Mapping::new();
    http.insert(s("ports"), Value::Sequence(vec![Value::Number(80.into()), s("8080-8880")]));
    http.insert(s("override-destination"), Value::Bool(true));
    let mut tls = Mapping::new();
    tls.insert(s("ports"), Value::Sequence(vec![Value::Number(443.into()), Value::Number(8443.into())]));
    protocols.insert(s("HTTP"), Value::Mapping(http));
    protocols.insert(s("TLS"), Value::Mapping(tls.clone()));
    protocols.insert(s("QUIC"), Value::Mapping(tls));

    let mut skip: Vec<String> = ["+.push.apple.com", "+.lan", "+.local", "+.localhost"]
        .iter()
        .map(|d| (*d).to_string())
        .collect();
    skip.extend(effective_fake_ip_filter_patterns(domains, tailscale));

    let mut sniffer = Mapping::new();
    sniffer.insert(s("enable"), Value::Bool(true));
    sniffer.insert(s("force-dns-mapping"), Value::Bool(true));
    sniffer.insert(s("parse-pure-ip"), Value::Bool(true));
    sniffer.insert(s("override-destination"), Value::Bool(true));
    sniffer.insert(s("sniff"), Value::Mapping(protocols));
    sniffer.insert(s("skip-domain"), Value::Sequence(skip.iter().map(|d| s(d)).collect()));
    sniffer
}

fn build_tun_map(params: &SynthesisParams<'_>) -> Mapping {
    let cidrs = effective_tun_exclude_cidrs(
        &params.bridge_cfg.exclude_cidrs,
        params.bridge_cfg.tailscale_coexistence,
    );
    let mut tun = Mapping::new();
    tun.insert(s("enable"), Value::Bool(params.tun_enabled));
    tun.insert(s("auto-route"), Value::Bool(true));
    tun.insert(s("auto-detect-interface"), Value::Bool(true));
    tun.insert(s("congestion-controller"), s("bbr"));
    tun.insert(s("dns-hijack"), seq(&["any:53", "tcp://any:53"]));
    tun.insert(
        s("route-exclude-address"),
        Value::Sequence(cidrs.into_iter().map(Value::String).collect()),
    );
    tun
}

fn insert_base_settings(root: &mut Mapping, params: &SynthesisParams<'_>) {
    let has_process_rules = params
        .user_rules
        .iter()
        .any(|r| r.enabled && r.kind.eq_ignore_ascii_case("PROCESS-NAME"));
    root.insert(s("mixed-port"), Value::Number(params.mixed_port.into()));
    root.insert(s("allow-lan"), Value::Bool(false));
    root.insert(s("mode"), s(params.outbound_mode));
    root.insert(s("log-level"), s("warning"));
    root.insert(s("ipv6"), Value::Bool(false));
    root.insert(s("tcp-concurrent"), Value::Bool(true));
    root.insert(s("unified-delay"), Value::Bool(true));
    root.insert(s("find-process-mode"), s(if has_process_rules { "strict" } else { "off" }));
    root.insert(s("keep-alive-idle"), Value::Number(15.into()));
    root.insert(s("keep-alive-interval"), Value::Number(15.into()));
    root.insert(s("geo-auto-update"), Value::Bool(true));
    root.insert(s("geo-update-interval"), Value::Number(72.into()));
    let mut geox = Mapping::new();
    let base = "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest";
    geox.insert(s("mmdb"), s(&format!("{}/country.mmdb", base)));
    geox.insert(s("geosite"), s(&format!("{}/geosite.dat", base)));
    geox.insert(s("asn"), s(&format!("{}/GeoLite2-ASN.mmdb", base)));
    root.insert(s("geox-url"), Value::Mapping(geox));
    root.insert(s("external-controller"), s(&format!("127.0.0.1:{}", params.controller_port)));
    root.insert(s("secret"), s(params.controller_secret));
    let mut profile = Mapping::new();
    profile.insert(s("store-selected"), Value::Bool(true));
    profile.insert(s("store-fake-ip"), Value::Bool(true));
    root.insert(s("profile"), Value::Mapping(profile));
}

/// Builds an exact-match lowercase map from top-level Mihomo `hosts:` entries.
/// Concord does not follow domain-to-domain CNAME aliases in `hosts:` when dialing `proxies[].server`,
/// so we eagerly resolve them into each proxy's `server` field while keeping SNI intact.
fn extract_hosts_alias_map(doc: &Value) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(hosts) = doc.get("hosts").and_then(Value::as_mapping) else {
        return map;
    };
    for (k, v) in hosts {
        let Some(raw_key) = k.as_str() else { continue };
        let key = raw_key.trim().trim_end_matches('.').to_ascii_lowercase();
        if key.is_empty() || key.contains('*') || key.starts_with('+') {
            continue;
        }
        let target = v
            .as_str()
            .or_else(|| v.as_sequence().and_then(|seq| seq.iter().find_map(Value::as_str)))
            .map(|t| t.trim().trim_end_matches('.').to_string())
            .filter(|t| !t.is_empty());
        if let Some(t) = target {
            map.insert(key, t);
        }
    }
    map
}

fn resolve_host_alias(server: &str, aliases: &HashMap<String, String>) -> Option<String> {
    if aliases.is_empty() {
        return None;
    }
    let mut cur = server.trim().trim_end_matches('.').to_string();
    let mut changed = false;
    let mut visited = HashSet::new();
    for _ in 0..4 {
        let lower = cur.to_ascii_lowercase();
        if !visited.insert(lower.clone()) {
            break;
        }
        match aliases.get(&lower) {
            Some(next) if !next.eq_ignore_ascii_case(&cur) => {
                cur = next.clone();
                changed = true;
            }
            _ => break,
        }
    }
    changed.then_some(cur)
}

/// Normalizes outbound `proxies` for Concord:
/// 1. Eagerly resolves Mihomo `hosts:` CNAME aliases into `server` while preserving original TLS `sni`/`servername`;
/// 2. Injects proactive idle-session cleanup (`idle-session-timeout: 25`) onto `anytls` outbounds when omitted
///    so idle multiplexed sessions are recycled before upstream ~30s silent drops stall reused HTTP/2 streams.
fn normalize_proxies_for_concord(proxies_val: &Value, aliases: &HashMap<String, String>) -> Value {
    let Some(list) = proxies_val.as_sequence() else {
        return proxies_val.clone();
    };
    let rewritten: Vec<Value> = list
        .iter()
        .map(|entry| {
            let Some(orig_map) = entry.as_mapping() else {
                return entry.clone();
            };
            let kind = orig_map
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let resolved_server = orig_map
                .get("server")
                .and_then(Value::as_str)
                .and_then(|srv| resolve_host_alias(srv, aliases).map(|res| (srv, res)));

            if kind != "anytls" && resolved_server.is_none() {
                return entry.clone();
            }

            let mut next = orig_map.clone();
            if let Some((orig_server, resolved)) = resolved_server {
                let has_sni = next.get("sni").and_then(Value::as_str).is_some_and(|v| !v.is_empty())
                    || next.get("servername").and_then(Value::as_str).is_some_and(|v| !v.is_empty());
                if !has_sni && orig_server.parse::<IpAddr>().is_err() {
                    if matches!(kind.as_str(), "anytls" | "trojan" | "hysteria" | "hysteria2" | "tuic") {
                        next.insert(s("sni"), s(orig_server));
                    } else if matches!(kind.as_str(), "vmess" | "vless")
                        && next.get("tls").and_then(Value::as_bool).unwrap_or(false)
                    {
                        next.insert(s("servername"), s(orig_server));
                    }
                }
                next.insert(s("server"), s(&resolved));
            }
            if kind == "anytls" {
                for (k, v) in [
                    ("idle-session-check-interval", 15u64),
                    ("idle-session-timeout", 25u64),
                    ("min-idle-session", 0u64),
                ] {
                    next.entry(s(k)).or_insert_with(|| Value::Number(v.into()));
                }
            }
            Value::Mapping(next)
        })
        .collect();
    Value::Sequence(rewritten)
}

/// FlClash-style synthesis: subscription-native groups and rules + 智绘矩阵-owned networking
/// (ports, DNS, sniffer, TUN) + a thin guard-rule overlay. Normalizes `proxies` for Concord
/// (`hosts:` CNAME alias resolution + AnyTLS proactive idle-session recycling).
pub fn synthesize_concord_yaml(params: &SynthesisParams<'_>) -> Result<String, String> {
    let overlay = build_overlay_groups(params.subscription_doc, params.ai_region)?;
    let domains = effective_intranet_domains(params.bridge_cfg);
    let tailscale = params.bridge_cfg.tailscale_coexistence;
    let fake_ip_filters = build_fake_ip_filters(params, &domains);
    let host_aliases = extract_hosts_alias_map(params.subscription_doc);

    let mut root = Mapping::new();
    insert_base_settings(&mut root, params);
    root.insert(s("dns"), Value::Mapping(build_dns_map(params, &domains, &fake_ip_filters)));
    root.insert(s("sniffer"), Value::Mapping(build_sniffer_map(&domains, tailscale)));
    root.insert(s("tun"), Value::Mapping(build_tun_map(params)));

    for key in PASSTHROUGH_KEYS {
        if let Some(v) = params.subscription_doc.get(key) {
            if !v.is_null() {
                let out_v = if key == "proxies" {
                    normalize_proxies_for_concord(v, &host_aliases)
                } else {
                    v.clone()
                };
                root.insert(s(key), out_v);
            }
        }
    }
    root.insert(s("proxy-groups"), Value::Sequence(overlay.groups.clone()));

    let guard_direct_rules =
        effective_direct_rules(&domains, &params.bridge_cfg.exclude_cidrs, tailscale);
    let rules = assemble_rules(RuleInputs {
        user_rules: params.user_rules,
        guard_direct_rules: &guard_direct_rules,
        has_geosite: params.has_geosite,
        overlay: &overlay,
        native_rules: native_rules_of(params.subscription_doc),
    });
    root.insert(s("rules"), Value::Sequence(rules.into_iter().map(Value::String).collect()));

    serde_yaml::to_string(&Value::Mapping(root))
        .map_err(|e| format!("序列化 Concord 合成配置失败: {}", e))
}
