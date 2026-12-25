use super::arbiter::{evaluate_arbiter_phase, ArbiterPhase};
use super::binary_mgr::{
    pinned_concord_asset_for_current_platform, prepare_downloaded_executable,
};
use super::daemon::{
    build_daemon_deploy_shell_script, posix_single_quote, render_daemon_plist,
    render_idle_sleep_yaml, render_safe_idle_yaml,
};
use super::region_fence::{
    classify_node_region, extract_and_classify_subscription_nodes,
    is_pseudo_info_node, summarize_region_counts,
};
use super::restore::{
    classify_persistent_dns_pollution, is_loopback_host, is_polluted_dns_ip,
    scutil_dns_has_concord_resolver,
};
use super::subscription::{
    format_remote_http_error, is_record_quota_exhausted, mask_subscription_url,
    parse_subscription_userinfo,
};
use super::synthesizer::resolve_static_intranet_dns;
use super::sysproxy::{build_effective_bypass_domains, parse_networksetup_services_output};
use super::types::ProxySubscriptionRecord;
use super::validator::parse_concord_check_output;
use crate::models::BridgeConfig;
use serde_yaml::Value;
use std::collections::HashMap;
use std::path::Path;

fn sample_subscription_yaml() -> Value {
    let raw = r#"
proxies:
  - { name: "剩余流量：188.5 GB", type: ss, server: 1.1.1.1, port: 8388, cipher: aes-128-gcm, password: "p" }
  - { name: "套餐到期：2027-12-31", type: ss, server: 1.1.1.1, port: 8388, cipher: aes-128-gcm, password: "p" }
  - { name: "状态占位节点", type: ss, server: 127.0.0.1, port: 1, cipher: aes-128-gcm, password: "p" }
  - { name: "🇭🇰 香港 高级套餐 IEPL-01", type: ss, server: hk1.example.com, port: 443, cipher: aes-128-gcm, password: "secret" }
  - { name: "Hong Kong BGP-02", type: trojan, server: hk2.example.com, port: 443, password: "secret" }
  - { name: "🇯🇵 东京 大流量AI专线-01", type: ss, server: jp1.example.com, port: 443, cipher: aes-128-gcm, password: "secret" }
  - { name: "Osaka LowLatency-02", type: ss, server: jp2.example.com, port: 443, cipher: aes-128-gcm, password: "secret" }
  - { name: "🇸🇬 新加坡狮城-01", type: ss, server: sg1.example.com, port: 443, cipher: aes-128-gcm, password: "secret" }
  - { name: "Node-Alpha-99", type: ss, server: us1.example.com, port: 443, cipher: aes-128-gcm, password: "secret" }
  - { name: "阿根廷冷门节点", type: ss, server: ar1.example.com, port: 443, cipher: aes-128-gcm, password: "secret" }
proxy-groups:
  - name: "美国专线组"
    type: select
    proxies:
      - "Node-Alpha-99"
"#;
    serde_yaml::from_str(raw).expect("valid sample subscription yaml")
}

fn sample_bridge_cfg() -> BridgeConfig {
    BridgeConfig {
        internal_domains: vec!["corp.internal".to_string()],
        dns_mode: "dhcp".to_string(),
        internal_dns: vec![],
        dhcp_interface: "en0".to_string(),
        exclude_cidrs: vec!["10.0.0.0/8".to_string(), "192.168.0.0/16".to_string()],
        use_system_hosts: true,
        tailscale_coexistence: true,
    }
}

