pub mod active_engine;
pub mod arbiter;
pub mod binary_mgr;
pub mod daemon;
pub mod daemon_health;
pub mod engine_notice;
pub mod lifecycle;
pub mod nethelper;
pub mod overlay;
pub mod quick_check;
pub mod region_fence;
pub mod restore;
pub mod runtime_ops;
pub mod snapshot;
pub mod subscription;
pub mod synthesizer;
pub mod sysproxy;
pub mod types;
pub mod validator;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_runtime;
#[cfg(test)]
mod tests_ux;

#[cfg(target_os = "macos")]
use daemon::{deploy_or_repair_daemon_service, is_daemon_stack_ready};
use daemon::uninstall_daemon_completely;
use lifecycle::{
    apply_desired_access_mode, build_proxy_engine_snapshot, resolve_conflict_choice,
    select_group_node, set_outbound_mode, switch_active_subscription_sync,
    synthesize_validate_and_reload_running,
};
use subscription::{
    delete_subscription_by_id, fetch_and_cache_subscription,
    import_subscriptions_from_clash_verge, load_subscription_records, subscription_yaml_cache_path,
    to_public_info, upsert_subscription_record,
};
use synthesizer::{backup_before_edit, undo_backup_path, user_rules_path, validate_and_save_user_rules};
use tauri::{AppHandle, Emitter};
#[cfg(target_os = "macos")]
use types::load_or_create_controller_secret;
use types::{
    load_engine_prefs, load_engine_state, proxy_root_dir, save_engine_prefs, ProxyEngineSnapshot,
    ProxySubscriptionInfo, ProxyUserRule, QuickCheckReport, RestoreTransactionReport,
    SaveSubscriptionInput,
};

pub(crate) fn refresh_tray_and_notify(app: &AppHandle) {
    crate::proxy_tray::update_tray_quick_state(app);
    let _ = app.emit("proxy-engine-updated", true);
    let app_bg = app.clone();
    std::thread::spawn(move || {
        let sys_snap = crate::collect_snapshot();
        crate::proxy_tray::update_tray_status_label(&app_bg, &sys_snap);
    });
}

fn notify_with_snapshot(app: &AppHandle, snap: &ProxyEngineSnapshot) {
    crate::proxy_tray::update_tray_quick_state(app);
    let _ = app.emit("proxy-engine-updated", snap);
    let app_bg = app.clone();
    std::thread::spawn(move || {
        let sys_snap = crate::collect_snapshot();
        crate::proxy_tray::update_tray_status_label(&app_bg, &sys_snap);
    });
}

fn is_native_active() -> bool {
    let state = load_engine_state();
    state.owner == "native" && state.access_mode != "off"
}

/// Applies a config-file change: hot reload when active, otherwise keep the :17990 standby armed.
fn reload_after_edit() -> Result<(), String> {
    if is_native_active() {
        synthesize_validate_and_reload_running().map(|_| ())
    } else {
        let _ = lifecycle::try_arm_local_standby_port();
        Ok(())
    }
}

#[tauri::command]
pub async fn get_proxy_engine_snapshot() -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(build_proxy_engine_snapshot)
        .await
        .map_err(|e| format!("读取代理引擎状态失败: {}", e))
}

