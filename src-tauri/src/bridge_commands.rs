use crate::models::{ApplyResult, BridgeConfig, ReloadResult, SystemSnapshot};
use crate::proxy_tray::update_tray_status_label;
use crate::tailscale_coexistence::{apply_native_bridge_config, is_tailscale_managed_domain};
use crate::{clash_verge, collect_snapshot, network};
use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn get_system_snapshot(app: AppHandle) -> Result<SystemSnapshot, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let snap = collect_snapshot();
        update_tray_status_label(&app_clone, &snap);
        snap
    })
    .await
    .map_err(|e| format!("后台采集系统状态失败: {}", e))
}

#[tauri::command]
pub async fn apply_bridge_config(
    app: AppHandle,
    config: BridgeConfig,
) -> Result<ApplyResult, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = apply_native_bridge_config(&config)?;
        let snap = collect_snapshot();
        update_tray_status_label(&app_clone, &snap);
        let _ = app_clone.emit("proxy-engine-updated", true);
        Ok(res)
    })
    .await
    .map_err(|e| format!("保存分流策略失败: {}", e))?
}

#[tauri::command]
pub async fn reload_clash_core(app: AppHandle) -> Result<ReloadResult, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = if crate::proxy_engine::active_engine::is_native_concord_active() {
            crate::proxy_engine::active_engine::reload_native_concord()
        } else {
            clash_verge::reload_clash_core()
        };
        let snap = collect_snapshot();
        update_tray_status_label(&app_clone, &snap);
        res
    })
    .await
    .map_err(|e| format!("后台热重载失败: {}", e))
}

#[tauri::command]
pub async fn set_clash_mode(app: AppHandle, mode: String) -> Result<ReloadResult, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = clash_verge::set_clash_mode(&mode)?;
        let snap = collect_snapshot();
        update_tray_status_label(&app_clone, &snap);
        Ok(res)
    })
    .await
    .map_err(|e| format!("后台切换模式失败: {}", e))?
}

#[tauri::command]
pub fn extract_private_host_domains() -> Vec<String> {
    let hosts = network::parse_etc_hosts();
    let mut out = Vec::new();
    for h in hosts {
        if h.category == "private" && h.domain != "localhost" {
            let root = network::extract_root_domain(&h.domain);
            if !is_tailscale_managed_domain(&root) && !out.contains(&root) {
                out.push(root);
            }
        }
    }
    out
}
