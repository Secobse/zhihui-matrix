use super::binary_mgr::{
    write_concord_version_file, ConcordCoreUpdateStatus, ConcordCoreUpgradeOutcome,
};
use super::daemon::{
    deploy_or_repair_daemon_service_with_sha, is_daemon_controller_authenticated,
    is_daemon_plist_present,
};
use super::lifecycle::{
    set_last_engine_error, synthesize_validate_and_reload_running, try_arm_local_standby_port,
};
use super::nethelper::{probe_active_nethelper_protocol, request_nethelper_upgrade_concord};
use super::types::{load_engine_prefs, load_engine_state, load_or_create_controller_secret};
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

pub fn finalize_staged_concord_upgrade_sync(
    status: ConcordCoreUpdateStatus,
    staging_path: PathBuf,
) -> Result<ConcordCoreUpgradeOutcome, String> {
    let prefs = load_engine_prefs();
    let state = load_engine_state();

    if !is_daemon_plist_present() {
        let _ = fs::remove_file(&staging_path);
        return Ok(ConcordCoreUpgradeOutcome {
            previous_version: status.installed_version.clone(),
            current_version: status.latest_version.clone(),
            reloaded_daemon: false,
            message: format!(
                "已下载并校验官方正式版 Concord {}（部署守护引擎后自动生效）",
                status.latest_version
            ),
        });
    }

    let secret = match load_or_create_controller_secret() {
        Ok(s) => s,
        Err(e) => {
            let _ = write_concord_version_file(&status.installed_version);
            let _ = fs::remove_file(&staging_path);
            return Err(e);
        }
    };

    if probe_active_nethelper_protocol(prefs.controller_port, &secret) == Some(1) {
        let _ = fs::remove_file(&staging_path);
        if let Err(err) = deploy_or_repair_daemon_service_with_sha(
            prefs.mixed_port,
            prefs.controller_port,
            &secret,
            Some(&status.expected_sha256),
        ) {
            let _ = write_concord_version_file(&status.installed_version);
            return Err(err);
        }
    } else {
        if let Err(err) = request_nethelper_upgrade_concord(
            prefs.controller_port,
            &secret,
            &staging_path,
            &status.expected_sha256,
        ) {
            let _ = write_concord_version_file(&status.installed_version);
            let _ = fs::remove_file(&staging_path);
            return Err(err);
        }
        let _ = fs::remove_file(&staging_path);
    }

    let mut healthy = false;
    for _ in 0..35 {
        if is_daemon_controller_authenticated(prefs.controller_port, &secret) {
            healthy = true;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if !healthy {
        let _ = write_concord_version_file(&status.installed_version);
        return Err("升级后等待新 Concord 守护控制器健康响应超时 (3.5s)".to_string());
    }

    if state.owner == "native" && state.access_mode != "off" {
        synthesize_validate_and_reload_running()?;
    } else {
        let _ = try_arm_local_standby_port();
    }

    set_last_engine_error(None);
    Ok(ConcordCoreUpgradeOutcome {
        previous_version: status.installed_version.clone(),
        current_version: status.latest_version.clone(),
        reloaded_daemon: true,
        message: format!(
            "已通过官方哈希校验并免密热升级 Concord 内核（{} → {}）",
            status.installed_version, status.latest_version
        ),
    })
}

#[tauri::command]
pub async fn check_concord_core_update_cmd(
) -> Result<super::binary_mgr::ConcordCoreUpdateStatus, String> {
    super::binary_mgr::check_concord_core_update().await
}

#[tauri::command]
pub async fn upgrade_concord_core_online_cmd(
    app: tauri::AppHandle,
) -> Result<super::binary_mgr::ConcordCoreUpgradeOutcome, String> {
    let (status, staging_path) = super::binary_mgr::stage_verified_concord_update().await?;
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = finalize_staged_concord_upgrade_sync(status, staging_path)?;
        super::refresh_tray_and_notify(&app_clone);
        Ok(outcome)
    })
    .await
    .map_err(|e| format!("在线热升级 Concord 内核失败: {}", e))?
}

#[tauri::command]
pub fn start_live_proxy_connections_stream(app: tauri::AppHandle) -> Result<(), String> {
    crate::concord_ws::start_live_connections_stream(app)
}

#[tauri::command]
pub fn stop_live_proxy_connections_stream() {
    crate::concord_ws::stop_live_connections_stream();
}