#[tauri::command]
pub async fn install_or_verify_concord_binary(
    app: AppHandle,
) -> Result<ProxyEngineSnapshot, String> {
    daemon_health::register_deploy_progress_app(&app);
    daemon_health::emit_deploy_progress(daemon_health::DeployStage::Download);
    if let Err(err) = binary_mgr::download_and_verify_concord_binary().await {
        lifecycle::set_last_engine_error(Some(err.clone()));
        let _ = app.emit("proxy-engine-updated", true);
        return Err(err);
    }
    let deploy_res =
        tauri::async_runtime::spawn_blocking(|| -> Result<ProxyEngineSnapshot, String> {
            #[cfg(target_os = "macos")]
            {
                let prefs = load_engine_prefs();
                let secret = load_or_create_controller_secret()?;
                if !is_daemon_stack_ready(prefs.controller_port, &secret) {
                    deploy_or_repair_daemon_service(
                        prefs.mixed_port,
                        prefs.controller_port,
                        &secret,
                    )?;
                }
            }
            lifecycle::set_last_engine_error(None);
            Ok(build_proxy_engine_snapshot())
        })
        .await
        .map_err(|e| format!("部署守护服务异常: {}", e))?;

    match deploy_res {
        Ok(snap) => {
            refresh_tray_and_notify(&app);
            Ok(snap)
        }
        Err(err) => {
            lifecycle::set_last_engine_error(Some(err.clone()));
            let _ = app.emit("proxy-engine-updated", true);
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn import_clash_verge_profiles(app: AppHandle) -> Result<ProxyEngineSnapshot, String> {
    let added_ids = tauri::async_runtime::spawn_blocking(import_subscriptions_from_clash_verge)
        .await
        .map_err(|e| format!("导入 Clash Verge 订阅失败: {}", e))??;
    for sub_id in added_ids {
        let _ = fetch_and_cache_subscription(&sub_id).await;
    }
    let snap = tauri::async_runtime::spawn_blocking(build_proxy_engine_snapshot)
        .await
        .map_err(|e| format!("刷新订阅快照失败: {}", e))?;
    let _ = app.emit("proxy-engine-updated", true);
    Ok(snap)
}

#[tauri::command]
pub async fn save_proxy_subscription(
    app: AppHandle,
    input: SaveSubscriptionInput,
) -> Result<ProxySubscriptionInfo, String> {
    let has_url_update = input
        .url
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let rec = tauri::async_runtime::spawn_blocking(move || upsert_subscription_record(input))
        .await
        .map_err(|e| format!("保存订阅失败: {}", e))??;

    let info = if has_url_update || rec.node_count == 0 {
        let fetched = fetch_and_cache_subscription(&rec.id)
            .await
            .unwrap_or_else(|_| to_public_info(&rec));
        let _ = tauri::async_runtime::spawn_blocking(lifecycle::reload_concord_if_running_or_standby).await;
        fetched
    } else {
        to_public_info(&rec)
    };
    let _ = app.emit("proxy-engine-updated", true);
    Ok(info)
}

#[tauri::command]
pub async fn delete_proxy_subscription(app: AppHandle, id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || delete_subscription_by_id(&id))
        .await
        .map_err(|e| format!("删除订阅失败: {}", e))??;
    let _ = app.emit("proxy-engine-updated", true);
    Ok(())
}

#[tauri::command]
pub async fn refresh_proxy_subscription(
    app: AppHandle,
    id: Option<String>,
) -> Result<ProxyEngineSnapshot, String> {
    let targets: Vec<String> = match id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(single) => vec![single],
        None => load_subscription_records()
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| r.id)
            .collect(),
    };
    if targets.is_empty() {
        return Err("当前暂无可刷新的启用订阅".to_string());
    }

    let mut last_err = None;
    for sub_id in &targets {
        if let Err(e) = fetch_and_cache_subscription(sub_id).await {
            last_err = Some(e);
        }
    }
    if targets.len() == 1 {
        if let Some(e) = last_err {
            return Err(e);
        }
    }

    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let prefs = load_engine_prefs();
        let active_refreshed = prefs
            .active_subscription_id
            .as_ref()
            .map(|a| targets.contains(a))
            .unwrap_or(false);
        if active_refreshed {
            let _ = reload_after_edit();
        }
        refresh_tray_and_notify(&app_clone);
        Ok(build_proxy_engine_snapshot())
    })
    .await
    .map_err(|e| format!("刷新订阅后重载失败: {}", e))?
}

#[tauri::command]
pub async fn switch_active_subscription(
    app: AppHandle,
    id: String,
) -> Result<ProxyEngineSnapshot, String> {
    if !subscription_yaml_cache_path(&id).exists() {
        fetch_and_cache_subscription(&id).await?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let snap = switch_active_subscription_sync(&id)?;
        refresh_tray_and_notify(&app);
        Ok(snap)
    })
    .await
    .map_err(|e| format!("切换订阅异常: {}", e))?
}

#[tauri::command]
pub async fn set_proxy_access_mode(
    app: AppHandle,
    mode: String,
) -> Result<ProxyEngineSnapshot, String> {
    let is_activating = !mode.trim().eq_ignore_ascii_case("off");
    if is_activating && !binary_mgr::effective_concord_bin_for_precheck().exists() {
        daemon_health::register_deploy_progress_app(&app);
        daemon_health::emit_deploy_progress(daemon_health::DeployStage::Download);
        let _ = binary_mgr::download_and_verify_concord_binary().await?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = apply_desired_access_mode(&mode, true)?;
        let mut snap = build_proxy_engine_snapshot();
        snap.action_message = Some(engine_notice::access_mode_switch_message(&mode, &outcome));
        notify_with_snapshot(&app, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| format!("切换接入模式失败: {}", e))?
}

#[tauri::command]
pub async fn set_proxy_outbound_mode(
    app: AppHandle,
    mode: String,
) -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let snap = set_outbound_mode(&mode)?;
        notify_with_snapshot(&app, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| format!("切换出站模式失败: {}", e))?
}

/// Selects a node/group inside any policy group; `node_name = None` clears a fallback-group pin.
#[tauri::command]
pub async fn select_proxy_node(
    app: AppHandle,
    group_name: String,
    node_name: Option<String>,
) -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let snap = select_group_node(&group_name, node_name.as_deref())?;
        notify_with_snapshot(&app, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| format!("切换节点失败: {}", e))?
}

#[tauri::command]
pub async fn test_proxy_group_delay(group_name: String) -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        quick_check::test_target_delay_fast(&group_name)?;
        Ok(build_proxy_engine_snapshot())
    })
    .await
    .map_err(|e| format!("延迟测试失败: {}", e))?
}

#[tauri::command]
pub async fn resolve_engine_conflict(
    app: AppHandle,
    keep: String,
) -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let snap = resolve_conflict_choice(&keep)?;
        refresh_tray_and_notify(&app);
        Ok(snap)
    })
    .await
    .map_err(|e| format!("处理引擎冲突失败: {}", e))?
}

