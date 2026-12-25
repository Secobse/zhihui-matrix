use super::*;
use crate::models::BridgeConfig;
use crate::proxy_engine::synthesizer::{synthesize_concord_yaml, SynthesisParams};

const SUB: &str = r#"
port: 7890
dns:
  enable: true
  listen: 127.0.0.1:1053
  proxy-server-nameserver: [udp://127.0.0.1:1053]
  fake-ip-filter: ['+.sub-only.example']
hosts:
  a.node.example: b.node.example
proxies:
  - {name: '🇯🇵 日用 日本[0.2]', type: anytls, server: a.node.example, port: 1, password: x, skip-cert-verify: true}
  - {name: '🇯🇵 日本 01', type: ss, server: a.node.example, port: 2, cipher: aes-128-gcm, password: x}
  - {name: '🇯🇵 日本 02', type: ss, server: a.node.example, port: 3, cipher: aes-128-gcm, password: x}
  - {name: '🇭🇰 香港 01', type: ss, server: a.node.example, port: 4, cipher: aes-128-gcm, password: x}
  - {name: '🇭🇰 香港 02', type: ss, server: a.node.example, port: 5, cipher: aes-128-gcm, password: x}
proxy-groups:
  - {name: Proxies, type: select, proxies: [HK, JP, '🇯🇵 日本 01']}
  - {name: OpenAI, type: select, proxies: [Proxies, JP, HK]}
  - {name: Final, type: select, proxies: [Proxies, DIRECT]}
  - {name: HK, type: select, proxies: ['🇭🇰 香港 01', '🇭🇰 香港 02']}
  - {name: JP, type: select, proxies: ['🇯🇵 日用 日本[0.2]', '🇯🇵 日本 01', '🇯🇵 日本 02']}
rules:
  - DOMAIN-SUFFIX,openai.com,OpenAI
  - GEOIP,CN,DIRECT
  - MATCH,Final
"#;

fn doc() -> Value {
    serde_yaml::from_str(SUB).unwrap()
}

fn group<'a>(ov: &'a OverlayGroups, name: &str) -> &'a Value {
    ov.groups
        .iter()
        .find(|g| g.get("name").and_then(Value::as_str) == Some(name))
        .unwrap_or_else(|| panic!("group {name} missing"))
}

