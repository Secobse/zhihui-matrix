use std::env;
use zhihui_matrix_lib::{clash_verge, collect_snapshot, proxy_engine, ssh_config};

fn badge(status: &str) -> &'static str {
    match status {
        "pass" => "\x1b[32m[PASS]\x1b[0m",
        "warn" => "\x1b[33m[WARN]\x1b[0m",
        "fail" => "\x1b[31m[FAIL]\x1b[0m",
        _ => "[INFO]",
    }
}

fn print_usage() {
    println!("智绘矩阵 CLI (zhihui-matrix-cli) — 原生 Concord 代理、系统默认恢复与内网分流诊断工具");
    println!();
    println!("用法:");
    println!("  zhihui-matrix-cli audit [--restore-check]   执行全项网络体检（可选输出 5 项系统默认回读校验）");
    println!("  zhihui-matrix-cli mode <off|sysproxy|tun>   免密切换接入模式（off 保留本地静默待命端口）");
    println!("  zhihui-matrix-cli restore-default [--force-dns]");
    println!("                                              一键恢复系统默认网络并切入空载休眠态");
    println!("  zhihui-matrix-cli check [--fix]             网络急救：秒级检查内核 / 出口 / DNS / Tailscale（--fix 一键修复）");
    println!("  zhihui-matrix-cli reload                    触发当前生效代理内核（Concord / 控制器）立即热重载");
    println!("  zhihui-matrix-cli upgrade-core              在线拉取并校验最新官方 Concord 内核，升级本机守护栈并无损热重载");
    println!("  zhihui-matrix-cli test-github-ssh           实测 GitHub SSH 22/443 端口与认证连通性");
    println!("  zhihui-matrix-cli fix-github-ssh            一键配置 ~/.ssh/config 让 GitHub SSH 改走 443");
    println!("  zhihui-matrix-cli json                      输出完整环境体检 JSON");
}

