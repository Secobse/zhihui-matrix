use super::daemon::{is_daemon_loaded, stop_daemon_to_zero_mb, switch_daemon_to_idle_sleep};
use super::sysproxy::{
    get_service_persistent_dns, list_physical_network_services,
    reset_service_persistent_dns_to_dhcp, restore_services_proxy,
};
use super::types::{
    load_engine_prefs, load_engine_state, load_or_create_controller_secret, now_utc_iso,
    save_engine_state, EngineStateFile, RestoreTransactionReport, RestoreVerificationCheck,
};
use crate::clash_verge::query_controller_live_over_http;
use crate::clash_verge::verge_handoff::read_verge_original_dns_records;
use crate::net_first_aid::{flush_system_dns_cache_pub, inspect_system_proxy};
use crate::network::{inspect_network, is_fake_ipv4};
use std::collections::HashMap;
use std::net::Ipv4Addr;
#[cfg(target_os = "macos")]
use std::process::Command;

pub const KNOWN_VERGE_DNS_PLACEHOLDERS: [&str; 6] = [
    "114.114.114.114",
    "114.114.115.115",
    "223.5.5.5",
    "223.6.6.6",
    "1.1.1.1",
    "8.8.8.8",
];

pub fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_lowercase();
    h.starts_with("127.")
        || h == "localhost"
        || h == "::1"
        || h.starts_with("[::1]")
        || h == "0.0.0.0"
}

pub fn is_polluted_dns_ip(ip: &str) -> bool {
    let trimmed = ip.trim();
    if is_loopback_host(trimmed) {
        return true;
    }
    if let Ok(v4) = trimmed.parse::<Ipv4Addr>() {
        if is_fake_ipv4(v4) {
            return true;
        }
    }
    false
}

/// Evaluates whether persistent DNS servers on a network service are Clash Verge leftover placeholders
/// backed by `.original_dns` or DHCP intranet DNS evidence.
pub fn classify_persistent_dns_pollution(
    persistent_servers: &[String],
    verge_original_dns: &HashMap<String, String>,
    detected_dhcp_private_dns: &[String],
) -> (bool, bool) {
    if persistent_servers.is_empty() {
        return (false, false);
    }
    if persistent_servers.iter().any(|ip| is_polluted_dns_ip(ip)) {
        return (true, false);
    }
    let all_known_placeholders = persistent_servers
        .iter()
        .all(|ip| KNOWN_VERGE_DNS_PLACEHOLDERS.contains(&ip.trim()));
    if !all_known_placeholders {
        return (false, false);
    }
    let verge_recorded_empty = verge_original_dns.values().any(|v| {
        let low = v.trim().to_lowercase();
        low.is_empty() || low == "empty" || low.contains("aren't any dns servers")
    });
    if verge_recorded_empty || !detected_dhcp_private_dns.is_empty() {
        (true, false)
    } else {
        (false, true)
    }
}

pub fn scutil_dns_has_concord_resolver(raw_scutil_dns: &str) -> bool {
    raw_scutil_dns
        .lines()
        .any(|l| l.to_lowercase().contains("service/concord-") || l.contains("198.18.0.2"))
}

fn inspect_scutil_dns_raw() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("scutil").arg("--dns").output() {
            if out.status.success() {
                return String::from_utf8_lossy(&out.stdout).to_string();
            }
        }
        String::new()
    }
    #[cfg(not(target_os = "macos"))]
    {
        String::new()
    }
}

