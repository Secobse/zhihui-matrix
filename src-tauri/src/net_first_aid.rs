use crate::clash_verge::reload_clash_core;
use crate::mihomo_cockpit::{close_all_mihomo_connections, flush_mihomo_fakeip_cache};
use crate::models::{ClashVergeStatus, HealthCheckItem, NetworkOverview};
use crate::net_cockpit_types::{FirstAidActionResult, SystemProxySnapshot};
use crate::network::is_fake_ipv4;
use crate::proxy_engine::active_engine::{is_native_concord_active, reload_native_concord};
use crate::proxy_engine::restore::restore_system_default;
use crate::proxy_engine::types::{load_engine_prefs, save_engine_prefs};
use std::collections::HashMap;
use std::net::Ipv4Addr;
#[cfg(target_os = "macos")]
use std::process::Command;

pub fn parse_scutil_proxy_output(raw: &str) -> SystemProxySnapshot {
    let mut map: HashMap<String, String> = HashMap::new();
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.starts_with('<') {
                map.insert(key.to_string(), val.to_string());
            }
        }
    }

    let fmt_srv = |host_key: &str, port_key: &str| -> Option<String> {
        let host = map.get(host_key)?.trim();
        if host.is_empty() {
            return None;
        }
        match map.get(port_key).map(|s| s.trim()) {
            Some(p) if !p.is_empty() && p != "0" => Some(format!("{}:{}", host, p)),
            _ => Some(host.to_string()),
        }
    };

    SystemProxySnapshot {
        http_enabled: map.get("HTTPEnable").map(|v| v == "1").unwrap_or(false),
        http_server: fmt_srv("HTTPProxy", "HTTPPort"),
        https_enabled: map.get("HTTPSEnable").map(|v| v == "1").unwrap_or(false),
        https_server: fmt_srv("HTTPSProxy", "HTTPSPort"),
        socks_enabled: map.get("SOCKSEnable").map(|v| v == "1").unwrap_or(false),
        socks_server: fmt_srv("SOCKSProxy", "SOCKSPort"),
    }
}

pub fn inspect_system_proxy() -> SystemProxySnapshot {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("scutil").arg("--proxy").output() {
            if out.status.success() {
                return parse_scutil_proxy_output(&String::from_utf8_lossy(&out.stdout));
            }
        }
        SystemProxySnapshot::default()
    }
    #[cfg(not(target_os = "macos"))]
    {
        SystemProxySnapshot::default()
    }
}

fn is_loopback_proxy_server(srv: Option<&str>) -> bool {
    let Some(s) = srv else {
        return false;
    };
    s.starts_with("127.0.0.1") || s.starts_with("localhost") || s.starts_with("[::1]")
}