#[test]
fn test_pseudo_node_filter_preserves_high_traffic_and_plan_nodes() {
    assert!(is_pseudo_info_node("剩余流量：89.2 GB"));
    assert!(is_pseudo_info_node("官网网址：example.com"));
    assert!(is_pseudo_info_node("请更新订阅获取最新节点"));
    assert!(!is_pseudo_info_node("🇭🇰 香港 高级套餐 IEPL-01"));
    assert!(!is_pseudo_info_node("🇯🇵 东京 大流量AI专线-01"));

    assert_eq!(
        classify_node_region("Node-Alpha-99", Some("🇺🇸 美国高速组")),
        "US"
    );
    assert_eq!(classify_node_region("🇯🇵 NRT-01", None), "JP");
    assert_eq!(classify_node_region("Frankfurt-BGP-03", None), "DE");
    assert_eq!(classify_node_region("[SG] Direct 02", None), "SG");
    assert_eq!(classify_node_region("阿根廷冷门节点", None), "OTHER");

    let doc = sample_subscription_yaml();
    let nodes = extract_and_classify_subscription_nodes(&doc);
    assert_eq!(
        nodes.len(),
        7,
        "3 pseudo/dummy nodes stripped while preserving legitimate '高级套餐' & '大流量' nodes"
    );

    let counts = summarize_region_counts(&nodes);
    assert_eq!(counts.get("HK"), Some(&2));
    assert_eq!(counts.get("JP"), Some(&2));
    assert_eq!(counts.get("SG"), Some(&1));
    assert_eq!(counts.get("US"), Some(&1));
    assert!(!counts.contains_key("OTHER"));
}

#[test]
fn test_arbiter_state_machine_and_dns_evidence() {
    assert_eq!(
        evaluate_arbiter_phase("none", "off", false, false),
        ArbiterPhase::SystemDefault
    );
    assert_eq!(
        evaluate_arbiter_phase("none", "off", false, true),
        ArbiterPhase::VergeActive
    );
    assert_eq!(
        evaluate_arbiter_phase("native", "sysproxy", true, false),
        ArbiterPhase::NativeActive
    );
    assert_eq!(
        evaluate_arbiter_phase("native", "tun", true, true),
        ArbiterPhase::Conflict
    );
    assert_eq!(
        evaluate_arbiter_phase("native", "sysproxy", false, false),
        ArbiterPhase::Dirty
    );

    assert!(is_loopback_host("127.0.0.1"));
    assert!(is_polluted_dns_ip("198.18.0.2"));
    assert!(!is_polluted_dns_ip("223.5.5.5"));

    let mut orig = HashMap::new();
    orig.insert("Wi-Fi".to_string(), "Empty".to_string());
    assert_eq!(
        classify_persistent_dns_pollution(&["223.5.5.5".to_string()], &orig, &[]),
        (true, false)
    );
    assert_eq!(
        classify_persistent_dns_pollution(&["223.5.5.5".to_string()], &HashMap::new(), &[]),
        (false, true)
    );
    assert_eq!(
        classify_persistent_dns_pollution(&["10.20.30.40".to_string()], &orig, &[]),
        (false, false)
    );
}

#[test]
fn test_subscription_userinfo_masking() {
    let (up, down, total, exp) = parse_subscription_userinfo(
        "upload=1048576; download=5242880; total=107374182400; expire=1893456000",
    );
    assert_eq!(up, Some(1048576));
    assert_eq!(down, Some(5242880));
    assert_eq!(total, Some(107374182400));
    assert_eq!(exp, Some(1893456000));

    assert_eq!(
        mask_subscription_url(
            "https://sub.provider.example/api/v1/client/subscribe?token=secret123"
        ),
        "https://sub.provider.example/***"
    );

    let mut region_counts = HashMap::new();
    region_counts.insert("HK".to_string(), 5);
    let rec = ProxySubscriptionRecord {
        id: "sub_1".to_string(),
        name: "主力香港专线".to_string(),
        url: "https://example.com/s".to_string(),
        user_agent: "clash.meta".to_string(),
        update_interval_hours: 12,
        enabled: true,
        sort_order: 1,
        last_updated_at: None,
        last_error: None,
        upload_bytes: None,
        download_bytes: None,
        total_bytes: None,
        expire_unix: None,
        node_count: 5,
        region_counts,
        one_time_link_expired: false,
    };
    assert_eq!(rec.region_counts.get("HK"), Some(&5));
}

