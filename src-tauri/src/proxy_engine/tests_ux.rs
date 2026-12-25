//! Unit tests for UX hardening: daemon health classification, log-tail reading, log rotation,
//! region-lock auto-adjust notices, access-mode outcome copy, and nethelper protocol checks.
use super::daemon::render_safe_idle_yaml;
use super::daemon_health::{
    classify_daemon_health, read_last_nonempty_line, truncate_log_if_oversized, DeployStage,
    HEALTH_CRASHING, HEALTH_HELPER_MISSING, HEALTH_NOT_INSTALLED, HEALTH_ONLINE,
};
use super::engine_notice::{
    access_mode_switch_message, push_engine_notice, take_engine_notices,
    AccessModeOutcome,
};
use super::nethelper::{
    handle_single_connection, is_nethelper_protocol_compatible, probe_nethelper_protocol,
    NETHELPER_PROTOCOL_VERSION,
};
use super::synthesizer::{synthesize_concord_yaml, SynthesisParams};
use crate::models::BridgeConfig;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;

const SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn temp_file(name: &str, content: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhihui_matrix_ux_tests_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    path
}

#[test]
fn test_log_tail_returns_last_nonempty_line_and_handles_missing_file() {
    let p = temp_file("small.log", b"first line\nlevel=fatal msg=\"bad yaml\"\n\n   \n");
    assert_eq!(
        read_last_nonempty_line(&p, 4096).as_deref(),
        Some("level=fatal msg=\"bad yaml\"")
    );
    let missing = std::env::temp_dir().join("zhihui_matrix_ux_missing_log_does_not_exist.log");
    assert!(read_last_nonempty_line(&missing, 4096).is_none());
    let empty = temp_file("empty.log", b"");
    assert!(read_last_nonempty_line(&empty, 4096).is_none());
}

#[test]
fn test_log_tail_reads_only_trailing_window_of_large_file() {
    let mut big = Vec::new();
    for i in 0..5000 {
        big.extend_from_slice(format!("noise line {i} xxxxxxxxxxxxxxxxxxxxxxxx\n").as_bytes());
    }
    big.extend_from_slice("致命错误：解析配置失败\n".as_bytes());
    let p = temp_file("big.log", &big);
    assert_eq!(
        read_last_nonempty_line(&p, 4096).as_deref(),
        Some("致命错误：解析配置失败")
    );
    // A single gigantic line is truncated to a bounded length.
    let long = "e".repeat(10_000);
    let p2 = temp_file("long.log", long.as_bytes());
    let tail = read_last_nonempty_line(&p2, 4096).unwrap();
    assert!(tail.chars().count() <= 301);
    assert!(tail.ends_with('…'));
}

#[test]
fn test_log_rotation_truncates_only_oversized_files() {
    let small = temp_file("rotate_small.log", b"keep me\n");
    assert!(!truncate_log_if_oversized(&small, 1024));
    assert_eq!(std::fs::read(&small).unwrap(), b"keep me\n");

    let big = temp_file("rotate_big.log", &vec![b'x'; 4096]);
    assert!(truncate_log_if_oversized(&big, 1024));
    assert_eq!(std::fs::metadata(&big).unwrap().len(), 0);

    let missing = std::env::temp_dir().join("zhihui_matrix_ux_rotate_missing.log");
    assert!(!truncate_log_if_oversized(&missing, 1));
}

#[test]
fn test_daemon_health_classification() {
    assert_eq!(classify_daemon_health(false, false, false), HEALTH_NOT_INSTALLED);
    assert_eq!(classify_daemon_health(false, true, true), HEALTH_NOT_INSTALLED);
    assert_eq!(classify_daemon_health(true, false, false), HEALTH_CRASHING);
    assert_eq!(classify_daemon_health(true, false, true), HEALTH_CRASHING);
    assert_eq!(classify_daemon_health(true, true, false), HEALTH_HELPER_MISSING);
    assert_eq!(classify_daemon_health(true, true, true), HEALTH_ONLINE);
    assert_eq!(DeployStage::Authorize.as_str(), "authorize");
    assert!(DeployStage::Authorize.message().contains("授权"));
}

