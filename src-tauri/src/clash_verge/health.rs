use crate::models::{
    BridgeConfig, ClashVergeStatus, GitHubSshStatus, HealthCheckItem, HostEntry, NetworkOverview,
    TailscaleStatus,
};
use crate::proxy_engine::synthesizer::resolve_static_intranet_dns;

pub fn build_health_checks(
    clash: &ClashVergeStatus,
    network: &NetworkOverview,
    tailscale: &TailscaleStatus,
    hosts: &[HostEntry],
    github_ssh: &GitHubSshStatus,
    bridge_cfg: &BridgeConfig,
) -> Vec<HealthCheckItem> {
    let native_active = crate::proxy_engine::active_engine::is_native_concord_active();
    build_health_checks_with_native_flag(
        clash,
        network,
        tailscale,
        hosts,
        github_ssh,
        bridge_cfg,
        native_active,
    )
}

pub(crate) fn build_health_checks_with_native_flag(
    clash: &ClashVergeStatus,
    network: &NetworkOverview,
    tailscale: &TailscaleStatus,
    hosts: &[HostEntry],
    github_ssh: &GitHubSshStatus,
    bridge_cfg: &BridgeConfig,
    native_active: bool,
) -> Vec<HealthCheckItem> {
    let mut checks = Vec::new();
    let private_hosts_count = hosts.iter().filter(|h| h.category == "private").count();

    if native_active {
        let state = crate::proxy_engine::types::load_engine_state();
        let prefs = crate::proxy_engine::types::load_engine_prefs();
        checks.push(HealthCheckItem {
            id: "concord_native_active".to_string(),
            title: "智绘矩阵 原生 Concord 代理引擎".to_string(),
            status: "pass".to_string(),
            summary: format!(
                "Concord 内核在线 · 接入 {} · 出站 {}",
                crate::proxy_engine::types::access_mode_label(&state.access_mode),
                crate::proxy_engine::types::outbound_mode_label(&prefs.last_outbound_mode)
            ),
            detail: format!(
                "锁定地区：日常 {} / AI {} · 控制端口 127.0.0.1:{}",
                prefs.main_region, prefs.ai_region, state.controller_port
            ),
            fix_action: None,
        });

        if prefs.last_outbound_mode == "rule" {
            checks.push(HealthCheckItem {
                id: "proxy_mode".to_string(),
                title: "出站分流模式".to_string(),
                status: "pass".to_string(),
                summary: "当前为规则分流模式".to_string(),
                detail: "国内流量、私有网段、企业内网域名与 Tailscale 均自动精准直连".to_string(),
                fix_action: None,
            });
        } else {
            checks.push(HealthCheckItem {
                id: "proxy_mode".to_string(),
                title: "出站分流模式".to_string(),
                status: "warn".to_string(),
                summary: format!(
                    "当前出站为{}（非规则分流模式）",
                    crate::proxy_engine::types::outbound_mode_label(&prefs.last_outbound_mode)
                ),
                detail: "全局模式会让所有非排除流量统一走代理出口，日常研发建议保持规则分流模式"
                    .to_string(),
                fix_action: Some("switch_rule".to_string()),
            });
        }

        let resolved_dns = resolve_static_intranet_dns(bridge_cfg, &network.detected_internal_dns);
        if !bridge_cfg.use_system_hosts && private_hosts_count > 0 {
            checks.push(HealthCheckItem {
                id: "native_intranet_protection".to_string(),
                title: "原生内网与 /etc/hosts 分流保护".to_string(),
                status: "warn".to_string(),
                summary: format!(
                    "本机检测到 {} 条内网 hosts 记录，但已关闭 /etc/hosts 识别",
                    private_hosts_count
                ),
                detail: "可一键开启本机 /etc/hosts 映射识别，防止 Fake-IP 忽略本地绑定"
                    .to_string(),
                fix_action: Some("enable_system_hosts".to_string()),
            });
        } else {
            let dns_desc = if resolved_dns.is_empty() {
                "系统默认解析".to_string()
            } else {
                resolved_dns.join(", ")
            };
            checks.push(HealthCheckItem {
                id: "native_intranet_protection".to_string(),
                title: "原生内网与 /etc/hosts 分流保护".to_string(),
                status: "pass".to_string(),
                summary: format!(
                    "三大私有网段内置绕行 · {} 个企业域名 · {} 条内网 hosts",
                    bridge_cfg.internal_domains.len(),
                    private_hosts_count
                ),
                detail: format!(
                    "内网 DNS：{} · 本机 /etc/hosts 识别：{}",
                    dns_desc,
                    if bridge_cfg.use_system_hosts { "已开启" } else { "已关闭" }
                ),
                fix_action: None,
            });
        }

        // Only evaluate Tailscale coexistence when Tailscale tunnel is actively connected on this host
        if tailscale.running {
            let ts_badge = match (&tailscale.interface, &tailscale.ipv4) {
                (Some(iface), Some(ip)) => format!("{} · {}", iface, ip),
                (_, Some(ip)) => ip.clone(),
                _ => "在线".to_string(),
            };
            if bridge_cfg.tailscale_coexistence {
                checks.push(HealthCheckItem {
                    id: "tailscale_coexistence".to_string(),
                    title: "Tailscale 与 Concord 共存保护".to_string(),
                    status: "pass".to_string(),
                    summary: format!("Tailscale 在线 ({}) · 原生无感共存保护已生效", ts_badge),
                    detail: "100.64.0.0/10、fd7a:115c:a1e0::/48 与 MagicDNS (+.ts.net) 已自动排除出 TUN 与 Fake-IP"
                        .to_string(),
                    fix_action: None,
                });
            } else {
                checks.push(HealthCheckItem {
                    id: "tailscale_coexistence".to_string(),
                    title: "Tailscale 与 Concord 共存保护".to_string(),
                    status: if crate::proxy_engine::types::mode_uses_tun(&state.access_mode) {
                        "fail"
                    } else {
                        "warn"
                    }
                    .to_string(),
                    summary: format!(
                        "检测到本机 Tailscale 正在连接 ({})，但共存保护已手动关闭",
                        ts_badge
                    ),
                    detail: "开启 TUN 时可能抢占 100.64.0.0/10 组网路由或 MagicDNS，可一键开启 Tailscale 原生共存保护"
                        .to_string(),
                    fix_action: Some("enable_tailscale_coexistence".to_string()),
                });
            }
        }
    } else if clash.mihomo_running {
        let access_desc = if clash.tun_enabled_in_runtime {
            "TUN 模式"
        } else if clash.system_proxy_enabled {
            "系统代理模式"
        } else {
            "仅端口监听"
        };
        checks.push(HealthCheckItem {
            id: "external_verge_active".to_string(),
            title: "外部 Clash Verge 接管中（单引擎互斥避让）".to_string(),
            status: "pass".to_string(),
            summary: format!(
                "{} 在线 ({} · {}) · 智绘矩阵 只读观测不改写外部配置",
                clash.variant,
                crate::proxy_engine::types::outbound_mode_label(&clash.mode),
                access_desc
            ),
            detail: "遵循单引擎互斥边界，智绘矩阵 不向外部 Clash Verge 注入补丁文件；如需与公司内网、Tailscale 无感共存，可在「代理与网络」切换至 智绘矩阵"
                .to_string(),
            fix_action: None,
        });
    } else {
        let ts_note = match (tailscale.running, tailscale.ipv4.as_deref()) {
            (true, Some(ip)) => format!(" · Tailscale 在线 ({})", ip),
            (true, None) => " · Tailscale 在线".to_string(),
            _ => String::new(),
        };
        checks.push(HealthCheckItem {
            id: "system_default_ready".to_string(),
            title: "系统默认直连态（Concord 原生保护已就绪）".to_string(),
            status: "pass".to_string(),
            summary: format!("当前未启用代理接管{}", ts_note),
            detail: format!(
                "Concord 原生内置私有网段、/etc/hosts 识别与 Tailscale 共存保护已就绪（已保存 {} 个企业内网域名）",
                bridge_cfg.internal_domains.len()
            ),
            fix_action: None,
        });
    }

    if github_ssh.configured_443 {
        checks.push(HealthCheckItem {
            id: "github_ssh_443".to_string(),
            title: "GitHub SSH 推送通道（443 端口防阻断）".to_string(),
            status: "pass".to_string(),
            summary: "已配置 ssh.github.com:443，开 TUN 推送 GitHub 代码不受 22 端口封禁影响"
                .to_string(),
            detail: github_ssh.ssh_config_path.clone(),
            fix_action: None,
        });
    } else {
        checks.push(HealthCheckItem {
            id: "github_ssh_443".to_string(),
            title: "GitHub SSH 推送通道（443 端口防阻断）".to_string(),
            status: "warn".to_string(),
            summary: "未配置 GitHub SSH 走 443 端口（开启 TUN 推送时 22 端口易被阻断）".to_string(),
            detail: "多数代理节点会封禁 22 端口，导致 Git 推送 GitHub 时被掐断连接。可一键写入 ~/.ssh/config 改走官方 443 端口（自动备份且保留原有密钥配置）"
                .to_string(),
            fix_action: Some("fix_github_ssh_443".to_string()),
        });
    }

    let mut effective_clash = clash.clone();
    if native_active {
        let est = crate::proxy_engine::types::load_engine_state();
        effective_clash.mihomo_running = true;
        effective_clash.tun_enabled_in_runtime =
            crate::proxy_engine::types::mode_uses_tun(&est.access_mode);
    }
    crate::net_first_aid::append_runtime_system_health_checks(&mut checks, &effective_clash, network);

    checks
}