pub fn append_runtime_system_health_checks(
    checks: &mut Vec<HealthCheckItem>,
    clash: &ClashVergeStatus,
    network: &NetworkOverview,
) {
    let any_core_running = clash.mihomo_running;
    let any_tun_running = clash.tun_enabled_in_runtime;

    let fake_sys_dns: Vec<&String> = network
        .system_dns_servers
        .iter()
        .filter(|ip| ip.parse::<Ipv4Addr>().map(is_fake_ipv4).unwrap_or(false))
        .collect();

    if !any_core_running && !fake_sys_dns.is_empty() {
        checks.push(HealthCheckItem {
            id: "system_dns_residual".to_string(),
            title: "系统 DNS 残留防断网检查".to_string(),
            status: "fail".to_string(),
            summary: format!(
                "代理内核未运行，但系统 DNS 仍残留 Fake-IP ({})",
                fake_sys_dns
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            detail: "代理异常退出后残留虚拟 DNS 会导致全网无法解析域名，建议点击「恢复系统默认」一键清理并刷新缓存".to_string(),
            fix_action: Some("first_aid_dns".to_string()),
        });
    } else {
        let dns_label = if network.system_dns_servers.is_empty() {
            "系统自动分配".to_string()
        } else {
            network.system_dns_servers.join(", ")
        };
        checks.push(HealthCheckItem {
            id: "system_dns_residual".to_string(),
            title: "系统 DNS 残留防断网检查".to_string(),
            status: "pass".to_string(),
            summary: "系统主 DNS 状态正常，无异常退出残留".to_string(),
            detail: format!("当前系统首选 DNS 解析器：{}", dns_label),
            fix_action: None,
        });
    }

    let sp = inspect_system_proxy();
    let any_sys_proxy = sp.http_enabled || sp.https_enabled || sp.socks_enabled;
    let local_sys_proxy = (sp.http_enabled && is_loopback_proxy_server(sp.http_server.as_deref()))
        || (sp.https_enabled && is_loopback_proxy_server(sp.https_server.as_deref()))
        || (sp.socks_enabled && is_loopback_proxy_server(sp.socks_server.as_deref()));

    if !any_core_running && local_sys_proxy {
        let endpoint = sp
            .http_server
            .as_deref()
            .or(sp.https_server.as_deref())
            .or(sp.socks_server.as_deref())
            .unwrap_or("127.0.0.1");
        checks.push(HealthCheckItem {
            id: "system_proxy_coherence".to_string(),
            title: "系统代理与 TUN 接管协同检查".to_string(),
            status: "fail".to_string(),
            summary: format!("内核未运行，但 macOS 系统代理仍指向 {}", endpoint),
            detail: "这会导致浏览器与命令行请求连接被拒绝，请点击「恢复系统默认」或重新启动代理".to_string(),
            fix_action: Some("restore_default".to_string()),
        });
    } else if any_core_running && !any_tun_running && !any_sys_proxy {
        checks.push(HealthCheckItem {
            id: "system_proxy_coherence".to_string(),
            title: "系统代理与 TUN 接管协同检查".to_string(),
            status: "warn".to_string(),
            summary: "内核在线，但 TUN 虚拟网卡与系统代理均处于关闭状态".to_string(),
            detail: "当前普通浏览器与桌面应用流量不会自动经过代理分流，仅显式配置代理端口的终端生效".to_string(),
            fix_action: None,
        });
    } else {
        let mode_desc = match (any_tun_running, any_sys_proxy) {
            (true, true) => format!(
                "TUN 虚拟网卡 + 系统代理 ({}) 双通道接管",
                sp.http_server
                    .as_deref()
                    .or(sp.socks_server.as_deref())
                    .unwrap_or("已开启")
            ),
            (true, false) => "TUN 增强虚拟网卡透明接管（系统代理未开启）".to_string(),
            (false, true) => format!(
                "系统代理模式接管 ({})",
                sp.http_server
                    .as_deref()
                    .or(sp.socks_server.as_deref())
                    .unwrap_or("已开启")
            ),
            (false, false) => "当前为系统默认直连环境（代理未启用）".to_string(),
        };
        checks.push(HealthCheckItem {
            id: "system_proxy_coherence".to_string(),
            title: "系统代理与 TUN 接管协同检查".to_string(),
            status: "pass".to_string(),
            summary: mode_desc,
            detail: "系统代理开关与内核运行态一致，无悬空端口劫持风险".to_string(),
            fix_action: None,
        });
    }
}

pub(crate) fn flush_system_dns_cache_pub() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("dscacheutil")
            .arg("-flushcache")
            .output()
            .map_err(|e| format!("调用 dscacheutil 失败: {}", e))?;
        if out.status.success() {
            Ok("已刷新 macOS 用户态 DNS 解析缓存".to_string())
        } else {
            Err("dscacheutil 刷新 DNS 缓存返回非零状态".to_string())
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok("非 macOS 环境跳过 dscacheutil 刷新".to_string())
    }
}

pub fn run_network_first_aid(action: &str) -> Result<FirstAidActionResult, String> {
    let mut steps = Vec::new();
    match action {
        "flush_fakeip" => {
            flush_mihomo_fakeip_cache()?;
            let msg = "已清空代理内核 Fake-IP 映射缓存".to_string();
            steps.push(msg.clone());
            Ok(FirstAidActionResult {
                success: true,
                action: action.to_string(),
                steps,
                message: msg,
            })
        }
        "flush_dns" => {
            let msg = flush_system_dns_cache_pub()?;
            steps.push(msg.clone());
            Ok(FirstAidActionResult {
                success: true,
                action: action.to_string(),
                steps,
                message: msg,
            })
        }
        "reset_connections" => {
            close_all_mihomo_connections()?;
            let msg = "已断开并重置全部活跃代理长连接".to_string();
            steps.push(msg.clone());
            Ok(FirstAidActionResult {
                success: true,
                action: action.to_string(),
                steps,
                message: msg,
            })
        }
        "restore_default" => {
            let mut prefs = load_engine_prefs();
            prefs.last_access_mode = "off".to_string();
            let _ = save_engine_prefs(&prefs);
            let rep = restore_system_default(false);
            Ok(FirstAidActionResult {
                success: rep.success,
                action: action.to_string(),
                steps: rep.steps,
                message: rep.message,
            })
        }
        "full_heal" => {
            let mut ok_count = 0usize;
            if flush_mihomo_fakeip_cache().is_ok() {
                ok_count += 1;
                steps.push("清空 Fake-IP 缓存成功".to_string());
            } else {
                steps.push("跳过 Fake-IP 清理（内核未响应）".to_string());
            }
            if let Ok(m) = flush_system_dns_cache_pub() {
                ok_count += 1;
                steps.push(m);
            }
            if close_all_mihomo_connections().is_ok() {
                ok_count += 1;
                steps.push("已重置全部旧长连接".to_string());
            }
            let reload = if is_native_concord_active() {
                reload_native_concord()
            } else {
                reload_clash_core()
            };
            if reload.success {
                ok_count += 1;
            }
            steps.push(reload.message);

            let success = ok_count > 0;
            let message = format!("网络组合急救完成（成功执行 {} 项恢复步骤）", ok_count);
            Ok(FirstAidActionResult {
                success,
                action: action.to_string(),
                steps,
                message,
            })
        }
        other => Err(format!("未知的网络急救动作: '{}'", other)),
    }
}
