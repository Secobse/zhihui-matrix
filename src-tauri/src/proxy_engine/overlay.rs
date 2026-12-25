//! FlClash-style overlay on top of the subscription's own policy structure.
//!
//! The subscription keeps its native `proxy-groups` and `rules` (thousands of maintained CDN / SaaS
//! rules that browsers and embedded WebViews depend on). 智绘矩阵 only:
//! 1. converts pure-node manual `select` groups (e.g. `HK` / `JP`) into same-name `fallback` groups so a
//!    dead node fails over automatically while a manually pinned node is still honoured;
//! 2. injects one `🤖 AI` selector for AI tools;
//! 3. prepends a small set of local guard rules (loopback / intranet / Tailscale / QUIC / user rules).
use super::synthesizer::{
    format_user_rule_line, is_low_multiplier_budget_node, resolve_rule_outbound,
    AI_DEDICATED_DOMAINS, AI_DEDICATED_KEYWORDS,
};
use super::types::{ProxyUserRule, AI_GROUP};
use serde_yaml::{Mapping, Value};
use std::collections::HashSet;

pub const HEALTH_CHECK_URL: &str = "https://www.gstatic.com/generate_204";
const FALLBACK_GROUP_NAME: &str = "♻️ 自动选择";
const DEFAULT_MAIN_GROUP: &str = "🚀 默认代理";

#[derive(Debug, Clone)]
pub struct OverlayGroups {
    pub groups: Vec<Value>,
    /// First native group (conventionally the "node selection" group) used for `MAIN` user rules.
    pub main_group: String,
    /// Pure-node groups converted to auto-failover (`fallback`), in subscription order.
    pub region_groups: Vec<String>,
    /// Every group name present in the synthesized config (including `🤖 AI`).
    pub group_names: Vec<String>,
}

fn s(val: &str) -> Value {
    Value::String(val.to_string())
}

fn str_field<'a>(m: &'a Mapping, key: &str) -> Option<&'a str> {
    m.get(s(key)).and_then(Value::as_str)
}