#[test]
fn test_posix_quoting_safe_idle_daemon_and_networksetup_parser() {
    assert_eq!(
        posix_single_quote("/Users/o'reilly/Library/App Support").unwrap(),
        "'/Users/o'\\''reilly/Library/App Support'"
    );
    assert!(posix_single_quote("/tmp/bad\nline").is_err());
    assert!(posix_single_quote("").is_err());

    let idle_boot = render_safe_idle_yaml(17990, 19190, "sec123");
    assert!(idle_boot.contains("mixed-port: 17990"));
    assert!(idle_boot.contains("mode: direct"));
    assert!(idle_boot.contains("external-controller: 127.0.0.1:19190"));
    assert!(idle_boot.contains("secret: \"sec123\""));

    let idle_sleep = render_idle_sleep_yaml(19190, "sec123");
    assert!(idle_sleep.contains("mixed-port: 0"));
    assert!(idle_sleep.contains("external-controller: 127.0.0.1:19190"));

    let daemon_plist = render_daemon_plist();
    assert!(daemon_plist.contains("<key>RunAtLoad</key>\n  <true/>"));
    assert!(daemon_plist.contains("<key>SuccessfulExit</key>"));
    assert!(daemon_plist.contains("/Library/Application Support/ZhihuiMatrix/concord/workdir/safe-idle.yaml"));

    let raw_svcs = "\
An asterisk (*) denotes that a network service is disabled.
Wi-Fi
*Thunderbolt Bridge
USB 10/100/1000 LAN
Tailscale
utun4
";
    assert_eq!(
        parse_networksetup_services_output(raw_svcs),
        vec!["Wi-Fi".to_string(), "USB 10/100/1000 LAN".to_string()]
    );

    let bypass = build_effective_bypass_domains(
        &[],
        &["corp.internal".to_string()],
        &["10.0.0.0/8".to_string()],
        true,
    );
    assert!(bypass.contains(&"*.corp.internal".to_string()));
    assert!(bypass.contains(&"100.64.0.0/10".to_string()));
    assert!(bypass.contains(&"*.ts.net".to_string()));

    let ok_rep = parse_concord_check_output(true, r#"{"warnings":[]}"#, "");
    assert!(ok_rep.valid && ok_rep.warnings.is_empty());
    let err_rep = parse_concord_check_output(false, r#"{"error":"invalid port"}"#, "");
    assert!(!err_rep.valid);
    assert_eq!(err_rep.error.as_deref(), Some("invalid port"));

    assert!(scutil_dns_has_concord_resolver(
        "nameserver[0] : 198.18.0.2\nState:/Network/Service/concord-123/DNS"
    ));
    assert!(!scutil_dns_has_concord_resolver("nameserver[0] : 192.168.1.1"));
    assert!(pinned_concord_asset_for_current_platform().is_ok());

    let bridge_cfg = sample_bridge_cfg();
    assert_eq!(
        resolve_static_intranet_dns(&bridge_cfg, &["dhcp://en0".to_string(), "10.0.0.1".to_string()]),
        vec!["10.0.0.1".to_string()]
    );
}

#[test]
fn test_verge_profile_cache_metadata_and_timed_404_diagnostics() {
    use crate::clash_verge::verge_handoff::read_verge_remote_profiles_from_dir;

    assert!(is_pseudo_info_node("流量: 0.53 GB / 200 GB"));
    assert!(is_pseudo_info_node("获取: 2026-12-18 10:31:09"));
    assert!(!is_pseudo_info_node("🇭🇰 日用 大流量专线 香港"));

    let msg = format_remote_http_error(404, "Please visit the official website for help.");
    assert!(msg.contains("404") && msg.contains("限时"));

    let tmp_dir = std::env::temp_dir().join(format!("pd_verge_test_{}", std::process::id()));
    let prof_dir = tmp_dir.join("profiles");
    let _ = std::fs::create_dir_all(&prof_dir);
    std::fs::write(
        prof_dir.join("Active1.yaml"),
        "proxies:\n  - { name: '🇭🇰 香港 01', type: anytls, server: hk.example.com, port: 443, password: 'p1' }\n",
    )
    .unwrap();
    std::fs::write(
        prof_dir.join("Old2.yaml"),
        "proxies:\n  - { name: '🇭🇰 香港 01', type: anytls, server: hk.example.com, port: 443, password: 'p2' }\n",
    )
    .unwrap();
    std::fs::write(
        tmp_dir.join("profiles.yaml"),
        r#"
current: Active1
items:
  - uid: Active1
    type: remote
    name: CloudTransit
    file: Active1.yaml
    url: https://example.com/osubscribe.php?sid=18&token=tokA
    updated: 1797561070
    extra:
      upload: 450873990
      download: 117025401
      total: 214748364800
      expire: 1829059200
  - uid: Old2
    type: remote
    name: CloudTransit
    file: Old2.yaml
    url: https://example.com/osubscribe.php?sid=13&token=tokB
    updated: 1797598138
    extra:
      upload: 101635168276
      download: 113128886751
      total: 214748364800
      expire: 1805385600
"#,
    )
    .unwrap();

    let parsed = read_verge_remote_profiles_from_dir(&tmp_dir);
    let _ = std::fs::remove_dir_all(&tmp_dir);
    assert_eq!(parsed.len(), 2);
    assert!(parsed[0].is_current);
    assert_eq!(parsed[0].name, "CloudTransit");
    assert!(parsed[0].cached_yaml_path.is_some());
    assert!(!parsed[1].is_current);
    assert!(parsed[1].name.contains("流量已耗尽"));

    let exhausted_rec = ProxySubscriptionRecord {
        id: "s2".to_string(),
        name: "CloudTransit".to_string(),
        url: "https://example.com/s2".to_string(),
        user_agent: "clash.meta".to_string(),
        update_interval_hours: 12,
        enabled: true,
        sort_order: 2,
        last_updated_at: None,
        last_error: None,
        upload_bytes: parsed[1].upload_bytes,
        download_bytes: parsed[1].download_bytes,
        total_bytes: parsed[1].total_bytes,
        expire_unix: parsed[1].expire_unix,
        node_count: 1,
        region_counts: HashMap::new(),
        one_time_link_expired: false,
    };
    assert!(is_record_quota_exhausted(&exhausted_rec));
}

#[test]
fn test_prepare_executable_preserves_sha256_and_deploy_script_avoids_kill_throttle() {
    let script = build_daemon_deploy_shell_script(
        Path::new("/Users/test/.zhihui-matrix/proxy/bin/concord"),
        false,
        Path::new("/Users/test/.zhihui-matrix/proxy/workdir"),
        Path::new("/Users/test/.zhihui-matrix/proxy/workdir/daemon_staging/safe-idle.yaml"),
        Path::new("/Users/test/.zhihui-matrix/proxy/workdir/daemon_staging/concord.plist"),
    )
    .expect("deploy script builds");
    assert!(script.contains("chmod 0755 '/Library/Application Support/ZhihuiMatrix'"));
    assert!(script.contains("codesign --verify --strict"));
    assert!(!script.contains("kickstart -k"), "must not SIGKILL RunAtLoad daemon into ThrottleInterval");

    // Verify prepare_downloaded_executable never mutates a valid Mach-O binary's SHA-256 bytes
    let sys_macho = Path::new("/usr/bin/true");
    if sys_macho.exists() {
        let tmp_bin = std::env::temp_dir().join(format!("pd_exec_sha_test_{}", std::process::id()));
        std::fs::copy(sys_macho, &tmp_bin).unwrap();
        let before = crate::security::sha256_file(&tmp_bin).unwrap();
        prepare_downloaded_executable(&tmp_bin).expect("valid Mach-O signature passes");
        let after = crate::security::sha256_file(&tmp_bin).unwrap();
        let _ = std::fs::remove_file(&tmp_bin);
        assert_eq!(before, after, "prepare_downloaded_executable must preserve exact SHA-256");
    }
}