/// Runs the 5 streamlined System Default readback checks aligned with the single always-on Safe-Idle LaunchDaemon:
/// Having the daemon loaded on `127.0.0.1:<controller_port>` (or `safe-idle.yaml` direct mode) with `tun.enable == false`
/// is healthy and expected — never misreported as a failure.
pub fn verify_system_default_readback() -> Vec<RestoreVerificationCheck> {
    let mut checks = Vec::new();
    let prefs = load_engine_prefs();
    let net = inspect_network();

    // 1. System proxy check
    let sp = inspect_system_proxy();
    let loopback_proxy = [
        (sp.http_enabled, sp.http_server.as_deref()),
        (sp.https_enabled, sp.https_server.as_deref()),
        (sp.socks_enabled, sp.socks_server.as_deref()),
    ]
    .into_iter()
    .find_map(|(en, srv)| {
        if en {
            let s = srv.unwrap_or("");
            if is_loopback_host(s.split(':').next().unwrap_or("")) {
                return Some(s.to_string());
            }
        }
        None
    });
    checks.push(match loopback_proxy {
        None => RestoreVerificationCheck {
            id: "system_proxy_off".to_string(),
            title: "系统代理（HTTP/HTTPS/SOCKS）".to_string(),
            passed: true,
            summary: "所有本地回环代理均已关闭".to_string(),
            detail: "scutil --proxy 无残留本地端口指向".to_string(),
        },
        Some(ep) => RestoreVerificationCheck {
            id: "system_proxy_off".to_string(),
            title: "系统代理（HTTP/HTTPS/SOCKS）".to_string(),
            passed: false,
            summary: format!("系统代理仍指向本地回环 ({})", ep),
            detail: "若对应代理未监听可能导致连接拒绝".to_string(),
        },
    });

    // 2. Persistent DNS check
    let services = list_physical_network_services();
    let verge_orig = read_verge_original_dns_records();
    let mut dirty_dns_svcs = Vec::new();
    for svc in &services {
        let dns = get_service_persistent_dns(svc);
        let (polluted, suspicious) =
            classify_persistent_dns_pollution(&dns, &verge_orig, &net.detected_internal_dns);
        if polluted || suspicious {
            dirty_dns_svcs.push(format!("{} ({})", svc, dns.join(", ")));
        }
    }
    checks.push(if dirty_dns_svcs.is_empty() {
        RestoreVerificationCheck {
            id: "persistent_dns_clean".to_string(),
            title: "物理网卡持久化 DNS".to_string(),
            passed: true,
            summary: "持久化 DNS 干净（DHCP 或用户合法自定义）".to_string(),
            detail: if net.system_dns_servers.is_empty() {
                "系统自动分配 DHCP DNS".to_string()
            } else {
                format!("当前首选解析器: {}", net.system_dns_servers.join(", "))
            },
        }
    } else {
        RestoreVerificationCheck {
            id: "persistent_dns_clean".to_string(),
            title: "物理网卡持久化 DNS".to_string(),
            passed: false,
            summary: format!("检测到残留占位/虚拟 DNS：{}", dirty_dns_svcs.join("; ")),
            detail: "可能影响公司内网 DHCP 域名解析".to_string(),
        }
    });

    // 3. Supplemental Concord temporary resolver check
    let raw_dns = inspect_scutil_dns_raw();
    let has_concord_dns = scutil_dns_has_concord_resolver(&raw_dns);
    checks.push(RestoreVerificationCheck {
        id: "ephemeral_resolver_clean".to_string(),
        title: "临时补充 DNS 解析器".to_string(),
        passed: !has_concord_dns,
        summary: if !has_concord_dns {
            "系统配置中无 Concord 临时解析条目".to_string()
        } else {
            "系统配置中仍存在 Concord 198.18.0.2 临时解析项".to_string()
        },
        detail: "TUN 关闭后系统配置会话应立即回收临时 DNS".to_string(),
    });

    // 4. Default route & utun check
    let route_clean = !net.default_is_tun;
    checks.push(RestoreVerificationCheck {
        id: "default_route_physical".to_string(),
        title: "默认路由与虚拟网卡 (utun)".to_string(),
        passed: route_clean,
        summary: if route_clean {
            format!(
                "默认路由走物理网卡 ({})",
                net.default_interface.as_deref().unwrap_or("默认")
            )
        } else {
            format!(
                "默认路由仍指向虚拟隧道 ({})",
                net.default_interface.as_deref().unwrap_or("utun")
            )
        },
        detail: if net.active_tun_interfaces.is_empty() {
            "活跃隧道接口：无".to_string()
        } else {
            format!("活跃隧道接口：{}", net.active_tun_interfaces.join(", "))
        },
    });

    // 5. Single always-on LaunchDaemon idle-direct / 0 MB deep-sleep state check
    let daemon_loaded = is_daemon_loaded();
    let mut daemon_ctrl_live = false;
    let mut daemon_tun_active = false;
    if daemon_loaded {
        if let Ok(secret) = load_or_create_controller_secret() {
            let addr = format!("127.0.0.1:{}", prefs.controller_port);
            if let Some((_, _, tun_opt)) = query_controller_live_over_http(&addr, Some(&secret)) {
                daemon_ctrl_live = true;
                if tun_opt == Some(true) {
                    daemon_tun_active = true;
                }
            }
        }
    }
    checks.push(RestoreVerificationCheck {
        id: "daemon_idle_or_uninstalled".to_string(),
        title: "Concord 常驻守护空载态".to_string(),
        passed: !daemon_tun_active,
        summary: if !daemon_loaded {
            "守护服务尚未安装或未运行，零系统流量接管".to_string()
        } else if !daemon_ctrl_live {
            "守护服务处于 0 MB 零内存休眠态（免密秒唤醒待命）".to_string()
        } else if !daemon_tun_active {
            "守护服务处于空载直连态（免密秒切待命）".to_string()
        } else {
            "Concord 守护服务仍处于 TUN 启用状态".to_string()
        },
        detail: format!("本地控制端口 127.0.0.1:{}", prefs.controller_port),
    });

    checks
}

/// Executes the streamlined Restore Transaction back to System Default without `bootout` or password prompts.
pub fn restore_system_default(force_reset_dns: bool) -> RestoreTransactionReport {
    restore_system_default_with_standby(force_reset_dns, false)
}