#[test]
fn test_engine_notices_are_delivered_once() {
    push_engine_notice("ux-test notice A".to_string());
    push_engine_notice("ux-test notice A".to_string());
    push_engine_notice("ux-test notice B".to_string());
    let first = take_engine_notices();
    assert_eq!(
        first.iter().filter(|n| n.starts_with("ux-test")).count(),
        2
    );
    assert!(take_engine_notices().iter().all(|n| !n.starts_with("ux-test")));
}

#[test]
fn test_access_mode_switch_message_mentions_verge_and_authorization_honestly() {
    let handoff = AccessModeOutcome { verge_handed_off: true, daemon_deployed: false };
    assert_eq!(
        access_mode_switch_message("tun", &handoff),
        "已退出 Clash Verge 并切换至 TUN 增强"
    );
    assert_eq!(
        access_mode_switch_message("sysproxy", &handoff),
        "已退出 Clash Verge 并切换至系统代理"
    );
    let deployed = AccessModeOutcome { verge_handed_off: false, daemon_deployed: true };
    let msg = access_mode_switch_message("sysproxy", &deployed);
    assert!(!msg.contains("免密"), "{msg}");
    assert!(msg.starts_with("已切换至系统代理"));
    assert_eq!(
        access_mode_switch_message("tun", &AccessModeOutcome::default()),
        "已免密切换至 TUN 增强"
    );
    assert_eq!(
        access_mode_switch_message("off", &handoff),
        "已关闭代理并恢复系统默认"
    );
}

#[test]
fn test_nethelper_ping_reports_protocol_and_legacy_helper_is_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let h = std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            handle_single_connection(stream, SECRET);
        }
    });
    let proto = probe_nethelper_protocol(addr, SECRET).expect("current helper answers ping");
    assert_eq!(proto, NETHELPER_PROTOCOL_VERSION);
    assert!(is_nethelper_protocol_compatible(proto));
    let _ = h.join();

    // Legacy helper (pre-protocol field) answers `{"ok":true}` → treated as not ready.
    let legacy = TcpListener::bind("127.0.0.1:0").unwrap();
    let legacy_addr = legacy.local_addr().unwrap();
    let h2 = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = legacy.accept() {
            let mut line = String::new();
            let _ = BufReader::new(stream.try_clone().unwrap()).read_line(&mut line);
            let _ = stream.write_all(b"{\"ok\":true}\n");
        }
    });
    let legacy_proto = probe_nethelper_protocol(legacy_addr, SECRET).expect("legacy answers");
    assert_eq!(legacy_proto, 0);
    assert!(!is_nethelper_protocol_compatible(legacy_proto));
    let _ = h2.join();
}