fn print_restore_checks() {
    let checks = proxy_engine::restore::verify_system_default_readback();
    println!("\n=== 系统默认核心 5 项回读校验 (SystemDefault Readback) ===");
    for c in &checks {
        println!(
            "{} {} — {}\n       {}",
            badge(if c.passed { "pass" } else { "fail" }),
            c.title,
            c.summary,
            c.detail
        );
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("audit");

    match sub {
        "audit" => {
            let snap = collect_snapshot();
            println!("=== 智绘矩阵 环境体检 ({}) ===", snap.timestamp);
            println!(
                "代理内核: {} | 模式: {} | TUN(运行时): {}",
                snap.clash.variant, snap.clash.mode, snap.clash.tun_enabled_in_runtime
            );
            let ts_label = if snap.tailscale.running {
                format!(
                    "在线 ({} {})",
                    snap.tailscale.interface.as_deref().unwrap_or("utun"),
                    snap.tailscale.ipv4.as_deref().unwrap_or("")
                )
            } else if snap.tailscale.installed {
                "已安装（未连接）".to_string()
            } else {
                "未安装".to_string()
            };
            println!(
                "默认出口: {} (网关 {}) | 探测内网 DNS: {} | Tailscale: {}",
                snap.network.default_interface.as_deref().unwrap_or("-"),
                snap.network.default_gateway.as_deref().unwrap_or("-"),
                if snap.network.detected_internal_dns.is_empty() {
                    "-".to_string()
                } else {
                    snap.network.detected_internal_dns.join(", ")
                },
                ts_label
            );
            println!();
            for item in &snap.health_checks {
                println!("{} {} — {}", badge(&item.status), item.title, item.summary);
                println!("       {}", item.detail);
            }
            if args.iter().any(|a| a == "--restore-check") {
                print_restore_checks();
            }
        }
        "mode" => {
            let Some(target) = args.get(1).map(|s| s.as_str()) else {
                eprintln!("请指定目标接入模式: off | sysproxy | tun | hybrid");
                print_usage();
                std::process::exit(1);
            };
            match proxy_engine::lifecycle::apply_desired_access_mode(target, true) {
                Ok(_) => println!("{} 已切换接入模式至: {}", badge("pass"), target),
                Err(e) => {
                    eprintln!("{} 切换接入模式失败: {}", badge("fail"), e);
                    std::process::exit(1);
                }
            }
        }
        "restore-default" => {
            if args.iter().any(|a| a == "--guardian") {
                proxy_engine::daemon::cleanup_legacy_guardian_agent_if_present();
                return;
            }
            let force_dns = args.iter().any(|a| a == "--force-dns");
            let mut prefs = proxy_engine::types::load_engine_prefs();
            prefs.last_access_mode = "off".to_string();
            let _ = proxy_engine::types::save_engine_prefs(&prefs);
            let rep = proxy_engine::restore::restore_system_default(force_dns);
            println!(
                "{} {}",
                badge(if rep.success { "pass" } else { "warn" }),
                rep.message
            );
            for step in &rep.steps {
                println!("  • {}", step);
            }
            for c in &rep.checks {
                println!(
                    "  {} {}: {}",
                    badge(if c.passed { "pass" } else { "fail" }),
                    c.title,
                    c.summary
                );
            }
            if !rep.success && !rep.requires_dns_confirm {
                std::process::exit(1);
            }
        }
        "check" => {
            let rep = if args.iter().any(|a| a == "--fix") {
                proxy_engine::quick_check::apply_quick_fix()
            } else {
                proxy_engine::quick_check::run_quick_check()
            };
            for item in &rep.items {
                println!("{} {}: {}", badge(&item.status), item.title, item.detail);
            }
            if !rep.healthy {
                std::process::exit(1);
            }
        }
        "reload" => {
            let res = if proxy_engine::active_engine::is_native_concord_active() {
                proxy_engine::active_engine::reload_native_concord()
            } else {
                clash_verge::reload_clash_core()
            };
            println!(
                "{} [{}] {}",
                badge(if res.success { "pass" } else { "fail" }),
                res.transport,
                res.message
            );
            if !res.success {
                std::process::exit(1);
            }
        }
        "test-github-ssh" => {
            let res = ssh_config::test_github_ssh();
            println!(
                "{} GitHub SSH 22 端口: {} | 443 端口: {} | 认证: {}",
                badge(if res.ssh_auth_ok { "pass" } else { "fail" }),
                if res.port22_ok {
                    format!("畅通 ({}ms)", res.port22_latency_ms.unwrap_or(0))
                } else {
                    "被阻断/超时".to_string()
                },
                if res.port443_ok {
                    format!("畅通 ({}ms)", res.port443_latency_ms.unwrap_or(0))
                } else {
                    "不可达".to_string()
                },
                if res.ssh_auth_ok {
                    format!("通过 ({})", res.authenticated_user.as_deref().unwrap_or("-"))
                } else {
                    "失败".to_string()
                }
            );
            println!("  {}", res.summary);
            if !res.raw_output.is_empty() {
                println!("  SSH 输出: {}", res.raw_output);
            }
        }
        "fix-github-ssh" => match ssh_config::apply_github_ssh_443() {
            Ok(res) => {
                println!("{} {}", badge("pass"), res.message);
                if let Some(b) = res.backup_path {
                    println!("  已自动备份原文件至: {}", b);
                }
            }
            Err(e) => {
                eprintln!("{} {}", badge("fail"), e);
                std::process::exit(1);
            }
        },
        "json" => {
            let snap = collect_snapshot();
            println!(
                "{}",
                serde_json::to_string_pretty(&snap).unwrap_or_else(|_| "{}".to_string())
            );
        }
        "upgrade-core" => {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to init tokio runtime");
            let staged = rt.block_on(proxy_engine::binary_mgr::stage_verified_concord_update());
            match staged.and_then(|(st, path)| {
                proxy_engine::runtime_ops::finalize_staged_concord_upgrade_sync(st, path)
            }) {
                Ok(out) => println!("{} {}", badge("pass"), out.message),
                Err(e) => {
                    eprintln!("{} 内核升级失败: {}", badge("fail"), e);
                    std::process::exit(1);
                }
            }
        }
        "nethelper-daemon" => {
            if let Err(e) = proxy_engine::nethelper::run_nethelper_daemon(&args[1..]) {
                eprintln!("[ERROR] nethelper-daemon: {}", e);
                std::process::exit(1);
            }
        }
        _ => print_usage(),
    }
}
