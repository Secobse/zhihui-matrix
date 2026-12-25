use super::discovery::{
    candidate_unix_sockets, current_unix_uid, detect_clash_verge_dir, get_string_vec,
    query_mihomo_live, read_controller_endpoints, read_yaml_file, resolve_effective_mode,
    MANAGED_META_PREFIX,
};
use crate::models::{
    default_private_cidrs, BridgeConfig, ClashVergeStatus, HostEntry, NameserverPolicyEntry,
    NetworkOverview,
};
use crate::network::extract_root_domain;
use crate::proxy_engine::types::{load_shared_bridge_config, save_shared_bridge_config};
use crate::security::{validate_and_normalize_domain, validate_bridge_config};
use crate::tailscale_coexistence::{
    is_tailscale_managed_domain, TAILSCALE_CIDR_V4, TAILSCALE_CIDR_V6,
};
use serde_yaml::Value;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

fn is_safe_script_filename(file: &str) -> bool {
    !file.is_empty()
        && file.len() <= 64
        && file.ends_with(".js")
        && !file.contains('/')
        && !file.contains('\\')
        && !file.contains("..")
}

/// Read-only extraction of legacy `// VERGE_BRIDGE_CONFIG:` metadata from an existing `Script.js`
/// so historical corporate intranet domains migrate seamlessly into `~/.zhihui-matrix/proxy/bridge_config.json`.
pub fn parse_legacy_managed_config_from_script(script_path: &Path) -> Option<BridgeConfig> {
    let content = fs::read_to_string(script_path).ok()?;
    for line in content.lines() {
        if let Some(json_str) = line.trim().strip_prefix(MANAGED_META_PREFIX) {
            let trimmed = json_str.trim();
            if let Ok(mut cfg) = serde_json::from_str::<BridgeConfig>(trimmed) {
                cfg.internal_domains
                    .retain(|d| !is_tailscale_managed_domain(d));
                cfg.exclude_cidrs.retain(|c| {
                    c.trim() != TAILSCALE_CIDR_V4 && !c.trim().eq_ignore_ascii_case(TAILSCALE_CIDR_V6)
                });
                cfg.use_system_hosts = true;
                cfg.tailscale_coexistence = true;
                cfg.dns_mode = "dhcp".to_string();
                return validate_bridge_config(&cfg).ok().or(Some(cfg));
            }
        }
    }
    None
}