#[test]
fn test_daemon_configs_use_warning_log_level() {
    let idle = render_safe_idle_yaml(17990, 19190, SECRET);
    assert!(idle.contains("log-level: warning"));
    assert!(!idle.contains("log-level: info"));

    let doc: serde_yaml::Value = serde_yaml::from_str(
        r#"
proxies:
  - { name: "🇭🇰 香港 01", type: ss, server: 1.1.1.1, port: 8388, cipher: aes-128-gcm, password: "p" }
  - { name: "🇯🇵 日本 01", type: ss, server: 1.1.1.2, port: 8388, cipher: aes-128-gcm, password: "p" }
"#,
    )
    .unwrap();
    let bridge_cfg = BridgeConfig {
        internal_domains: vec![],
        dns_mode: "dhcp".to_string(),
        internal_dns: vec![],
        dhcp_interface: "en0".to_string(),
        exclude_cidrs: vec![],
        use_system_hosts: true,
        tailscale_coexistence: false,
    };
    let yaml = synthesize_concord_yaml(&SynthesisParams {
        subscription_doc: &doc,
        mixed_port: 17990,
        controller_port: 19190,
        controller_secret: SECRET,
        tun_enabled: false,
        outbound_mode: "rule",
        ai_region: "JP",
        bridge_cfg: &bridge_cfg,
        detected_dhcp_dns: &[],
        user_rules: &[],
        has_geosite: true,
        tailscale_iface: None,
    })
    .expect("synthesis succeeds");
    let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
    assert_eq!(parsed["log-level"].as_str(), Some("warning"));

    // Verify Antigravity / Google Cloud Code & xAI domains route to SMART-AI without false-matching non-AI Google domains
    assert!(yaml.contains("DOMAIN-SUFFIX,aicode.googleapis.com,🤖 AI"));
    assert!(yaml.contains("DOMAIN-KEYWORD,cloudcode-pa,🤖 AI"));
    assert!(yaml.contains("DOMAIN-KEYWORD,jetski-,🤖 AI"));
    assert!(super::synthesizer::is_builtin_ai_domain("aicode.googleapis.com"));
    assert!(super::synthesizer::is_builtin_ai_domain("daily-cloudcode-pa.googleapis.com"));
    assert!(super::synthesizer::is_builtin_ai_domain("staging-cloudcode-pa.googleapis.com"));
    assert!(super::synthesizer::is_builtin_ai_domain("jetski-webchannel.googleapis.com"));
    assert!(super::synthesizer::is_builtin_ai_domain("api.x.ai"));
    assert!(!super::synthesizer::is_builtin_ai_domain("play.googleapis.com"));

    // Verify standby / non-TUN YAML keeps mixed-port 17990 with tun disabled, sniffer passive SNI enabled, and GEOIP,CN resolves real domestic IPs under Fake-IP
    assert_eq!(parsed["mixed-port"].as_u64(), Some(17990));
    assert_eq!(parsed["tun"]["enable"].as_bool(), Some(false));
    assert_eq!(parsed["tun"]["congestion-controller"].as_str(), Some("bbr"));
    assert_eq!(parsed["tcp-concurrent"].as_bool(), Some(true));
    assert_eq!(parsed["unified-delay"].as_bool(), Some(true));
    assert_eq!(parsed["find-process-mode"].as_str(), Some("off"));
    assert!(parsed["dns"].get("fallback").is_none());
    assert!(parsed["dns"].get("respect-rules").is_none());
    assert_eq!(parsed["dns"]["cache-algorithm"].as_str(), Some("lru"));
    assert!(parsed["dns"]["proxy-server-nameserver"].as_sequence().is_some());
    assert!(parsed["dns"]["direct-nameserver"].as_sequence().is_some());
    assert_eq!(parsed["sniffer"]["enable"].as_bool(), Some(true));
    assert_eq!(parsed["sniffer"]["override-destination"].as_bool(), Some(true));
    assert!(yaml.contains("DOMAIN,captive.apple.com,DIRECT"));
    assert!(yaml.contains("GEOIP,CN,DIRECT"));
    assert!(!yaml.contains("GEOIP,CN,DIRECT,no-resolve"));

    // Verify demand-driven find-process-mode turns "strict" when an enabled PROCESS-NAME rule is present
    let proc_rules = vec![super::types::ProxyUserRule {
        id: "ur_p1".to_string(),
        kind: "PROCESS-NAME".to_string(),
        payload: "Cursor".to_string(),
        target: "AI".to_string(),
        enabled: true,
        note: String::new(),
    }];
    let yaml_with_proc = synthesize_concord_yaml(&SynthesisParams {
        subscription_doc: &doc,
        mixed_port: 17990,
        controller_port: 19190,
        controller_secret: SECRET,
        tun_enabled: true,
        outbound_mode: "rule",
        ai_region: "JP",
        bridge_cfg: &bridge_cfg,
        detected_dhcp_dns: &["192.168.1.1".to_string()],
        user_rules: &proc_rules,
        has_geosite: false,
        tailscale_iface: None,
    })
    .expect("synthesis with process rule succeeds");
    let parsed_proc: serde_yaml::Value = serde_yaml::from_str(&yaml_with_proc).unwrap();
    assert_eq!(parsed_proc["find-process-mode"].as_str(), Some("strict"));

    let bin = super::binary_mgr::effective_concord_bin_for_precheck();
    if bin.exists() {
        let wd = super::binary_mgr::effective_geo_workdir();
        let rep = super::validator::validate_yaml_with_concord(&bin, &wd, &yaml_with_proc)
            .expect("concord -t runs");
        assert!(rep.valid, "concord -t rejected profile: {:?}", rep.error);
        assert!(
            rep.warnings.is_empty(),
            "concord -t emitted unexpected warnings: {:?}",
            rep.warnings
        );
    }
}