#[tauri::command]
pub async fn restore_system_default_network(
    app: AppHandle,
    force_reset_dns: Option<bool>,
) -> Result<RestoreTransactionReport, String> {
    let force = force_reset_dns.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let mut prefs = load_engine_prefs();
        prefs.last_access_mode = "off".to_string();
        let _ = save_engine_prefs(&prefs);
        let report = restore::restore_system_default_with_standby(force, true);
        refresh_tray_and_notify(&app);
        report
    })
    .await
    .map_err(|e| format!("恢复系统默认网络失败: {}", e))
}

#[tauri::command]
pub async fn save_proxy_user_rules(
    app: AppHandle,
    rules: Vec<ProxyUserRule>,
) -> Result<Vec<ProxyUserRule>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let prev_rules = synthesizer::load_user_rules();
        let saved = validate_and_save_user_rules(rules)?;
        let changed_rules = crate::mihomo_cockpit::diff_changed_user_rules(&prev_rules, &saved);
        let was_active = is_native_active();
        reload_after_edit()?;
        if was_active {
            // Keep Fake-IP mappings intact and evict ONLY sockets matching the modified rule(s).
            let _ = crate::mihomo_cockpit::close_connections_matching_rules(&changed_rules);
        }
        refresh_tray_and_notify(&app);
        Ok::<Vec<ProxyUserRule>, String>(saved)
    })
    .await
    .map_err(|e| format!("保存分流规则失败: {}", e))?
}

/// Saves company intranet suffixes (split DNS + DIRECT + system-proxy bypass) in one step.
#[tauri::command]
pub async fn save_intranet_suffixes(
    app: AppHandle,
    domains: Vec<String>,
) -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (net, _) = snapshot::refresh_environment();
        let mut cfg = snapshot::effective_bridge_config(&net);
        cfg.internal_domains = domains;
        backup_before_edit(&proxy_root_dir().join("bridge_config.json"));
        let res = crate::tailscale_coexistence::apply_native_bridge_config(&cfg)?;
        if !res.reloaded {
            let _ = lifecycle::try_arm_local_standby_port();
        }
        refresh_tray_and_notify(&app);
        let mut snap = build_proxy_engine_snapshot();
        snap.action_message = Some("公司内网后缀已保存并生效".to_string());
        Ok(snap)
    })
    .await
    .map_err(|e| format!("保存公司内网后缀失败: {}", e))?
}

/// One-level undo for the routing drawer: restores the previous rules / intranet suffixes.
#[tauri::command]
pub async fn undo_last_rule_change(app: AppHandle) -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let files = [user_rules_path(), proxy_root_dir().join("bridge_config.json")];
        let mut restored = 0;
        for path in &files {
            let prev = undo_backup_path(path);
            if prev.exists() {
                std::fs::rename(&prev, path).map_err(|e| format!("恢复 {:?} 失败: {}", path, e))?;
                restored += 1;
            }
        }
        if restored == 0 {
            return Err("没有可撤销的修改".to_string());
        }
        let _ = snapshot::refresh_environment();
        if let Some(cfg) = types::load_shared_bridge_config() {
            let _ = crate::tailscale_coexistence::sync_system_proxy_bypass(&cfg);
        }
        reload_after_edit()?;
        refresh_tray_and_notify(&app);
        let mut snap = build_proxy_engine_snapshot();
        snap.action_message = Some("已撤销上次分流修改".to_string());
        Ok(snap)
    })
    .await
    .map_err(|e| format!("撤销失败: {}", e))?
}

#[tauri::command]
pub async fn run_network_quick_check() -> Result<QuickCheckReport, String> {
    tauri::async_runtime::spawn_blocking(quick_check::run_quick_check)
        .await
        .map_err(|e| format!("网络急救检查失败: {}", e))
}

#[tauri::command]
pub async fn apply_network_quick_fix(app: AppHandle) -> Result<QuickCheckReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let report = quick_check::apply_quick_fix();
        refresh_tray_and_notify(&app);
        report
    })
    .await
    .map_err(|e| format!("一键修复失败: {}", e))
}

#[tauri::command]
pub async fn uninstall_tun_daemon_service(app: AppHandle) -> Result<ProxyEngineSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if is_native_active() {
            let _ = apply_desired_access_mode("off", true);
        }
        uninstall_daemon_completely()?;
        refresh_tray_and_notify(&app);
        Ok(build_proxy_engine_snapshot())
    })
    .await
    .map_err(|e| format!("卸载 Concord 守护服务失败: {}", e))?
}

#[tauri::command]
pub async fn get_live_proxy_connections(
) -> Result<crate::mihomo_cockpit::LiveConnectionsOverview, String> {
    tauri::async_runtime::spawn_blocking(crate::mihomo_cockpit::inspect_live_connections_overview)
        .await
        .map_err(|e| format!("读取实时活跃连接失败: {}", e))
}

#[tauri::command]
pub async fn close_single_proxy_connection(connection_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::mihomo_cockpit::close_single_mihomo_connection(&connection_id)
    })
    .await
    .map_err(|e| format!("断开指定连接失败: {}", e))?
}