/// Same as `restore_system_default`, optionally keeping Concord's local `127.0.0.1:<mixed_port>` on-demand
/// listener alive (`tun.enable: false`, system proxy off) so local background daemons (e.g. `com.ui-auto.daemon`)
/// retain outbound proxy connectivity while macOS system traffic stays 100% direct.
pub fn restore_system_default_with_standby(
    force_reset_dns: bool,
    keep_standby_port: bool,
) -> RestoreTransactionReport {
    let mut steps = Vec::new();
    let prev_state = load_engine_state();
    let prefs = load_engine_prefs();
    let ctrl_port = if prev_state.controller_port > 0 {
        prev_state.controller_port
    } else {
        prefs.controller_port
    };

    // 1. Restore system proxy first so no system traffic hits mixed-port
    let restored_svcs = restore_services_proxy(
        &prev_state.touched_services,
        &prev_state.original_bypass_by_service,
    );
    if !restored_svcs.is_empty() {
        steps.push(format!(
            "已关闭 {} 个物理网络服务的系统代理并还原原始绕行列表",
            restored_svcs.len()
        ));
    }

    // 2. Release utun & ephemeral DNS: keep silent standby port (17990) if configured, or enter 0 MB sleep (with idle-sleep fallback)
    let want_silent_standby = keep_standby_port && prefs.keep_silent_port_on_off;
    let armed_standby = want_silent_standby && super::lifecycle::try_arm_local_standby_port();
    if armed_standby {
        steps.push(format!(
            "已释放 utun 与临时 DNS，保留本地 127.0.0.1:{} 静默端口供后台守护按需连接",
            prefs.mixed_port
        ));
    } else if !want_silent_standby {
        if let Ok(secret) = load_or_create_controller_secret() {
            if stop_daemon_to_zero_mb(ctrl_port, &secret).is_ok() {
                steps.push(
                    "已通知 Concord 守护服务安全退出并进入 0 MB 零内存休眠态（支持免密秒级唤醒）"
                        .to_string(),
                );
            } else if let Ok(true) = switch_daemon_to_idle_sleep(ctrl_port, &secret) {
                steps.push(
                    "已通知 Concord 守护服务切入空载休眠态（释放 utun、临时 DNS 与业务端口）"
                        .to_string(),
                );
            }
        }
    } else if let Ok(secret) = load_or_create_controller_secret() {
        if let Ok(true) = switch_daemon_to_idle_sleep(ctrl_port, &secret) {
            steps.push(
                "已通知 Concord 守护服务切入空载休眠态（释放 utun、临时 DNS 与业务端口）"
                    .to_string(),
            );
        }
    }

    // 3. Evidence-based persistent DNS cleanup
    let net = inspect_network();
    let verge_orig = read_verge_original_dns_records();
    let mut requires_dns_confirm = false;
    let mut suspicious_notes = Vec::new();

    for svc in list_physical_network_services() {
        let dns = get_service_persistent_dns(&svc);
        let (has_evidence, suspicious_no_evidence) =
            classify_persistent_dns_pollution(&dns, &verge_orig, &net.detected_internal_dns);
        if has_evidence || (suspicious_no_evidence && force_reset_dns) {
            if reset_service_persistent_dns_to_dhcp(&svc).is_ok() {
                steps.push(format!(
                    "已凭证据将 {} 残留占位 DNS ({}) 恢复为 DHCP 自动获取",
                    svc,
                    dns.join(", ")
                ));
            }
        } else if suspicious_no_evidence {
            requires_dns_confirm = true;
            suspicious_notes.push(format!("{} 当前静态 DNS 为 [{}]", svc, dns.join(", ")));
        }
    }

    // 4. Flush DNS cache
    if let Ok(msg) = flush_system_dns_cache_pub() {
        steps.push(msg);
    }

    // 5. Mark ownership clean in engine_state.json
    let clean_state = EngineStateFile {
        owner: "none".to_string(),
        access_mode: "off".to_string(),
        core_pid: None,
        zhihui_matrix_pid: Some(std::process::id()),
        mixed_port: prefs.mixed_port,
        controller_port: ctrl_port,
        touched_services: Vec::new(),
        original_bypass_by_service: HashMap::new(),
        started_at: String::new(),
    };
    let _ = save_engine_state(&clean_state);

    // 6. Readback verification
    let checks = verify_system_default_readback();
    let all_passed = checks.iter().all(|c| c.passed);

    let dns_diff_summary = if suspicious_notes.is_empty() {
        None
    } else {
        Some(format!(
            "{}（未找到 Clash Verge .original_dns 证据，请确认是否重置为 DHCP）",
            suspicious_notes.join("；")
        ))
    };

    let message = if all_passed {
        "已恢复系统默认网络并通过全部 5 项核心回读校验".to_string()
    } else if requires_dns_confirm {
        "代理已关闭，检测到疑似手动静态 DNS，请确认是否一并重置为 DHCP".to_string()
    } else {
        let failed: Vec<&str> = checks
            .iter()
            .filter(|c| !c.passed)
            .map(|c| c.title.as_str())
            .collect();
        format!("恢复系统默认执行完毕，但以下校验项未通过：{}", failed.join("、"))
    };

    RestoreTransactionReport {
        success: all_passed,
        restored_at: now_utc_iso(),
        steps,
        checks,
        requires_dns_confirm,
        dns_diff_summary,
        message,
    }
}