fn members(g: &Value) -> Vec<String> {
    g.get("proxies")
        .and_then(Value::as_sequence)
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

fn rule(kind: &str, payload: &str, target: &str) -> ProxyUserRule {
    ProxyUserRule {
        id: format!("{kind}-{payload}"),
        kind: kind.into(),
        payload: payload.into(),
        target: target.into(),
        enabled: true,
        note: String::new(),
    }
}

#[test]
fn pure_node_selects_become_fallback_with_budget_last() {
    let ov = build_overlay_groups(&doc(), "JP").unwrap();
    assert_eq!(ov.main_group, "Proxies");
    assert_eq!(ov.region_groups, vec!["HK".to_string(), "JP".to_string()]);
    let jp = group(&ov, "JP");
    assert_eq!(jp.get("type").and_then(Value::as_str), Some("fallback"));
    assert_eq!(members(jp).last().unwrap(), "🇯🇵 日用 日本[0.2]");
    assert_eq!(jp.get("url").and_then(Value::as_str), Some(HEALTH_CHECK_URL));
    assert_eq!(jp.get("interval").and_then(Value::as_u64), Some(120));
    assert_eq!(jp.get("timeout").and_then(Value::as_u64), Some(3000));
    assert_eq!(jp.get("max-failed-times").and_then(Value::as_u64), Some(2));
    // Mixed / service groups stay untouched.
    assert_eq!(group(&ov, "Proxies").get("type").and_then(Value::as_str), Some("select"));
    assert_eq!(group(&ov, "OpenAI").get("type").and_then(Value::as_str), Some("select"));
}

#[test]
fn ai_group_injected_after_main_with_preferred_region_first() {
    let ov = build_overlay_groups(&doc(), "JP").unwrap();
    assert_eq!(ov.groups[1].get("name").and_then(Value::as_str), Some(AI_GROUP));
    assert_eq!(members(&ov.groups[1]), vec!["JP", "HK", "Proxies"]);
    assert!(ov.group_names.contains(&AI_GROUP.to_string()));
    let ov_hk = build_overlay_groups(&doc(), "HK").unwrap();
    assert_eq!(members(&ov_hk.groups[1])[0], "HK");
}

#[test]
fn node_list_only_subscription_gets_default_groups() {
    let d: Value = serde_yaml::from_str(
        "proxies:\n  - {name: n1, type: ss, server: x, port: 1, cipher: aes-128-gcm, password: x}\n  - {name: n2, type: ss, server: x, port: 2, cipher: aes-128-gcm, password: x}\n",
    )
    .unwrap();
    let ov = build_overlay_groups(&d, "JP").unwrap();
    assert_eq!(ov.main_group, DEFAULT_MAIN_GROUP);
    assert_eq!(ov.groups[1].get("name").and_then(Value::as_str), Some(AI_GROUP));
    assert_eq!(group(&ov, FALLBACK_GROUP_NAME).get("type").and_then(Value::as_str), Some("fallback"));
    assert!(build_overlay_groups(&serde_yaml::from_str("proxies: []").unwrap(), "JP").is_err());
}

#[test]
fn rules_keep_guard_order_and_native_tail() {
    let d = doc();
    let ov = build_overlay_groups(&d, "JP").unwrap();
    let user = vec![
        rule("DOMAIN-SUFFIX", "corp.example", "DIRECT"),
        rule("DOMAIN-SUFFIX", "tool.example", "AI"),
        rule("DOMAIN-SUFFIX", "video.example", "OpenAI"),
        rule("DOMAIN-SUFFIX", "unknown.example", "NoSuchGroup"),
    ];
    let guard = vec!["DOMAIN-SUFFIX,ts.net,DIRECT".to_string()];
    let rules = assemble_rules(RuleInputs {
        user_rules: &user,
        guard_direct_rules: &guard,
        has_geosite: true,
        overlay: &ov,
        native_rules: native_rules_of(&d),
    });
    let pos = |needle: &str| rules.iter().position(|r| r == needle).unwrap_or_else(|| panic!("{needle}"));
    assert_eq!(rules[0], "DOMAIN-SUFFIX,corp.example,DIRECT");
    assert!(pos("IP-CIDR,127.0.0.0/8,DIRECT,no-resolve") < pos("DOMAIN-SUFFIX,ts.net,DIRECT"));
    let quic = pos("AND,((NETWORK,UDP),(DST-PORT,443),(NOT,((GEOSITE,cn)))),REJECT");
    assert!(quic < pos(&format!("DOMAIN-SUFFIX,tool.example,{}", AI_GROUP)));
    assert!(pos("DOMAIN-SUFFIX,video.example,OpenAI") < pos("DOMAIN-SUFFIX,openai.com,OpenAI"));
    assert!(rules.contains(&"DOMAIN-SUFFIX,unknown.example,Proxies".to_string()));
    assert_eq!(rules.last().unwrap(), "MATCH,Final");
    assert_eq!(rules.iter().filter(|r| r.starts_with("MATCH,")).count(), 1);

    let no_geo = assemble_rules(RuleInputs {
        user_rules: &[],
        guard_direct_rules: &[],
        has_geosite: false,
        overlay: &ov,
        native_rules: vec![],
    });
    assert!(!no_geo.iter().any(|r| r.contains("GEOSITE")));
    assert_eq!(no_geo.last().unwrap(), "MATCH,Proxies");
}

#[test]
fn synthesized_yaml_owns_networking_and_passes_native_structure() {
    let d = doc();
    let cfg = BridgeConfig {
        internal_domains: vec!["corp.example".into()],
        ..BridgeConfig::default()
    };
    let dhcp = vec!["192.168.2.1".to_string()];
    let yaml = synthesize_concord_yaml(&SynthesisParams {
        subscription_doc: &d,
        mixed_port: 17990,
        controller_port: 19190,
        controller_secret: "s",
        tun_enabled: true,
        outbound_mode: "rule",
        ai_region: "JP",
        bridge_cfg: &cfg,
        detected_dhcp_dns: &dhcp,
        user_rules: &[],
        has_geosite: false,
        tailscale_iface: Some("utun8"),
    })
    .unwrap();
    let out: Value = serde_yaml::from_str(&yaml).unwrap();
    assert_eq!(out.get("mixed-port").and_then(Value::as_u64), Some(17990));
    assert!(out.get("port").is_none());
    assert_eq!(
        out.get("hosts").and_then(|h| h.get("a.node.example")).and_then(Value::as_str),
        Some("b.node.example")
    );
    // Concord does not evaluate Mihomo `hosts:` CNAME aliases for `proxies[].server`, so synthesis resolves them eagerly
    // while preserving original SNI on TLS-based protocols and injecting AnyTLS 25s idle-session recycling.
    let proxies = out.get("proxies").and_then(Value::as_sequence).unwrap();
    assert_eq!(proxies[0].get("server").and_then(Value::as_str), Some("b.node.example"));
    assert_eq!(proxies[0].get("sni").and_then(Value::as_str), Some("a.node.example"));
    assert_eq!(proxies[0].get("idle-session-check-interval").and_then(Value::as_u64), Some(15));
    assert_eq!(proxies[0].get("idle-session-timeout").and_then(Value::as_u64), Some(25));
    assert_eq!(proxies[0].get("min-idle-session").and_then(Value::as_u64), Some(0));
    assert!(proxies[1].get("idle-session-timeout").is_none());
    let dns = out.get("dns").unwrap();
    assert!(dns.get("listen").is_none());
    assert_eq!(dns.get("fake-ip-ttl").and_then(Value::as_u64), Some(1));
    assert_eq!(
        dns.get("direct-nameserver-follow-policy").and_then(Value::as_bool),
        Some(true)
    );
    for key in ["nameserver", "direct-nameserver", "proxy-server-nameserver"] {
        let servers: Vec<&str> = dns
            .get(key)
            .and_then(Value::as_sequence)
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(servers, vec!["https://223.5.5.5/dns-query", "https://223.6.6.6/dns-query"]);
    }
    let policy = dns.get("nameserver-policy").unwrap();
    assert_eq!(policy.get("+.ts.net").unwrap()[0].as_str(), Some("100.100.100.100#utun8"));
    assert_eq!(policy.get("+.corp.example").unwrap()[0].as_str(), Some("192.168.2.1"));
    let filters: Vec<&str> = dns
        .get("fake-ip-filter")
        .and_then(Value::as_sequence)
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(filters.contains(&"+.sub-only.example"));
    assert!(filters.contains(&"+.qq.com"));
    assert_eq!(out.get("tun").and_then(|t| t.get("enable")).and_then(Value::as_bool), Some(true));
    let groups = out.get("proxy-groups").and_then(Value::as_sequence).unwrap();
    assert_eq!(groups[1].get("name").and_then(Value::as_str), Some(AI_GROUP));
    let rules = out.get("rules").and_then(Value::as_sequence).unwrap();
    assert!(!rules.iter().any(|r| r.as_str().unwrap_or("").contains("GEOSITE")));
    assert_eq!(rules.last().and_then(Value::as_str), Some("MATCH,Final"));
}
