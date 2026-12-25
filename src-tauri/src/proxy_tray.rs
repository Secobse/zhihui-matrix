use crate::models::{ReloadResult, SystemSnapshot};
use crate::proxy_engine::active_engine::{
    active_runtime_mode_and_liveness, is_native_concord_active, reload_native_concord,
};
use crate::proxy_engine::engine_notice::access_mode_switch_message;
use crate::proxy_engine::lifecycle::{
    apply_desired_access_mode, request_full_quit, set_outbound_mode,
};
use crate::proxy_engine::restore::restore_system_default;
use crate::proxy_engine::types::{load_engine_prefs, load_engine_state, save_engine_prefs};
use crate::window_prefs::{sync_appearance_internal, sync_macos_launch_agent_bundle_id};
#[cfg(target_os = "macos")]
use tauri::menu::{AboutMetadata, PredefinedMenuItem};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::image::Image;
use tauri::menu::{
    CheckMenuItem, CheckMenuItemBuilder, MenuBuilder, MenuItem, MenuItemBuilder, SubmenuBuilder,
};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;

pub struct TrayState {
    pub minimize_to_tray: AtomicBool,
    pub status_item: MenuItem<tauri::Wry>,
    pub access_sysproxy_item: CheckMenuItem<tauri::Wry>,
    pub access_tun_item: CheckMenuItem<tauri::Wry>,
    pub access_off_item: CheckMenuItem<tauri::Wry>,
    pub mode_rule_item: CheckMenuItem<tauri::Wry>,
    pub mode_global_item: CheckMenuItem<tauri::Wry>,
    pub mode_direct_item: CheckMenuItem<tauri::Wry>,
    pub minimize_item: CheckMenuItem<tauri::Wry>,
    pub menubar_speed_item: CheckMenuItem<tauri::Wry>,
    pub autostart_item: CheckMenuItem<tauri::Wry>,
    pub theme_system_item: CheckMenuItem<tauri::Wry>,
    pub theme_light_item: CheckMenuItem<tauri::Wry>,
    pub theme_dark_item: CheckMenuItem<tauri::Wry>,
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn format_tray_status(snap: &SystemSnapshot) -> String {
    let (running, mode, tun_on, owner) = active_runtime_mode_and_liveness();
    let est = load_engine_state();
    if owner == "native" && running {
        let access_label = crate::proxy_engine::types::access_mode_label(&est.access_mode);
        return format!(
            "Concord 运行中 · {} · {}",
            access_label,
            crate::proxy_engine::types::outbound_mode_label(&mode)
        );
    }
    if owner == "verge" && running {
        return format!(
            "外部代理运行中 · {} · TUN {}",
            crate::proxy_engine::types::outbound_mode_label(&mode),
            if tun_on { "开" } else { "关" }
        );
    }
    let fails = snap
        .health_checks
        .iter()
        .filter(|c| c.status == "fail")
        .count();
    if fails > 0 {
        format!("代理已关闭 · 检测到 {} 项网络残留告警", fails)
    } else {
        "状态：系统默认直连（代理未启用）".to_string()
    }
}

pub(crate) fn update_tray_quick_state(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayState>() {
        let est = load_engine_state();
        let prefs = load_engine_prefs();
        let native_mode = if est.owner == "native" {
            est.access_mode.as_str()
        } else {
            "off"
        };
        let status_text = if native_mode != "off" {
            format!(
                "Concord 运行中 · {} · {}",
                crate::proxy_engine::types::access_mode_label(native_mode),
                crate::proxy_engine::types::outbound_mode_label(&prefs.last_outbound_mode)
            )
        } else {
            "状态：系统默认直连（代理未启用）".to_string()
        };
        let _ = state.status_item.set_text(status_text);
        let _ = state
            .access_sysproxy_item
            .set_checked(crate::proxy_engine::types::mode_uses_sysproxy(native_mode));
        let _ = state
            .access_tun_item
            .set_checked(crate::proxy_engine::types::mode_uses_tun(native_mode));
        let _ = state.access_off_item.set_checked(native_mode == "off");
        let _ = state.mode_rule_item.set_checked(prefs.last_outbound_mode == "rule");
        let _ = state.mode_global_item.set_checked(prefs.last_outbound_mode == "global");
        let _ = state.mode_direct_item.set_checked(prefs.last_outbound_mode == "direct");
    }
}

pub(crate) fn update_tray_status_label(app: &AppHandle, snap: &SystemSnapshot) {
    if let Some(state) = app.try_state::<TrayState>() {
        let (_, mode, _, owner) = active_runtime_mode_and_liveness();
        let est = load_engine_state();
        let native_mode = if owner == "native" {
            est.access_mode.as_str()
        } else {
            "off"
        };
        let _ = state.status_item.set_text(format_tray_status(snap));
        let _ = state
            .access_sysproxy_item
            .set_checked(crate::proxy_engine::types::mode_uses_sysproxy(native_mode));
        let _ = state
            .access_tun_item
            .set_checked(crate::proxy_engine::types::mode_uses_tun(native_mode));
        let _ = state.access_off_item.set_checked(native_mode == "off");
        let _ = state.mode_rule_item.set_checked(mode == "rule");
        let _ = state.mode_global_item.set_checked(mode == "global");
        let _ = state.mode_direct_item.set_checked(mode == "direct");
    }
}

pub fn setup_menus_and_tray(app: &mut tauri::App) -> tauri::Result<()> {
    sync_macos_launch_agent_bundle_id();

    #[cfg(target_os = "macos")]
    {
        let about_meta = AboutMetadata {
            name: Some("智绘矩阵".to_string()),
            version: Some(app.package_info().version.to_string()),
            comments: Some(
                "智绘矩阵 (Zhihui Matrix) — 原生网络分流主控与 Google AI 订阅额度矩阵工作台"
                    .to_string(),
            ),
            ..Default::default()
        };
        let app_submenu = SubmenuBuilder::new(app, "智绘矩阵")
            .item(&PredefinedMenuItem::about(
                app,
                Some("关于 智绘矩阵"),
                Some(about_meta),
            )?)
            .separator()
            .item(&PredefinedMenuItem::services(app, None)?)
            .separator()
            .item(&PredefinedMenuItem::hide(app, Some("隐藏 智绘矩阵"))?)
            .item(&PredefinedMenuItem::hide_others(app, Some("隐藏其他"))?)
            .item(&PredefinedMenuItem::show_all(app, Some("全部显示"))?)
            .separator()
            .item(&PredefinedMenuItem::quit(app, Some("退出 智绘矩阵"))?)
            .build()?;
        let edit_submenu = SubmenuBuilder::new(app, "编辑")
            .item(&PredefinedMenuItem::undo(app, None)?)
            .item(&PredefinedMenuItem::redo(app, None)?)
            .separator()
            .item(&PredefinedMenuItem::cut(app, None)?)
            .item(&PredefinedMenuItem::copy(app, None)?)
            .item(&PredefinedMenuItem::paste(app, None)?)
            .item(&PredefinedMenuItem::select_all(app, None)?)
            .build()?;
        let window_submenu = SubmenuBuilder::new(app, "窗口")
            .item(&PredefinedMenuItem::minimize(app, None)?)
            .item(&PredefinedMenuItem::maximize(app, None)?)
            .separator()
            .item(&PredefinedMenuItem::close_window(app, None)?)
            .build()?;
        app.set_menu(
            MenuBuilder::new(app)
                .items(&[&app_submenu, &edit_submenu, &window_submenu])
                .build()?,
        )?;
    }

    let status_item = MenuItemBuilder::with_id("status", "状态：正在体检...")
        .enabled(false)
        .build(app)?;
    let show_item = MenuItemBuilder::with_id("show", "打开智绘矩阵主窗口").build(app)?;

    let access_sysproxy_item =
        CheckMenuItemBuilder::with_id("access_sysproxy", "系统代理模式（免 Root 推荐）")
            .checked(false)
            .build(app)?;
    let access_tun_item = CheckMenuItemBuilder::with_id("access_tun", "TUN 增强（含终端 CLI）")
        .checked(false)
        .build(app)?;
    let access_off_item = CheckMenuItemBuilder::with_id("access_off", "关闭代理并恢复系统默认")
        .checked(true)
        .build(app)?;
    let access_submenu = SubmenuBuilder::new(app, "Concord 代理接入")
        .item(&access_sysproxy_item)
        .item(&access_tun_item)
        .separator()
        .item(&access_off_item)
        .build()?;

    let mode_rule_item = CheckMenuItemBuilder::with_id("mode_rule", "规则分流")
        .checked(true)
        .build(app)?;
    let mode_global_item = CheckMenuItemBuilder::with_id("mode_global", "全局代理")
        .checked(false)
        .build(app)?;
    let mode_direct_item = CheckMenuItemBuilder::with_id("mode_direct", "直连出站")
        .checked(false)
        .build(app)?;
    let mode_submenu = SubmenuBuilder::new(app, "出站分流策略")
        .item(&mode_rule_item)
        .item(&mode_global_item)
        .item(&mode_direct_item)
        .build()?;

    let restore_default_item =
        MenuItemBuilder::with_id("restore_default", "一键恢复系统默认网络").build(app)?;
    let reload_item = MenuItemBuilder::with_id("reload_clash", "热重载当前代理内核").build(app)?;
    let audit_item = MenuItemBuilder::with_id("audit", "立即刷新网络体检").build(app)?;
    let sync_quota_item =
        MenuItemBuilder::with_id("sync_quota", "立即同步 Google AI 订阅额度").build(app)?;

    let theme_system_item = CheckMenuItemBuilder::with_id("theme_system", "跟随系统双生主题")
        .checked(true)
        .build(app)?;
    let theme_light_item = CheckMenuItemBuilder::with_id("theme_light", "切换到浅色双生")
        .checked(false)
        .build(app)?;
    let theme_dark_item = CheckMenuItemBuilder::with_id("theme_dark", "切换到深色双生")
        .checked(false)
        .build(app)?;
    let appearance_submenu = SubmenuBuilder::new(app, "外观模式")
        .item(&theme_system_item)
        .item(&theme_light_item)
        .item(&theme_dark_item)
        .build()?;

    let show_menubar_speed = load_engine_prefs().show_menubar_speed;
    let menubar_speed_item =
        CheckMenuItemBuilder::with_id("menubar_speed_toggle", "在顶部菜单栏显示实时网速")
            .checked(show_menubar_speed)
            .build(app)?;
    let minimize_item =
        CheckMenuItemBuilder::with_id("minimize_toggle", "关闭窗口时后台常驻菜单栏")
            .checked(true)
            .build(app)?;
    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);
    let autostart_item = CheckMenuItemBuilder::with_id("autostart_toggle", "登录时自动启动")
        .checked(autostart_enabled)
        .build(app)?;
    let quit_item =
        MenuItemBuilder::with_id("quit", "完全退出智绘矩阵（恢复系统默认）").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&status_item)
        .separator()
        .item(&show_item)
        .item(&access_submenu)
        .item(&mode_submenu)
        .item(&restore_default_item)
        .item(&reload_item)
        .item(&audit_item)
        .item(&sync_quota_item)
        .separator()
        .item(&appearance_submenu)
        .item(&menubar_speed_item)
        .item(&minimize_item)
        .item(&autostart_item)
        .item(&quit_item)
        .build()?;

    app.manage(TrayState {
        minimize_to_tray: AtomicBool::new(true),
        status_item,
        access_sysproxy_item,
        access_tun_item,
        access_off_item,
        mode_rule_item,
        mode_global_item,
        mode_direct_item,
        minimize_item,
        menubar_speed_item,
        autostart_item,
        theme_system_item,
        theme_light_item,
        theme_dark_item,
    });

    let tray_image = Image::from_bytes(include_bytes!("../icons/tray-icon.png"))?;
    let _tray = TrayIconBuilder::with_id("main-tray")
        .icon_templated(tray_image)
        .tooltip("智绘矩阵 — 原生网络分流主控与 Google AI 订阅额度工作台")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(handle_tray_menu_event)
        .build(app)?;
    crate::menubar_speed::init_tray_speed_title(app.handle(), show_menubar_speed);

    Ok(())
}

