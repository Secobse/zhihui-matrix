use serde_yaml::Value;
use std::collections::{HashMap, HashSet};

pub const CORE_REGIONS: [&str; 8] = ["HK", "JP", "SG", "US", "TW", "KR", "DE", "UK"];

/// High-precision pseudo-info node phrases (narrowed so legitimate nodes like "大流量专线" or "高级套餐 IPLC" are NEVER misclassified).
const PSEUDO_NODE_PHRASES: &[&str] = &[
    "到期",
    "重置",
    "剩余流量",
    "流量剩余",
    "可用流量",
    "总流量",
    "已用流量",
    "流量:",
    "流量：",
    "获取:",
    "获取：",
    "套餐到期",
    "订阅到期",
    "更新订阅",
    "订阅更新",
    "请更新",
    "获取最新",
    "官网",
    "网址",
    "群组",
    "频道",
    "公告",
    "客服",
    "expire",
];

#[derive(Debug, Clone)]
pub struct ClassifiedProxyNode {
    pub name: String,
    pub region: String,
    pub protocol: String,
    pub raw: Value,
}

pub fn is_pseudo_info_node(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    let low = trimmed.to_lowercase();
    PSEUDO_NODE_PHRASES.iter().any(|kw| low.contains(kw))
        || low.contains("traffic:")
        || low.contains("website")
}

fn has_dummy_proxy_endpoint(entry: &Value) -> bool {
    if let Some(srv) = entry.get("server").and_then(|v| v.as_str()) {
        let s = srv.trim().to_lowercase();
        if s == "127.0.0.1" || s == "0.0.0.0" || s == "localhost" || s.is_empty() {
            return true;
        }
    }
    if let Some(port) = entry.get("port").and_then(|v| v.as_u64()) {
        if port <= 1 {
            return true;
        }
    }
    false
}

fn detect_region_from_flag_emoji(text: &str) -> Option<&'static str> {
    let flags = [
        ("🇭🇰", "HK"),
        ("🇯🇵", "JP"),
        ("🇸🇬", "SG"),
        ("🇺🇸", "US"),
        ("🇹🇼", "TW"),
        ("🇰🇷", "KR"),
        ("🇩🇪", "DE"),
        ("🇬🇧", "UK"),
    ];
    for (flag, code) in flags {
        if text.contains(flag) {
            return Some(code);
        }
    }
    None
}

fn detect_region_from_keywords(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase();
    let rules: &[(&[&str], &str)] = &[
        (&["香港", "hong kong", "hongkong", "hkg"], "HK"),
        (
            &["日本", "东京", "大阪", "japan", "tokyo", "osaka", "nrt", "kix"],
            "JP",
        ),
        (&["新加坡", "狮城", "singapore", "sin"], "SG"),
        (
            &[
                "美国",
                "洛杉矶",
                "圣何塞",
                "硅谷",
                "西雅图",
                "达拉斯",
                "纽约",
                "united states",
                "america",
                "los angeles",
                "san jose",
                "seattle",
                "lax",
                "sjc",
            ],
            "US",
        ),
        (&["台湾", "台北", "新北", "taiwan", "taipei", "tpe"], "TW"),
        (&["韩国", "首尔", "korea", "seoul", "icn"], "KR"),
        (&["德国", "法兰克福", "germany", "frankfurt", "fra"], "DE"),
        (&["英国", "伦敦", "united kingdom", "london", "lhr"], "UK"),
    ];
    for (kws, code) in rules {
        if kws.iter().any(|kw| low.contains(kw)) {
            return Some(code);
        }
    }

    let tokens: Vec<&str> = low
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty())
        .collect();
    for (tok, code) in [
        ("hk", "HK"),
        ("jp", "JP"),
        ("sg", "SG"),
        ("us", "US"),
        ("usa", "US"),
        ("tw", "TW"),
        ("kr", "KR"),
        ("de", "DE"),
        ("uk", "UK"),
        ("gb", "UK"),
    ] {
        if tokens.contains(&tok) {
            return Some(code);
        }
    }
    None
}

/// 3-tier region classifier:
/// Tier 1: Native region group hint from subscription `proxy-groups`
/// Tier 2: ISO-3166 flag emoji (`🇭🇰` -> `HK`, `🇯🇵` -> `JP`, ...)
/// Tier 3: City/country/IATA keyword & token boundary match
pub fn classify_node_region(name: &str, native_group_hint: Option<&str>) -> String {
    if let Some(hint) = native_group_hint {
        if let Some(c) =
            detect_region_from_flag_emoji(hint).or_else(|| detect_region_from_keywords(hint))
        {
            return c.to_string();
        }
    }
    if let Some(c) = detect_region_from_flag_emoji(name) {
        return c.to_string();
    }
    if let Some(c) = detect_region_from_keywords(name) {
        return c.to_string();
    }
    "OTHER".to_string()
}

fn build_native_group_region_hints(doc: &Value) -> HashMap<String, String> {
    let mut hints = HashMap::new();
    let Some(groups) = doc.get("proxy-groups").and_then(|g| g.as_sequence()) else {
        return hints;
    };
    for grp in groups {
        let Some(gname) = grp.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(region) =
            detect_region_from_flag_emoji(gname).or_else(|| detect_region_from_keywords(gname))
        else {
            continue;
        };
        if let Some(members) = grp.get("proxies").and_then(|p| p.as_sequence()) {
            for m in members {
                if let Some(mname) = m.as_str() {
                    hints
                        .entry(mname.to_string())
                        .or_insert_with(|| region.to_string());
                }
            }
        }
    }
    hints
}

pub fn extract_and_classify_subscription_nodes(doc: &Value) -> Vec<ClassifiedProxyNode> {
    let hints = build_native_group_region_hints(doc);
    let Some(proxies) = doc.get("proxies").and_then(|p| p.as_sequence()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen_names = HashSet::new();

    for entry in proxies {
        let Some(name) = entry
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if is_pseudo_info_node(name)
            || has_dummy_proxy_endpoint(entry)
            || !seen_names.insert(name.to_string())
        {
            continue;
        }
        let protocol = entry
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_lowercase();
        if protocol == "tailscale" {
            continue;
        }
        let region = classify_node_region(name, hints.get(name).map(|s| s.as_str()));
        out.push(ClassifiedProxyNode {
            name: name.to_string(),
            region,
            protocol,
            raw: entry.clone(),
        });
    }
    out
}

pub fn summarize_region_counts(nodes: &[ClassifiedProxyNode]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for n in nodes {
        if n.region != "OTHER" {
            *counts.entry(n.region.clone()).or_insert(0) += 1;
        }
    }
    counts
}

pub fn filter_nodes_strictly_for_region<'a>(
    nodes: &'a [ClassifiedProxyNode],
    locked_region: &str,
) -> Vec<&'a ClassifiedProxyNode> {
    let target = locked_region.trim().to_uppercase();
    nodes.iter().filter(|n| n.region == target).collect()
}

pub fn ordered_available_regions(region_counts: &HashMap<String, usize>) -> Vec<String> {
    let mut out: Vec<String> = CORE_REGIONS
        .iter()
        .filter(|c| region_counts.get(**c).copied().unwrap_or(0) > 0)
        .map(|c| (*c).to_string())
        .collect();
    if out.is_empty() {
        out = vec![
            "HK".to_string(),
            "JP".to_string(),
            "SG".to_string(),
            "US".to_string(),
            "TW".to_string(),
        ];
    }
    out
}
