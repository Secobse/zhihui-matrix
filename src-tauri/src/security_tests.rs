use super::*;
use std::env;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[test]
fn test_domain_validation_accepts_valid_and_rejects_injections() {
    assert_eq!(
        validate_and_normalize_domain("https://API.Test-01.Company.com:8443/v1").unwrap(),
        "api.test-01.company.com"
    );
    assert_eq!(
        validate_and_normalize_domain("*.corp.local.").unwrap(),
        "corp.local"
    );
    assert_eq!(
        validate_and_normalize_domain("+.internal.dev").unwrap(),
        "internal.dev"
    );

    // Rule / JS / Shell injection attempts MUST fail
    assert!(validate_and_normalize_domain("evil.com,PROXY").is_err());
    assert!(validate_and_normalize_domain("evil.com\n- MATCH,DIRECT").is_err());
    assert!(validate_and_normalize_domain("evil.com\";alert(1);//").is_err());
    assert!(validate_and_normalize_domain("-evil.com").is_err());
    assert!(validate_and_normalize_domain("bad..domain.com").is_err());
    assert!(validate_and_normalize_domain("10.0.0.1").is_err());
    assert!(validate_and_normalize_domain("   ").is_err());
}

#[test]
fn test_cidr_validation_blocks_full_internet_bypass() {
    assert_eq!(validate_cidr("10.0.0.0/8").unwrap(), "10.0.0.0/8");
    assert_eq!(validate_cidr("172.16.0.0/12").unwrap(), "172.16.0.0/12");
    assert_eq!(validate_cidr("fd00::/8").unwrap(), "fd00::/8");

    assert!(validate_cidr("0.0.0.0/0").is_err());
    assert!(validate_cidr("::/0").is_err());
    assert!(validate_cidr("10.0.0.0/33").is_err());
    assert!(validate_cidr("10.0.0.1").is_err());
    assert!(validate_cidr("10.0.0.0/8,DIRECT").is_err());
}

#[test]
fn test_dns_validation_blocks_command_and_scheme_injection() {
    assert_eq!(validate_dns_server("10.10.0.53").unwrap(), "10.10.0.53");
    assert_eq!(
        validate_dns_server("10.10.0.53:5353").unwrap(),
        "10.10.0.53:5353"
    );
    assert_eq!(validate_dns_server("dhcp://en1").unwrap(), "dhcp://en1");
    assert_eq!(validate_dns_server("system").unwrap(), "system");
    assert_eq!(
        validate_dns_server("https://dns.corp.local/dns-query").unwrap(),
        "https://dns.corp.local/dns-query"
    );

    assert!(validate_dns_server("dhcp://en0;rm -rf /").is_err());
    assert!(validate_dns_server("file:///etc/passwd").is_err());
    assert!(validate_dns_server("10.0.0.53:0").is_err());
    assert!(validate_dns_server("not a dns").is_err());
}

#[test]
fn test_diagnostic_target_blocks_flag_and_scheme_injection() {
    let (sc, h, p, url) =
        validate_diagnostic_target("https://test.corp.com:8443/health?ok=1").unwrap();
    assert_eq!(sc, "https");
    assert_eq!(h, "test.corp.com");
    assert_eq!(p, 8443);
    assert_eq!(url, "https://test.corp.com:8443/health?ok=1");

    let (sc2, h2, p2, url2) = validate_diagnostic_target("10.10.1.2:8080").unwrap();
    assert_eq!(
        (sc2.as_str(), h2.as_str(), p2),
        ("http", "10.10.1.2", 8080)
    );
    assert_eq!(url2, "http://10.10.1.2:8080");

    assert!(validate_diagnostic_target("--output=/tmp/pwn").is_err());
    assert!(validate_diagnostic_target("-K").is_err());
    assert!(validate_diagnostic_target("file:///etc/passwd").is_err());
    assert!(validate_diagnostic_target("gopher://127.0.0.1:6379/_INFO").is_err());
    assert!(validate_diagnostic_target("http://user:pass@corp.com").is_err());
    assert!(validate_diagnostic_target("corp.com:0").is_err());
}

#[test]
fn test_local_controller_ssrf_guard() {
    assert_eq!(
        validate_local_controller("127.0.0.1:9097").unwrap(),
        "http://127.0.0.1:9097"
    );
    assert_eq!(
        validate_local_controller("0.0.0.0:9097").unwrap(),
        "http://127.0.0.1:9097"
    );
    assert_eq!(
        validate_local_controller("localhost:9090").unwrap(),
        "http://127.0.0.1:9090"
    );
    assert_eq!(
        validate_local_controller("[::1]:9097").unwrap(),
        "http://[::1]:9097"
    );

    assert!(validate_local_controller("evil.com:9097").is_err());
    assert!(validate_local_controller("192.168.1.99:9097").is_err());
    assert!(validate_local_controller("10.0.0.5:9097").is_err());
    assert!(validate_local_controller("127.0.0.1:9097/evil").is_err());
}

#[test]
fn test_validate_bridge_config_preserves_builtin_private_cidrs_and_strips_tailscale_domains() {
    let raw = BridgeConfig {
        internal_domains: vec![
            "assets.xgoing.cc".to_string(),
            "login.tailscale.com".to_string(),
            "node1.ts.net".to_string(),
        ],
        dns_mode: "auto".to_string(),
        internal_dns: vec!["192.168.2.1".to_string()],
        dhcp_interface: "".to_string(),
        exclude_cidrs: vec!["100.120.0.0/16".to_string()],
        use_system_hosts: true,
        tailscale_coexistence: true,
    };
    let clean = validate_bridge_config(&raw).expect("valid bridge config");
    assert_eq!(clean.internal_domains, vec!["assets.xgoing.cc"]);
    assert_eq!(clean.dns_mode, "dhcp");
    assert_eq!(clean.dhcp_interface, "en0");
    assert!(clean.exclude_cidrs.contains(&"10.0.0.0/8".to_string()));
    assert!(clean.exclude_cidrs.contains(&"172.16.0.0/12".to_string()));
    assert!(clean.exclude_cidrs.contains(&"192.168.0.0/16".to_string()));
    assert!(clean.exclude_cidrs.contains(&"100.120.0.0/16".to_string()));
}

#[test]
fn test_atomic_write_and_sha256_integrity() {
    let dir = env::temp_dir().join(format!("vb_sec_test_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let target = dir.join("secret.yaml");
    atomic_write_file(&target, b"secret: top-secret\n", true).unwrap();

    let h1 = sha256_file(&target).unwrap();
    let h2 = sha256_bytes(b"secret: top-secret\n");
    assert_eq!(h1, h2);

    #[cfg(unix)]
    {
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_validate_clash_mode_and_scheme_dns() {
    assert_eq!(validate_clash_mode("RULE").unwrap(), "rule");
    assert_eq!(validate_clash_mode("global").unwrap(), "global");
    assert_eq!(validate_clash_mode("direct").unwrap(), "direct");
    assert!(validate_clash_mode("script").is_err());
    assert!(validate_clash_mode("rule;rm").is_err());

    assert!(validate_dns_server("tls://1.1.1.1:853").is_ok());
    assert!(validate_dns_server("https://dns.alidns.com:443/dns-query").is_ok());
    assert!(validate_dns_server("tls://1.1.1.1:notaport").is_err());
    assert!(validate_dns_server("tls://1.1.1.1:0").is_err());
    assert!(validate_dns_server("tls://[2001:4860:4860::8888]:853").is_ok());
    assert!(validate_dns_server("tls://[2001:4860:4860::8888:853").is_err());
}
