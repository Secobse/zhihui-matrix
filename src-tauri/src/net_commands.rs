use crate::net_cockpit_types::FirstAidActionResult;
use crate::net_first_aid::run_network_first_aid;
use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn execute_network_first_aid(
    app: AppHandle,
    action: String,
) -> Result<FirstAidActionResult, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = run_network_first_aid(&action)?;
        if action == "full_heal" || action == "restore_default" {
            let snap = crate::collect_snapshot();
            crate::proxy_tray::update_tray_status_label(&app_clone, &snap);
            let _ = app_clone.emit("proxy-engine-updated", true);
        }
        Ok(res)
    })
    .await
    .map_err(|e| format!("执行网络急救失败: {}", e))?
}