pub fn inspect_clash_verge() -> ClashVergeStatus {
    let Some((dir, variant)) = detect_clash_verge_dir() else {
        return ClashVergeStatus {
            detected: false,
            config_dir: None,
            variant: "未检测到 Clash Verge".to_string(),
            mihomo_running: false,
            mihomo_version: None,
            mode: "unknown".to_string(),
            tun_enabled_in_verge: false,
            tun_enabled_in_runtime: false,
            tun_device: None,
            dns_override_enabled: false,
            system_proxy_enabled: false,
            route_exclude_address: vec![],
            runtime_route_exclude_address: vec![],
            runtime_use_system_hosts: None,
            runtime_fake_ip_filter: vec![],
            runtime_nameserver_policy: vec![],
            runtime_top_direct_rules: vec![],
            script_path: None,
            script_has_managed_block: false,
            external_controller: None,
            current_profile_name: None,
        };
    };

    let verge_yaml = read_yaml_file(&dir.join("verge.yaml"));
    let config_yaml = read_yaml_file(&dir.join("config.yaml"));
    let profiles_yaml = read_yaml_file(&dir.join("profiles.yaml"));
    let runtime_yaml = read_yaml_file(&dir.join("clash-verge.yaml"));

    let tun_enabled_in_verge = verge_yaml
        .as_ref()
        .and_then(|v| v.get("enable_tun_mode"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let dns_override_enabled = verge_yaml
        .as_ref()
        .and_then(|v| v.get("enable_dns_settings"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let system_proxy_enabled = verge_yaml
        .as_ref()
        .and_then(|v| v.get("enable_system_proxy"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let (unix_sock, external_controller, secret) = read_controller_endpoints(&dir);
    let uid = current_unix_uid();
    let sockets = candidate_unix_sockets(unix_sock.as_deref(), uid.as_deref());

    let live_info = query_mihomo_live(
        &sockets,
        external_controller.as_deref(),
        secret.as_deref(),
    );
    let mihomo_running = live_info.is_some();
    let mihomo_version = live_info.as_ref().map(|l| l.version.clone());

    let mode = resolve_effective_mode(
        live_info.as_ref().and_then(|l| l.mode.as_deref()),
        config_yaml
            .as_ref()
            .and_then(|v| v.get("mode"))
            .and_then(|v| v.as_str()),
        runtime_yaml
            .as_ref()
            .and_then(|v| v.get("mode"))
            .and_then(|v| v.as_str()),
    );

    let route_exclude_address = get_string_vec(
        config_yaml
            .as_ref()
            .and_then(|v| v.get("tun"))
            .and_then(|t| t.get("route-exclude-address")),
    );

    let tun_enabled_in_runtime = live_info
        .as_ref()
        .and_then(|l| l.tun_enable)
        .unwrap_or_else(|| {
            runtime_yaml
                .as_ref()
                .and_then(|v| v.get("tun"))
                .and_then(|t| t.get("enable"))
                .and_then(|b| b.as_bool())
                .unwrap_or(false)
        });

    let tun_device = live_info.as_ref().and_then(|l| l.tun_device.clone());

    let runtime_route_exclude_address = live_info
        .as_ref()
        .and_then(|l| l.tun_route_exclude_address.clone())
        .unwrap_or_else(|| {
            get_string_vec(
                runtime_yaml
                    .as_ref()
                    .and_then(|v| v.get("tun"))
                    .and_then(|t| t.get("route-exclude-address")),
            )
        });

    let runtime_dns = runtime_yaml.as_ref().and_then(|v| v.get("dns"));
    let runtime_use_system_hosts = runtime_dns
        .and_then(|d| d.get("use-system-hosts"))
        .and_then(|b| b.as_bool());

    let runtime_fake_ip_filter = get_string_vec(runtime_dns.and_then(|d| d.get("fake-ip-filter")));

    let mut runtime_nameserver_policy = Vec::new();
    if let Some(Value::Mapping(map)) = runtime_dns.and_then(|d| d.get("nameserver-policy")) {
        for (k, v) in map {
            if let Some(pattern) = k.as_str() {
                let servers = match v {
                    Value::String(s) => vec![s.clone()],
                    Value::Sequence(seq) => seq
                        .iter()
                        .filter_map(|item| item.as_str().map(|s| s.to_string()))
                        .collect(),
                    _ => vec![],
                };
                runtime_nameserver_policy.push(NameserverPolicyEntry {
                    pattern: pattern.to_string(),
                    servers,
                });
            }
        }
    }

    let runtime_top_direct_rules: Vec<String> = runtime_yaml
        .as_ref()
        .and_then(|v| v.get("rules"))
        .and_then(|r| r.as_sequence())
        .map(|seq| {
            seq.iter()
                .take(80)
                .filter_map(|v| v.as_str())
                .filter(|r| r.to_uppercase().contains(",DIRECT"))
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();

    let mut current_profile_name = None;
    let mut script_file = "Script.js".to_string();
    if let Some(p) = &profiles_yaml {
        let current_uid = p.get("current").and_then(|v| v.as_str());
        if let Some(items) = p.get("items").and_then(|v| v.as_sequence()) {
            for item in items {
                let uid = item.get("uid").and_then(|v| v.as_str()).unwrap_or("");
                if Some(uid) == current_uid {
                    current_profile_name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if uid == "Script" {
                    if let Some(file) = item.get("file").and_then(|v| v.as_str()) {
                        if is_safe_script_filename(file) {
                            script_file = file.to_string();
                        }
                    }
                }
            }
        }
    }

    let script_path_buf = dir.join("profiles").join(&script_file);
    let script_has_managed_block = parse_legacy_managed_config_from_script(&script_path_buf).is_some();

    ClashVergeStatus {
        detected: true,
        config_dir: Some(dir.to_string_lossy().to_string()),
        variant,
        mihomo_running,
        mihomo_version,
        mode,
        tun_enabled_in_verge,
        tun_enabled_in_runtime,
        tun_device,
        dns_override_enabled,
        system_proxy_enabled,
        route_exclude_address,
        runtime_route_exclude_address,
        runtime_use_system_hosts,
        runtime_fake_ip_filter,
        runtime_nameserver_policy,
        runtime_top_direct_rules,
        script_path: Some(script_path_buf.to_string_lossy().to_string()),
        script_has_managed_block,
        external_controller,
        current_profile_name,
    }
}

/// Loads `~/.zhihui-matrix/proxy/bridge_config.json`, or performs a one-time non-destructive read-only
/// migration from legacy `Script.js` / `/etc/hosts` with Concord native defaults enabled.
pub fn build_suggested_config(
    clash: &ClashVergeStatus,
    network: &NetworkOverview,
    hosts: &[HostEntry],
) -> BridgeConfig {
    if let Some(saved) = load_shared_bridge_config() {
        return validate_bridge_config(&saved).unwrap_or(saved);
    }

    if let Some(path) = &clash.script_path {
        if let Some(mut migrated) = parse_legacy_managed_config_from_script(Path::new(path)) {
            if migrated.dhcp_interface.trim().is_empty() {
                migrated.dhcp_interface = network
                    .suggested_dhcp_iface
                    .clone()
                    .unwrap_or_else(|| "en0".to_string());
            }
            if migrated.internal_dns.is_empty() && !network.detected_internal_dns.is_empty() {
                migrated.internal_dns = network.detected_internal_dns.clone();
            }
            let normalized = validate_bridge_config(&migrated).unwrap_or(migrated);
            let _ = save_shared_bridge_config(&normalized);
            return normalized;
        }
    }

    let mut domains = Vec::new();
    let mut seen = HashSet::new();
    for entry in hosts {
        if entry.category == "private" && entry.domain != "localhost" {
            let root = extract_root_domain(&entry.domain);
            if let Ok(clean) = validate_and_normalize_domain(&root) {
                if !is_tailscale_managed_domain(&clean) && seen.insert(clean.clone()) {
                    domains.push(clean);
                }
            }
        }
    }

    BridgeConfig {
        internal_domains: domains,
        dns_mode: "dhcp".to_string(),
        internal_dns: network.detected_internal_dns.clone(),
        dhcp_interface: network
            .suggested_dhcp_iface
            .clone()
            .unwrap_or_else(|| "en0".to_string()),
        exclude_cidrs: default_private_cidrs(),
        use_system_hosts: true,
        tailscale_coexistence: true,
    }
}