fn emit_tray_toast(app: &AppHandle, success: bool, transport: &str, message: String) {
    let _ = app.emit(
        "tray-toast",
        ReloadResult {
            success,
            transport: transport.to_string(),
            message,
        },
    );
}

fn handle_tray_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    let id = event.id().as_ref().to_string();
    match id.as_str() {
        "show" => show_main_window(app),
        "access_sysproxy" | "access_tun" | "access_off" => {
            let est = load_engine_state();
            let cur = if est.owner == "native" {
                est.access_mode.as_str()
            } else {
                "off"
            };
            let target = match id.as_str() {
                "access_sysproxy" => crate::proxy_engine::types::compose_access_mode(
                    !crate::proxy_engine::types::mode_uses_sysproxy(cur),
                    crate::proxy_engine::types::mode_uses_tun(cur),
                ),
                "access_tun" => crate::proxy_engine::types::compose_access_mode(
                    crate::proxy_engine::types::mode_uses_sysproxy(cur),
                    !crate::proxy_engine::types::mode_uses_tun(cur),
                ),
                _ => "off",
            };
            let app_h = app.clone();
            std::thread::spawn(move || {
                match apply_desired_access_mode(target, true) {
                    Ok(outcome) => emit_tray_toast(
                        &app_h,
                        true,
                        "concord",
                        access_mode_switch_message(target, &outcome),
                    ),
                    Err(e) => {
                        show_main_window(&app_h);
                        emit_tray_toast(&app_h, false, "concord", e);
                    }
                }
                update_tray_quick_state(&app_h);
                let _ = app_h.emit("proxy-engine-updated", true);
                let _ = app_h.emit("tray-refresh", ());
                let snap = crate::collect_snapshot();
                update_tray_status_label(&app_h, &snap);
            });
        }
        "restore_default" => {
            let app_h = app.clone();
            std::thread::spawn(move || {
                let mut prefs = load_engine_prefs();
                prefs.last_access_mode = "off".to_string();
                let _ = save_engine_prefs(&prefs);
                let rep = restore_system_default(false);
                let snap = crate::collect_snapshot();
                update_tray_status_label(&app_h, &snap);
                emit_tray_toast(&app_h, rep.success, "restore", rep.message);
                let _ = app_h.emit("proxy-engine-updated", true);
                let _ = app_h.emit("tray-refresh", ());
            });
        }
        "mode_rule" | "mode_global" | "mode_direct" => {
            let target = match id.as_str() {
                "mode_global" => "global",
                "mode_direct" => "direct",
                _ => "rule",
            };
            let app_h = app.clone();
            std::thread::spawn(move || {
                let res = if is_native_concord_active() {
                    set_outbound_mode(target).map(|_| ReloadResult {
                        success: true,
                        transport: "concord-http".into(),
                        message: format!(
                            "Concord 已切换至{}模式",
                            crate::proxy_engine::types::outbound_mode_label(target)
                        ),
                    })
                } else {
                    crate::clash_verge::set_clash_mode(target)
                };
                if let Ok(r) = res {
                    let snap = crate::collect_snapshot();
                    update_tray_status_label(&app_h, &snap);
                    let _ = app_h.emit("tray-toast", &r);
                    let _ = app_h.emit("proxy-engine-updated", true);
                    let _ = app_h.emit("tray-refresh", ());
                }
            });
        }
        "reload_clash" => {
            let app_h = app.clone();
            std::thread::spawn(move || {
                let res = if is_native_concord_active() {
                    reload_native_concord()
                } else {
                    crate::clash_verge::reload_clash_core()
                };
                let snap = crate::collect_snapshot();
                update_tray_status_label(&app_h, &snap);
                let _ = app_h.emit("tray-toast", &res);
                let _ = app_h.emit("tray-refresh", ());
            });
        }
        "audit" => {
            let app_h = app.clone();
            std::thread::spawn(move || {
                let snap = crate::collect_snapshot();
                update_tray_status_label(&app_h, &snap);
                let _ = app_h.emit("tray-refresh", ());
            });
        }
        "sync_quota" => {
            let app_h = app.clone();
            std::thread::spawn(move || {
                match crate::ai_subscriptions::commands::trigger_manual_google_ai_sync_blocking(
                    &app_h,
                ) {
                    Ok(msg) => emit_tray_toast(&app_h, true, "agy-cli", msg),
                    Err(err) => emit_tray_toast(&app_h, false, "agy-cli", err),
                }
            });
        }
        "theme_system" | "theme_light" | "theme_dark" => {
            let m = id.trim_start_matches("theme_");
            sync_appearance_internal(app, m);
            let _ = app.emit("tray-appearance-changed", m);
        }
        "menubar_speed_toggle" => crate::menubar_speed::toggle_menubar_speed(app),
        "minimize_toggle" => {
            if let Some(state) = app.try_state::<TrayState>() {
                let next = !state.minimize_to_tray.load(Ordering::Relaxed);
                state.minimize_to_tray.store(next, Ordering::Relaxed);
                let _ = state.minimize_item.set_checked(next);
                let _ = app.emit("tray-minimize-changed", next);
            }
        }
        "autostart_toggle" => {
            let mgr = app.autolaunch();
            let cur = mgr.is_enabled().unwrap_or(false);
            if cur {
                let _ = mgr.disable();
            } else {
                let _ = mgr.enable();
                sync_macos_launch_agent_bundle_id();
            }
            let next = mgr.is_enabled().unwrap_or(!cur);
            if let Some(state) = app.try_state::<TrayState>() {
                let _ = state.autostart_item.set_checked(next);
            }
            let _ = app.emit("tray-autostart-changed", next);
        }
        "quit" => request_full_quit(app),
        _ => {}
    }
}
