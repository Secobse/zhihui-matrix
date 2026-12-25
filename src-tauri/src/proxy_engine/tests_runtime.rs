//! Unit tests for Unix-socket nethelper, atomic Concord core upgrade rollback,
//! WebSocket live-connection streaming parser, and 128MB watchdog + 0MB deep sleep.
use super::daemon::{render_daemon_plist, CONCORD_MEMORY_LIMIT_BYTES};
use super::daemon_health::is_daemon_sleeping_zero_mb;
use super::nethelper::{
    render_nethelper_plist, NETHELPER_PROTOCOL_VERSION, ROOT_NETHELPER_SOCK_PATH,
};
use super::types::EnginePrefsFile;
use std::io::{BufRead, BufReader, Write};

const SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn test_memory_watchdog_plist_and_zero_mb_sleep_invariants() {
    assert_eq!(CONCORD_MEMORY_LIMIT_BYTES, 134_217_728);
    let plist = render_daemon_plist();
    assert!(plist.contains("<string>--memory-watchdog</string>"));
    assert!(plist.contains("<string>--memory-limit</string>"));
    assert!(plist.contains("<string>134217728</string>"));
    assert!(plist.contains("<key>SuccessfulExit</key>"));
    assert!(!plist.contains("<key>KeepAlive</key>\n  <true/>"));

    let nh_plist = render_nethelper_plist(19190);
    assert!(nh_plist.contains("<string>--socket</string>"));
    assert!(nh_plist.contains(ROOT_NETHELPER_SOCK_PATH));

    assert!(is_daemon_sleeping_zero_mb(true, false, true, "off"));
    assert!(!is_daemon_sleeping_zero_mb(true, true, true, "off"));
    assert!(!is_daemon_sleeping_zero_mb(true, false, false, "off"));
    assert!(!is_daemon_sleeping_zero_mb(true, false, true, "tun"));
    assert!(!is_daemon_sleeping_zero_mb(false, false, true, "off"));

    let default_prefs = EnginePrefsFile::default();
    assert!(default_prefs.keep_silent_port_on_off);
    let mut legacy_json = serde_json::to_value(&default_prefs).unwrap();
    legacy_json
        .as_object_mut()
        .unwrap()
        .remove("keepSilentPortOnOff");
    let legacy_prefs: EnginePrefsFile = serde_json::from_value(legacy_json).unwrap();
    assert!(legacy_prefs.keep_silent_port_on_off);
}