#[test]
fn test_selective_rule_diff_and_connection_matching() {
    use crate::mihomo_cockpit::{connection_matches_user_rule, diff_changed_user_rules};
    use super::types::ProxyUserRule;

    let r_google = ProxyUserRule {
        id: "1".to_string(),
        kind: "DOMAIN-SUFFIX".to_string(),
        payload: "google.com".to_string(),
        target: "AI".to_string(),
        enabled: true,
        note: String::new(),
    };
    let r_xwang_main = ProxyUserRule {
        id: "2".to_string(),
        kind: "DOMAIN-SUFFIX".to_string(),
        payload: "docs.example.com".to_string(),
        target: "MAIN".to_string(),
        enabled: true,
        note: String::new(),
    };
    let r_xwang_direct = ProxyUserRule {
        target: "DIRECT".to_string(),
        ..r_xwang_main.clone()
    };

    let diff = diff_changed_user_rules(
        &[r_google.clone(), r_xwang_main],
        &[r_google.clone(), r_xwang_direct.clone()],
    );
    assert_eq!(diff.len(), 1);
    assert_eq!(diff[0].payload, "docs.example.com");

    assert!(connection_matches_user_rule(
        "www.docs.example.com",
        "43.255.29.162",
        "Google Chrome",
        "",
        &diff[0]
    ));
    assert!(!connection_matches_user_rule(
        "firestore.googleapis.com",
        "142.250.1.1",
        "node",
        "",
        &diff[0]
    ));
}

#[test]
fn test_concord_rss_parsing() {
    use crate::mihomo_cockpit::parse_concord_rss_mb_from_ps;

    let ps_sample = "  1204 /sbin/launchd\n 41984 /Library/Application Support/ZhihuiMatrix/concord/concord\n  8192 /usr/sbin/mDNSResponder\n";
    assert_eq!(parse_concord_rss_mb_from_ps(ps_sample), Some(41.0));
}

#[test]
fn test_independent_sysproxy_and_tun_mode_helpers() {
    use super::types::{compose_access_mode, mode_uses_sysproxy, mode_uses_tun};

    assert_eq!(compose_access_mode(false, false), "off");
    assert_eq!(compose_access_mode(true, false), "sysproxy");
    assert_eq!(compose_access_mode(false, true), "tun");
    assert_eq!(compose_access_mode(true, true), "hybrid");

    assert!(mode_uses_sysproxy("sysproxy"));
    assert!(!mode_uses_sysproxy("tun"));
    assert!(mode_uses_sysproxy("hybrid"));

    assert!(mode_uses_tun("tun"));
    assert!(!mode_uses_tun("sysproxy"));
    assert!(mode_uses_tun("hybrid"));

    assert_eq!(
        access_mode_switch_message("hybrid", &AccessModeOutcome::default()),
        "已免密切换至系统代理 + TUN"
    );
}
