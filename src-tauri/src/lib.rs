pub mod ai_subscriptions;
pub mod app_paths;
pub mod bridge_commands;
pub mod clash_verge;
pub mod concord_ws;
pub mod export_file;
pub mod google_usage_probe;
pub mod loopback_http;
pub mod menubar_speed;
pub mod mihomo_cockpit;
pub mod mihomo_transport;
pub mod model_pricing;
pub mod models;
pub mod net_cockpit_tests;
pub mod net_cockpit_types;
pub mod net_commands;
pub mod net_first_aid;
pub mod network;
pub mod proxy_engine;
pub mod proxy_tray;
pub mod security;
pub mod ssh_config;
pub mod tailscale_coexistence;
pub mod window_prefs;

use chrono::Local;
use models::{NameserverPolicyEntry, SystemSnapshot};
use proxy_tray::{setup_menus_and_tray, update_tray_status_label, TrayState};
use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};
#[cfg(target_os = "macos")]
use tauri_plugin_autostart::MacosLauncher;

pub fn collect_snapshot() -> SystemSnapshot {
    let mut clash = clash_verge::inspect_clash_verge();
    let net = network::inspect_network();
    let tailscale = tailscale_coexistence::detect_tailscale_status();
    let hosts = network::parse_etc_hosts();
    let github_ssh = ssh_config::inspect_github_ssh();
    let suggested_config = clash_verge::build_suggested_config(&clash, &net, &hosts);

    if proxy_engine::active_engine::is_native_concord_active() {
        let est = proxy_engine::types::load_engine_state();
        let prefs = proxy_engine::types::load_engine_prefs();
        let domains: Vec<String> =
            tailscale_coexistence::clean_domains(&suggested_config.internal_domains)
                .into_iter()
                .filter(|d| {
                    !(suggested_config.tailscale_coexistence
                        && tailscale_coexistence::is_tailscale_managed_domain(d))
                })
                .collect();
        let intranet_dns = proxy_engine::synthesizer::resolve_static_intranet_dns(
            &suggested_config,
            &net.detected_internal_dns,
        );
        clash.detected = true;
        clash.variant = format!(
            "Concord Native ({})",
            proxy_engine::binary_mgr::resolve_installed_concord_version()
        );
        clash.mihomo_running = true;
        clash.mode = prefs.last_outbound_mode;
        clash.tun_enabled_in_verge = proxy_engine::types::mode_uses_tun(&est.access_mode);
        clash.tun_enabled_in_runtime = proxy_engine::types::mode_uses_tun(&est.access_mode);
        clash.system_proxy_enabled = proxy_engine::types::mode_uses_sysproxy(&est.access_mode);
        clash.external_controller = Some(format!("127.0.0.1:{}", est.controller_port));
        clash.runtime_use_system_hosts = Some(suggested_config.use_system_hosts);
        clash.runtime_route_exclude_address = tailscale_coexistence::effective_tun_exclude_cidrs(
            &suggested_config.exclude_cidrs,
            suggested_config.tailscale_coexistence,
        );
        clash.runtime_fake_ip_filter = tailscale_coexistence::effective_fake_ip_filter_patterns(
            &domains,
            suggested_config.tailscale_coexistence,
        );
        clash.runtime_nameserver_policy = if intranet_dns.is_empty() {
            Vec::new()
        } else {
            domains
                .iter()
                .map(|d| NameserverPolicyEntry {
                    pattern: format!("+.{}", d),
                    servers: intranet_dns.clone(),
                })
                .collect()
        };
        clash.runtime_top_direct_rules = tailscale_coexistence::effective_direct_rules(
            &domains,
            &suggested_config.exclude_cidrs,
            suggested_config.tailscale_coexistence,
        );
    }

    let health_checks = clash_verge::build_health_checks(
        &clash,
        &net,
        &tailscale,
        &hosts,
        &github_ssh,
        &suggested_config,
    );

    SystemSnapshot {
        timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        clash,
        network: net,
        tailscale,
        hosts,
        github_ssh,
        health_checks,
        suggested_config,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let autostart_builder = tauri_plugin_autostart::Builder::new()
        .app_name("ZhihuiMatrix")
        .arg("--autostart");
    #[cfg(target_os = "macos")]
    let autostart_builder = autostart_builder.macos_launcher(MacosLauncher::LaunchAgent);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(autostart_builder.build())
        .setup(|app| {
            setup_menus_and_tray(app)?;
            menubar_speed::start_menubar_speed_loop(app.handle().clone());

            if std::env::args().any(|a| a == "--autostart") {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }

            let tray_app_handle = app.handle().clone();
            std::thread::spawn(move || {
                let initial_snap = collect_snapshot();
                update_tray_status_label(&tray_app_handle, &initial_snap);
            });

            proxy_engine::lifecycle::spawn_startup_and_supervisor(app.handle().clone());

            let usage_app_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                if google_usage_probe::scan_and_persist_usage().is_ok() {
                    let _ = usage_app_handle.emit("usage-updated", true);
                }
                let mut idle_streak: u32 = 0;
                loop {
                    let sleep_secs = if idle_streak >= 3 { 20 } else { 8 };
                    std::thread::sleep(std::time::Duration::from_secs(sleep_secs));
                    if let Ok((_, _, changed)) = google_usage_probe::scan_and_persist_usage() {
                        if changed > 0 {
                            idle_streak = 0;
                            let _ = usage_app_handle.emit("usage-updated", true);
                        } else {
                            idle_streak = idle_streak.saturating_add(1);
                        }
                    }
                }
            });

            let google_ai_app_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(12));
                loop {
                    let _ = ai_subscriptions::commands::tick_scheduled_google_ai_sync(
                        &google_ai_app_handle,
                    );
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if let Some(state) = app.try_state::<TrayState>() {
                    if state.minimize_to_tray.load(Ordering::Relaxed) {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            export_file::save_export_file,
            bridge_commands::get_system_snapshot,
            bridge_commands::apply_bridge_config,
            bridge_commands::reload_clash_core,
            bridge_commands::set_clash_mode,
            bridge_commands::extract_private_host_domains,
            window_prefs::set_window_theme,
            window_prefs::get_minimize_to_tray,
            window_prefs::set_minimize_to_tray,
            window_prefs::get_autostart,
            window_prefs::set_autostart,
            google_usage_probe::scan_google_usage_now,
            ai_subscriptions::commands::get_google_ai_overview,
            ai_subscriptions::commands::refresh_google_ai_quotas_manual,
            ai_subscriptions::commands::sync_google_ai_quotas,
            ai_subscriptions::commands::get_google_ai_agy_cli_status,
            ai_subscriptions::commands::save_google_ai_sync_settings,
            ai_subscriptions::commands::start_google_ai_agy_login,
            ai_subscriptions::commands::submit_google_ai_agy_login_code,
            ai_subscriptions::commands::cancel_google_ai_agy_login,
            ai_subscriptions::commands::unlink_google_ai_agy_profile,
            ai_subscriptions::commands::bind_google_ai_default_agy,
            ai_subscriptions::commands::save_google_ai_account,
            ai_subscriptions::commands::calibrate_google_ai_quota,
            ai_subscriptions::commands::set_active_google_ai_account,
            ai_subscriptions::commands::delete_google_ai_account,
            ai_subscriptions::commands::bootstrap_default_google_ai_accounts,
            ai_subscriptions::commands::open_google_ai_portal,
            net_commands::execute_network_first_aid,
            proxy_engine::get_proxy_engine_snapshot,
            proxy_engine::install_or_verify_concord_binary,
            proxy_engine::import_clash_verge_profiles,
            proxy_engine::save_proxy_subscription,
            proxy_engine::delete_proxy_subscription,
            proxy_engine::refresh_proxy_subscription,
            proxy_engine::switch_active_subscription,
            proxy_engine::set_proxy_access_mode,
            proxy_engine::set_proxy_outbound_mode,
            proxy_engine::select_proxy_node,
            proxy_engine::test_proxy_group_delay,
            proxy_engine::save_intranet_suffixes,
            proxy_engine::undo_last_rule_change,
            proxy_engine::run_network_quick_check,
            proxy_engine::apply_network_quick_fix,
            proxy_engine::resolve_engine_conflict,
            proxy_engine::restore_system_default_network,
            proxy_engine::save_proxy_user_rules,
            proxy_engine::uninstall_tun_daemon_service,
            proxy_engine::get_live_proxy_connections,
            proxy_engine::close_single_proxy_connection,
            proxy_engine::runtime_ops::check_concord_core_update_cmd,
            proxy_engine::runtime_ops::upgrade_concord_core_online_cmd,
            proxy_engine::runtime_ops::start_live_proxy_connections_stream,
            proxy_engine::runtime_ops::stop_live_proxy_connections_stream
        ])
        .build(tauri::generate_context!())
        .expect("error while building Zhihui Matrix");

    app.run(|app_handle, event| match event {
        RunEvent::ExitRequested { .. } | RunEvent::Exit => {
            proxy_engine::lifecycle::on_full_app_exit();
            let _ = app_handle;
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => {
            proxy_tray::show_main_window(app_handle);
        }
        _ => {}
    });
}