#[cfg(unix)]
#[test]
fn test_nethelper_uds_and_upgrade_concord_rollback() {
    use super::nethelper::{handle_unix_connection, upgrade_concord_core_in_dir};
    use crate::security::sha256_bytes;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    let base = std::env::temp_dir().join(format!("pd_rt_int_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("workdir")).unwrap();
    std::fs::write(base.join("workdir/safe-idle.yaml"), b"mode: direct\n").unwrap();

    let sock_path = base.join("nh.sock");
    let uds = UnixListener::bind(&sock_path).unwrap();
    let srv = std::thread::spawn(move || {
        for _ in 0..2 {
            if let Ok((st, _)) = uds.accept() {
                handle_unix_connection(st, SECRET);
            }
        }
    });
    let mut c1 = UnixStream::connect(&sock_path).unwrap();
    writeln!(c1, r#"{{"secret":"{SECRET}","action":{{"op":"ping"}}}}"#).unwrap();
    let mut r1 = String::new();
    BufReader::new(c1).read_line(&mut r1).unwrap();
    let v1: serde_json::Value = serde_json::from_str(&r1).unwrap();
    assert_eq!(v1["ok"].as_bool(), Some(true));
    assert_eq!(
        v1["protocol"].as_u64(),
        Some(NETHELPER_PROTOCOL_VERSION as u64)
    );

    let mut c2 = UnixStream::connect(&sock_path).unwrap();
    writeln!(c2, r#"{{"secret":"wrong","action":{{"op":"ping"}}}}"#).unwrap();
    let mut r2 = String::new();
    BufReader::new(c2).read_line(&mut r2).unwrap();
    let v2: serde_json::Value = serde_json::from_str(&r2).unwrap();
    assert_eq!(v2["ok"].as_bool(), Some(false));
    srv.join().unwrap();

    let old_script = b"#!/bin/sh\n# old-v1\nexit 0\n";
    let new_script = b"#!/bin/sh\n# new-v2\nexit 0\n";
    let target_bin = base.join("concord");
    let staged_bin = base.join("staged_concord");
    std::fs::write(&target_bin, old_script).unwrap();
    std::fs::set_permissions(&target_bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(&staged_bin, new_script).unwrap();
    std::fs::set_permissions(&staged_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let bad_sha = "0".repeat(64);
    assert!(upgrade_concord_core_in_dir(&base, &staged_bin, &bad_sha, || Ok(())).is_err());
    assert_eq!(std::fs::read(&target_bin).unwrap(), old_script);

    let good_sha = sha256_bytes(new_script);
    let rb_err = upgrade_concord_core_in_dir(&base, &staged_bin, &good_sha, || {
        Err("simulated kickstart failure".to_string())
    });
    assert!(rb_err.is_err());
    assert_eq!(std::fs::read(&target_bin).unwrap(), old_script);

    upgrade_concord_core_in_dir(&base, &staged_bin, &good_sha, || Ok(())).expect("upgrade ok");
    assert_eq!(std::fs::read(&target_bin).unwrap(), new_script);
    assert_eq!(std::fs::read(base.join("concord.prev")).unwrap(), old_script);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_ws_live_connections_overview_parser_and_stop() {
    crate::concord_ws::stop_live_connections_stream();
    let payload = r#"{"uploadTotal":2048,"downloadTotal":8192,"connections":[{"id":"k1","metadata":{"host":"claude.ai","destinationIP":"160.79.104.10","destinationPort":"443","network":"tcp","process":"智绘矩阵"},"rule":"DomainSuffix","rulePayload":"claude.ai","chains":["JP-01","🤖 AI"],"upload":512,"download":4096,"start":"2026-12-20T01:00:00Z"}]}"#;
    let ov = crate::concord_ws::build_live_connections_overview_from_json(payload).unwrap();
    assert!(ov.engine_active);
    assert_eq!(ov.active_count, 1);
    assert_eq!(ov.connections[0].channel_tag, "ai");
    assert_eq!(ov.connections[0].download_bytes, 4096);
}

#[test]
fn test_quic_reject_precedes_user_proxy_rules_while_user_direct_stays_top() {
    use super::synthesizer::{is_builtin_ai_domain, synthesize_concord_yaml, SynthesisParams};
    use super::types::ProxyUserRule;
    use crate::models::BridgeConfig;

    assert!(is_builtin_ai_domain("stitch.googleapis.com"));
    assert!(is_builtin_ai_domain("signaler-pa.googleapis.com"));
    assert!(is_builtin_ai_domain("signaler-pa.clients6.google.com"));
    assert!(is_builtin_ai_domain("robinfrontend-pa.clients6.google.com"));
    assert!(is_builtin_ai_domain("api2.cursorapi.com"));
    assert!(is_builtin_ai_domain("portal.nousresearch.com"));
    assert!(is_builtin_ai_domain("chatgpt.livekit.cloud"));

    let doc: serde_yaml::Value = serde_yaml::from_str(
        "proxies:\n  - { name: '🇭🇰 HK 01', type: anytls, server: hk.a.com, port: 443, password: 'p' }\n  - { name: '🇯🇵 JP 01', type: anytls, server: jp.a.com, port: 443, password: 'p' }\n",
    ).unwrap();
    let user_rules = vec![
        ProxyUserRule {
            id: "u_dir".into(),
            kind: "DOMAIN-SUFFIX".into(),
            payload: "docs.example.com".into(),
            target: "DIRECT".into(),
            enabled: true,
            note: String::new(),
        },
        ProxyUserRule {
            id: "u_ai".into(),
            kind: "DOMAIN-SUFFIX".into(),
            payload: "custom-ai.example.com".into(),
            target: "AI".into(),
            enabled: true,
            note: String::new(),
        },
    ];
    let yaml = synthesize_concord_yaml(&SynthesisParams {
        subscription_doc: &doc,
        mixed_port: 17990,
        controller_port: 19190,
        controller_secret: SECRET,
        tun_enabled: true,
        outbound_mode: "rule",
        ai_region: "JP",
        bridge_cfg: &BridgeConfig::default(),
        detected_dhcp_dns: &[],
        user_rules: &user_rules,
        has_geosite: true,
        tailscale_iface: None,
    })
    .unwrap();

    let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
    let rules: Vec<&str> = parsed["rules"]
        .as_sequence()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let pos_dir = rules.iter().position(|r| *r == "DOMAIN-SUFFIX,docs.example.com,DIRECT").unwrap();
    let pos_lan = rules.iter().position(|r| r.starts_with("IP-CIDR,192.168.0.0/16,DIRECT")).unwrap();
    let pos_quic = rules
        .iter()
        .position(|r| *r == "AND,((NETWORK,UDP),(DST-PORT,443),(NOT,((GEOSITE,cn)))),REJECT")
        .unwrap();
    let pos_user_ai = rules
        .iter()
        .position(|r| *r == "DOMAIN-SUFFIX,custom-ai.example.com,🤖 AI")
        .unwrap();
    assert!(pos_dir < pos_lan);
    assert!(pos_lan < pos_quic);
    assert!(pos_quic < pos_user_ai);

    assert!(rules.contains(&"DOMAIN-SUFFIX,generativelanguage.googleapis.com,🤖 AI"));
    assert_eq!(rules.last().copied(), Some("MATCH,🚀 默认代理"));
}
