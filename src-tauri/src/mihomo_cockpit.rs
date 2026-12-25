use crate::mihomo_transport::{encode_path_segment, mihomo_request};
use crate::network::domain_matches_pattern;
use crate::proxy_engine::active_engine::is_native_concord_active;
use crate::proxy_engine::types::{ProxyUserRule, AI_GROUP};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::IpAddr;
#[cfg(unix)]
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveConnectionItem {
    pub id: String,
    pub host: String,
    pub destination_ip: String,
    pub destination_port: String,
    pub network: String,
    pub process: String,
    pub rule: String,
    pub rule_payload: String,
    pub chain_summary: String,
    /// `"ai"` | `"main"` | `"direct"` | `"reject"` | `"other"`
    pub channel_tag: String,
    pub upload_bytes: u64,
    pub download_bytes: u64,
    pub start: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveConnectionsOverview {
    pub engine_active: bool,
    pub native_concord: bool,
    pub core_memory_mb: Option<f64>,
    pub bbr_enabled: bool,
    pub tcp_concurrent_enabled: bool,
    pub active_count: usize,
    pub upload_total_bytes: u64,
    pub download_total_bytes: u64,
    #[serde(default)]
    pub up_rate_bps: Option<u64>,
    #[serde(default)]
    pub down_rate_bps: Option<u64>,
    pub connections: Vec<LiveConnectionItem>,
}

pub fn test_mihomo_group_delay(group_name: &str, timeout_ms: Option<u32>) -> Result<(), String> {
    let encoded_group = encode_path_segment(group_name)?;
    let timeout = timeout_ms.unwrap_or(3200).clamp(1000, 7000);
    let path = format!(
        "/group/{}/delay?url=https%3A%2F%2Fwww.gstatic.com%2Fgenerate_204&timeout={}",
        encoded_group, timeout
    );
    mihomo_request("GET", &path, None, "8").map(|_| ())
}

pub fn close_all_mihomo_connections() -> Result<(), String> {
    mihomo_request("DELETE", "/connections", None, "2.5").map(|_| ())
}

pub fn close_single_mihomo_connection(conn_id: &str) -> Result<(), String> {
    let encoded = encode_path_segment(conn_id)?;
    let path = format!("/connections/{}", encoded);
    mihomo_request("DELETE", &path, None, "2").map(|_| ())
}

pub fn flush_mihomo_fakeip_cache() -> Result<(), String> {
    mihomo_request("POST", "/cache/fakeip/flush", None, "2.5").map(|_| ())
}

/// Computes the symmetric difference of rules whose routing behavior changed between `prev` and `next`
/// so only affected active sockets are evicted instead of dropping all system connections.
pub fn diff_changed_user_rules(
    prev: &[ProxyUserRule],
    next: &[ProxyUserRule],
) -> Vec<ProxyUserRule> {
    let same_behavior = |a: &ProxyUserRule, b: &ProxyUserRule| -> bool {
        a.enabled == b.enabled
            && a.kind.eq_ignore_ascii_case(&b.kind)
            && a.payload.eq_ignore_ascii_case(&b.payload)
            && a.target.eq_ignore_ascii_case(&b.target)
    };

    let mut changed = Vec::new();
    let mut push_dedup = |r: &ProxyUserRule| {
        if !changed.iter().any(|x: &ProxyUserRule| {
            x.kind.eq_ignore_ascii_case(&r.kind) && x.payload.eq_ignore_ascii_case(&r.payload)
        }) {
            changed.push(r.clone());
        }
    };

    for old_r in prev {
        let matched = next.iter().any(|new_r| same_behavior(old_r, new_r));
        if !matched {
            push_dedup(old_r);
        }
    }
    for new_r in next {
        let matched = prev.iter().any(|old_r| same_behavior(old_r, new_r));
        if !matched {
            push_dedup(new_r);
        }
    }
    changed
}

fn ip_matches_cidr(ip_str: &str, cidr_str: &str) -> bool {
    let Ok(ip) = ip_str.trim().parse::<IpAddr>() else {
        return false;
    };
    let Some((net_str, prefix_str)) = cidr_str.trim().split_once('/') else {
        return ip_str.trim() == cidr_str.trim();
    };
    let Ok(net_ip) = net_str.parse::<IpAddr>() else {
        return false;
    };
    let Ok(prefix) = prefix_str.parse::<u32>() else {
        return false;
    };
    match (ip, net_ip) {
        (IpAddr::V4(a), IpAddr::V4(b)) if prefix <= 32 => {
            if prefix == 0 {
                return true;
            }
            let mask = u32::MAX << (32 - prefix);
            (u32::from(a) & mask) == (u32::from(b) & mask)
        }
        (IpAddr::V6(a), IpAddr::V6(b)) if prefix <= 128 => {
            if prefix == 0 {
                return true;
            }
            let mask = u128::MAX << (128 - prefix);
            (u128::from(a) & mask) == (u128::from(b) & mask)
        }
        _ => false,
    }
}

pub fn connection_matches_user_rule(
    host: &str,
    dst_ip: &str,
    process: &str,
    rule_payload: &str,
    rule: &ProxyUserRule,
) -> bool {
    let target_val = rule.payload.trim();
    if target_val.is_empty() {
        return false;
    }
    if !rule_payload.is_empty() && rule_payload.eq_ignore_ascii_case(target_val) {
        return true;
    }
    match rule.kind.trim().to_uppercase().as_str() {
        "DOMAIN" => host.trim().eq_ignore_ascii_case(target_val),
        "DOMAIN-SUFFIX" => domain_matches_pattern(host.trim(), target_val),
        "DOMAIN-KEYWORD" => host
            .to_ascii_lowercase()
            .contains(&target_val.to_ascii_lowercase()),
        "PROCESS-NAME" => {
            let p_low = process.to_ascii_lowercase();
            let t_low = target_val.to_ascii_lowercase();
            p_low == t_low || p_low.contains(&t_low)
        }
        "IP-CIDR" => ip_matches_cidr(dst_ip, target_val),
        _ => false,
    }
}

/// Closes ONLY live connections matching the changed rules (`DELETE /connections/:id`),
/// leaving unaffected AI streams, downloads, and daemon heartbeats 100% uninterrupted.
pub fn close_connections_matching_rules(changed_rules: &[ProxyUserRule]) -> Result<usize, String> {
    if changed_rules.is_empty() {
        return Ok(0);
    }
    let (_, body) = mihomo_request("GET", "/connections", None, "2.5")?;
    let parsed: Value =
        serde_json::from_str(&body).map_err(|e| format!("解析活跃连接响应失败: {}", e))?;
    let Some(conns) = parsed.get("connections").and_then(Value::as_array) else {
        return Ok(0);
    };

    let mut closed = 0usize;
    for c in conns {
        let Some(id) = c.get("id").and_then(Value::as_str) else {
            continue;
        };
        let meta = c.get("metadata");
        let host = meta
            .and_then(|m| m.get("host"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| meta.and_then(|m| m.get("sniffHost")).and_then(Value::as_str))
            .unwrap_or("");
        let dst_ip = meta
            .and_then(|m| m.get("destinationIP"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let process = meta
            .and_then(|m| m.get("process"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let rule_payload = c
            .get("rulePayload")
            .and_then(Value::as_str)
            .unwrap_or("");

        if changed_rules
            .iter()
            .any(|r| connection_matches_user_rule(host, dst_ip, process, rule_payload, r))
            && close_single_mihomo_connection(id).is_ok()
        {
            closed += 1;
        }
    }
    Ok(closed)
}

fn classify_chain_channel(chains: &[String]) -> &'static str {
    if chains.iter().any(|c| c == AI_GROUP) {
        "ai"
    } else if chains.iter().any(|c| c.eq_ignore_ascii_case("DIRECT")) {
        "direct"
    } else if chains
        .iter()
        .any(|c| c.to_uppercase().starts_with("REJECT"))
    {
        "reject"
    } else if chains.iter().any(|c| !c.is_empty()) {
        "main"
    } else {
        "other"
    }
}

pub(crate) fn parse_concord_rss_mb_from_ps(text: &str) -> Option<f64> {
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((rss_str, comm_rest)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(rss_kb) = rss_str.parse::<f64>() else {
            continue;
        };
        let comm = comm_rest.trim();
        if comm.ends_with("/concord") || comm == "concord" {
            return Some((rss_kb / 1024.0 * 10.0).round() / 10.0);
        }
    }
    None
}

fn sample_native_concord_rss_mb() -> Option<f64> {
    #[cfg(unix)]
    {
        let out = Command::new("ps")
            .args(["-axo", "rss=,comm="])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        parse_concord_rss_mb_from_ps(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

pub fn inspect_live_connections_overview() -> LiveConnectionsOverview {
    let native_active = is_native_concord_active();
    let Ok((_, body)) = mihomo_request("GET", "/connections", None, "2.5") else {
        return LiveConnectionsOverview {
            engine_active: false,
            native_concord: native_active,
            core_memory_mb: None,
            bbr_enabled: native_active,
            tcp_concurrent_enabled: native_active,
            active_count: 0,
            upload_total_bytes: 0,
            download_total_bytes: 0,
            up_rate_bps: Some(0),
            down_rate_bps: Some(0),
            connections: Vec::new(),
        };
    };

    let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let upload_total_bytes = parsed
        .get("uploadTotal")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let download_total_bytes = parsed
        .get("downloadTotal")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let mut items = Vec::new();
    if let Some(arr) = parsed.get("connections").and_then(Value::as_array) {
        for c in arr {
            let id = c
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                continue;
            }
            let meta = c.get("metadata");
            let host = meta
                .and_then(|m| m.get("host"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| meta.and_then(|m| m.get("sniffHost")).and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            let destination_ip = meta
                .and_then(|m| m.get("destinationIP"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let destination_port = meta
                .and_then(|m| m.get("destinationPort"))
                .and_then(|v| {
                    v.as_str()
                        .map(String::from)
                        .or_else(|| v.as_u64().map(|n| n.to_string()))
                })
                .unwrap_or_default();
            let network = meta
                .and_then(|m| m.get("network"))
                .and_then(Value::as_str)
                .unwrap_or("tcp")
                .to_uppercase();
            let process = meta
                .and_then(|m| m.get("process"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let rule = c
                .get("rule")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let rule_payload = c
                .get("rulePayload")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let raw_chains: Vec<String> = c
                .get("chains")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let channel_tag = classify_chain_channel(&raw_chains).to_string();
            let chain_summary = raw_chains
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" → ");
            let upload_bytes = c.get("upload").and_then(Value::as_u64).unwrap_or(0);
            let download_bytes = c.get("download").and_then(Value::as_u64).unwrap_or(0);
            let start = c
                .get("start")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            items.push(LiveConnectionItem {
                id,
                host,
                destination_ip,
                destination_port,
                network,
                process,
                rule,
                rule_payload,
                chain_summary,
                channel_tag,
                upload_bytes,
                download_bytes,
                start,
            });
        }
    }

    items.sort_by(|a, b| {
        (b.download_bytes + b.upload_bytes)
            .cmp(&(a.download_bytes + a.upload_bytes))
            .then_with(|| b.start.cmp(&a.start))
    });

    let active_count = items.len();
    items.truncate(150);

    LiveConnectionsOverview {
        engine_active: true,
        native_concord: native_active,
        core_memory_mb: if native_active {
            sample_native_concord_rss_mb()
        } else {
            None
        },
        bbr_enabled: native_active,
        tcp_concurrent_enabled: native_active,
        active_count,
        upload_total_bytes,
        download_total_bytes,
        up_rate_bps: None,
        down_rate_bps: None,
        connections: items,
    }
}