fn list_field(m: &Mapping, key: &str) -> Vec<String> {
    m.get(s(key))
        .and_then(Value::as_sequence)
        .map(|seq| seq.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// Names of every concrete proxy declared in the subscription's `proxies` list.
pub fn subscription_proxy_names(doc: &Value) -> Vec<String> {
    doc.get("proxies")
        .and_then(Value::as_sequence)
        .map(|seq| {
            seq.iter()
                .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Region keywords used to put the preferred AI region first inside the `🤖 AI` selector.
fn region_keywords(code: &str) -> &'static [&'static str] {
    match code.trim().to_ascii_uppercase().as_str() {
        "JP" => &["JP", "日本", "JAPAN", "🇯🇵"],
        "US" => &["US", "美国", "UNITED STATES", "🇺🇸"],
        "SG" => &["SG", "新加坡", "狮城", "SINGAPORE", "🇸🇬"],
        "HK" => &["HK", "香港", "HONG KONG", "🇭🇰"],
        "TW" => &["TW", "台湾", "TAIWAN", "🇹🇼"],
        "KR" => &["KR", "韩国", "KOREA", "🇰🇷"],
        "UK" => &["UK", "英国", "UNITED KINGDOM", "🇬🇧"],
        _ => &[],
    }
}

fn matches_region(group_name: &str, code: &str) -> bool {
    let upper = group_name.to_uppercase();
    region_keywords(code).iter().any(|kw| {
        if kw.chars().all(|c| c.is_ascii_alphabetic()) && kw.len() == 2 {
            upper == *kw || upper.split(|c: char| !c.is_ascii_alphanumeric()).any(|t| t == *kw)
        } else {
            upper.contains(kw)
        }
    })
}

/// Budget nodes keep their relative order but move to the end of a failover list.
fn order_budget_last(members: &[String]) -> Vec<String> {
    let (budget, full): (Vec<String>, Vec<String>) = members
        .iter()
        .cloned()
        .partition(|m| is_low_multiplier_budget_node(m));
    full.into_iter().chain(budget).collect()
}

fn fallback_group(name: &str, members: &[String]) -> Mapping {
    let mut gm = Mapping::new();
    gm.insert(s("name"), s(name));
    gm.insert(s("type"), s("fallback"));
    gm.insert(
        s("proxies"),
        Value::Sequence(order_budget_last(members).iter().map(|m| s(m)).collect()),
    );
    gm.insert(s("url"), s(HEALTH_CHECK_URL));
    gm.insert(s("interval"), Value::Number(120.into()));
    gm.insert(s("timeout"), Value::Number(3000.into()));
    gm.insert(s("max-failed-times"), Value::Number(2.into()));
    gm.insert(s("lazy"), Value::Bool(true));
    gm
}

fn select_group(name: &str, members: &[String]) -> Mapping {
    let mut gm = Mapping::new();
    gm.insert(s("name"), s(name));
    gm.insert(s("type"), s("select"));
    gm.insert(s("proxies"), Value::Sequence(members.iter().map(|m| s(m)).collect()));
    gm
}

fn is_pure_node_select(gm: &Mapping, proxy_names: &HashSet<&str>) -> bool {
    let ty = str_field(gm, "type").unwrap_or("").to_ascii_lowercase();
    let members = list_field(gm, "proxies");
    ty == "select"
        && gm.get(s("use")).is_none()
        && members.len() >= 2
        && members.iter().all(|m| proxy_names.contains(m.as_str()))
}

/// Builds the synthesized `proxy-groups`: native groups preserved (pure-node selectors upgraded to
/// failover) plus the injected `🤖 AI` selector placed right after the main group.
pub fn build_overlay_groups(sub_doc: &Value, ai_region: &str) -> Result<OverlayGroups, String> {
    let proxy_names = subscription_proxy_names(sub_doc);
    let has_providers = sub_doc
        .get("proxy-providers")
        .and_then(Value::as_mapping)
        .map(|m| !m.is_empty())
        .unwrap_or(false);
    if proxy_names.is_empty() && !has_providers {
        return Err("当前订阅无有效节点，无法合成 Concord 配置".to_string());
    }
    let name_set: HashSet<&str> = proxy_names.iter().map(String::as_str).collect();

    let mut groups: Vec<Value> = Vec::new();
    let mut region_groups = Vec::new();
    let native: Vec<Mapping> = sub_doc
        .get("proxy-groups")
        .and_then(Value::as_sequence)
        .map(|seq| seq.iter().filter_map(|g| g.as_mapping().cloned()).collect())
        .unwrap_or_default();

    for gm in native {
        let Some(name) = str_field(&gm, "name").map(String::from) else {
            continue;
        };
        if name == AI_GROUP {
            continue;
        }
        if is_pure_node_select(&gm, &name_set) {
            groups.push(Value::Mapping(fallback_group(&name, &list_field(&gm, "proxies"))));
            region_groups.push(name);
        } else {
            groups.push(Value::Mapping(gm));
        }
    }

    if groups.is_empty() {
        // Plain node-list subscription: one auto-failover pool + one manual selector.
        groups.push(Value::Mapping(fallback_group(FALLBACK_GROUP_NAME, &proxy_names)));
        let mut members = vec![FALLBACK_GROUP_NAME.to_string()];
        members.extend(proxy_names.iter().cloned());
        groups.insert(0, Value::Mapping(select_group(DEFAULT_MAIN_GROUP, &members)));
        region_groups.push(FALLBACK_GROUP_NAME.to_string());
    }

    let main_group = groups[0]
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_MAIN_GROUP)
        .to_string();

    let mut ai_members: Vec<String> = region_groups
        .iter()
        .filter(|g| matches_region(g, ai_region))
        .cloned()
        .collect();
    for g in &region_groups {
        if !ai_members.contains(g) {
            ai_members.push(g.clone());
        }
    }
    if !ai_members.contains(&main_group) {
        ai_members.push(main_group.clone());
    }
    groups.insert(1, Value::Mapping(select_group(AI_GROUP, &ai_members)));

    let group_names = groups
        .iter()
        .filter_map(|g| g.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    Ok(OverlayGroups {
        groups,
        main_group,
        region_groups,
        group_names,
    })
}

pub struct RuleInputs<'a> {
    pub user_rules: &'a [ProxyUserRule],
    pub guard_direct_rules: &'a [String],
    pub has_geosite: bool,
    pub overlay: &'a OverlayGroups,
    pub native_rules: Vec<String>,
}

/// Prepends local guard rules ahead of the subscription's native rule chain:
/// user DIRECT/REJECT → loopback / intranet / Tailscale DIRECT → overseas QUIC reject →
/// user proxy rules → built-in AI domains → native subscription rules (→ MATCH).
pub fn assemble_rules(input: RuleInputs<'_>) -> Vec<String> {
    let ov = input.overlay;
    let mut seen: HashSet<String> = HashSet::new();
    let mut rules: Vec<String> = Vec::new();
    let mut push = |line: String, rules: &mut Vec<String>| {
        if seen.insert(line.clone()) {
            rules.push(line);
        }
    };
    let outbound_of = |r: &ProxyUserRule| {
        resolve_rule_outbound(&r.target, &ov.main_group, AI_GROUP, &ov.group_names)
    };

    for r in input.user_rules.iter().filter(|r| matches!(r.target.as_str(), "DIRECT" | "REJECT")) {
        if let Some(line) = format_user_rule_line(r, &outbound_of(r)) {
            push(line, &mut rules);
        }
    }
    for cidr in ["127.0.0.0/8", "169.254.0.0/16", "224.0.0.0/4"] {
        push(format!("IP-CIDR,{},DIRECT,no-resolve", cidr), &mut rules);
    }
    push("DOMAIN,localhost,DIRECT".to_string(), &mut rules);
    for dr in input.guard_direct_rules {
        push(dr.clone(), &mut rules);
    }
    for d in ["captive.apple.com", "time.apple.com"] {
        push(format!("DOMAIN,{},DIRECT", d), &mut rules);
    }
    if input.has_geosite {
        // Overseas QUIC is rejected so Chromium / WebViews fall back to TCP HTTP/2 in <1ms
        // instead of stalling on UDP over TCP-based tunnels.
        push(
            "AND,((NETWORK,UDP),(DST-PORT,443),(NOT,((GEOSITE,cn)))),REJECT".to_string(),
            &mut rules,
        );
    }
    for r in input.user_rules.iter().filter(|r| !matches!(r.target.as_str(), "DIRECT" | "REJECT")) {
        if let Some(line) = format_user_rule_line(r, &outbound_of(r)) {
            push(line, &mut rules);
        }
    }
    for d in AI_DEDICATED_DOMAINS {
        push(format!("DOMAIN-SUFFIX,{},{}", d, AI_GROUP), &mut rules);
    }
    for kw in AI_DEDICATED_KEYWORDS {
        push(format!("DOMAIN-KEYWORD,{},{}", kw, AI_GROUP), &mut rules);
    }

    let mut has_match = false;
    for line in input.native_rules {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.to_ascii_uppercase().starts_with("MATCH,") {
            has_match = true;
        }
        rules.push(trimmed.to_string());
    }
    if !has_match {
        rules.push("GEOIP,CN,DIRECT".to_string());
        rules.push(format!("MATCH,{}", ov.main_group));
    }
    rules
}

pub fn native_rules_of(sub_doc: &Value) -> Vec<String> {
    sub_doc
        .get("rules")
        .and_then(Value::as_sequence)
        .map(|seq| seq.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod overlay_tests;
