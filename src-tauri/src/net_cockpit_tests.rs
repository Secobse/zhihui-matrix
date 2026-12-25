#[cfg(test)]
mod tests {
    use crate::mihomo_transport::encode_path_segment;
    use crate::models::{ClashVergeStatus, HealthCheckItem, NetworkOverview};
    use crate::net_first_aid::{
        append_runtime_system_health_checks, parse_scutil_proxy_output,
    };

    #[test]
    fn test_encode_path_segment_prevents_traversal_and_supports_unicode() {
        assert!(encode_path_segment("").is_err());
        assert!(encode_path_segment(".").is_err());
        assert!(encode_path_segment("..").is_err());

        let encoded_slash = encode_path_segment("Proxy/../configs?x=1").unwrap();
        assert!(!encoded_slash.contains('/'));
        assert!(!encoded_slash.contains('?'));
        assert!(encoded_slash.contains("%2F"));
        assert!(encoded_slash.contains("%3F"));

        let unicode_group = encode_path_segment("🚀 节点选择").unwrap();
        assert_eq!(
            unicode_group,
            "%F0%9F%9A%80%20%E8%8A%82%E7%82%B9%E9%80%89%E6%8B%A9"
        );
    }

    #[test]
    fn test_scutil_proxy_parsing() {
        let scutil_sample = "\
<dictionary> {
  HTTPEnable : 1
  HTTPPort : 7897
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7897
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 0
}
";
        let sp = parse_scutil_proxy_output(scutil_sample);
        assert!(sp.http_enabled);
        assert_eq!(sp.http_server.as_deref(), Some("127.0.0.1:7897"));
        assert!(sp.https_enabled);
        assert!(!sp.socks_enabled);
    }

    #[test]
    fn test_residual_fake_ip_dns_detected_when_mihomo_stopped() {
        let clash = ClashVergeStatus {
            detected: true,
            config_dir: Some("/tmp".to_string()),
            variant: "Clash Verge Rev".to_string(),
            mihomo_running: false,
            mihomo_version: None,
            mode: "rule".to_string(),
            tun_enabled_in_verge: true,
            tun_enabled_in_runtime: false,
            tun_device: None,
            dns_override_enabled: false,
            system_proxy_enabled: false,
            route_exclude_address: vec![],
            runtime_route_exclude_address: vec![],
            runtime_use_system_hosts: Some(true),
            runtime_fake_ip_filter: vec![],
            runtime_nameserver_policy: vec![],
            runtime_top_direct_rules: vec![],
            script_path: None,
            script_has_managed_block: false,
            external_controller: None,
            current_profile_name: None,
        };
        let net = NetworkOverview {
            default_interface: Some("en0".to_string()),
            default_gateway: Some("192.168.1.1".to_string()),
            default_is_tun: false,
            physical_interfaces: vec![],
            active_tun_interfaces: vec![],
            system_dns_servers: vec!["198.18.0.2".to_string()],
            detected_internal_dns: vec![],
            suggested_dhcp_iface: Some("en0".to_string()),
        };

        let mut checks: Vec<HealthCheckItem> = Vec::new();
        append_runtime_system_health_checks(&mut checks, &clash, &net);
        let dns_check = checks
            .iter()
            .find(|c| c.id == "system_dns_residual")
            .unwrap();
        assert_eq!(dns_check.status, "fail");
    }
}
