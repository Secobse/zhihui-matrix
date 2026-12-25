use crate::proxy_tray::TrayState;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, State, Theme};
use tauri_plugin_autostart::ManagerExt;

pub fn sync_appearance_internal(app: &AppHandle, mode: &str) {
    let target_theme = match mode {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    };
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_theme(target_theme);
    }
    if let Some(state) = app.try_state::<TrayState>() {
        let _ = state
            .theme_system_item
            .set_checked(mode != "light" && mode != "dark");
        let _ = state.theme_light_item.set_checked(mode == "light");
        let _ = state.theme_dark_item.set_checked(mode == "dark");
    }
}

#[cfg(target_os = "macos")]
pub fn sync_macos_launch_agent_bundle_id() {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let plist_path = home
        .join("Library")
        .join("LaunchAgents")
        .join("ZhihuiMatrix.plist");
    if let Ok(raw) = std::fs::read_to_string(&plist_path) {
        let empty_assoc = "<key>AssociatedBundleIdentifiers</key>\n  <array></array>";
        let bound_assoc = "<key>AssociatedBundleIdentifiers</key>\n  <array><string>org.secobse.zhihui-matrix</string></array>";
        if raw.contains(empty_assoc) {
            let _ = std::fs::write(&plist_path, raw.replace(empty_assoc, bound_assoc));
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn sync_macos_launch_agent_bundle_id() {}

#[tauri::command]
pub fn set_window_theme(app: AppHandle, mode: String) {
    sync_appearance_internal(&app, &mode);
}

#[tauri::command]
pub fn get_minimize_to_tray(state: State<'_, TrayState>) -> bool {
    state.minimize_to_tray.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn set_minimize_to_tray(state: State<'_, TrayState>, enabled: bool) -> bool {
    state.minimize_to_tray.store(enabled, Ordering::Relaxed);
    let _ = state.minimize_item.set_checked(enabled);
    enabled
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let mgr = app.autolaunch();
    if enabled {
        mgr.enable().map_err(|e| format!("开启开机自启失败: {}", e))?;
        sync_macos_launch_agent_bundle_id();
    } else {
        mgr.disable()
            .map_err(|e| format!("关闭开机自启失败: {}", e))?;
    }
    let current = mgr.is_enabled().unwrap_or(enabled);
    if let Some(state) = app.try_state::<TrayState>() {
        let _ = state.autostart_item.set_checked(current);
    }
    Ok(current)
}
