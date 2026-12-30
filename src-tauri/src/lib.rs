mod audio;
mod autostart;
mod bluetooth;
mod commands;
mod config;
mod notifications;
mod preview;
mod search;
mod taskbar;
mod tray;
mod wifi;
mod win32;

use commands::AppState;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent};

fn dock_hwnd(window: &tauri::WebviewWindow) -> Option<i64> {
    window.hwnd().ok().map(|h| h.0 as isize as i64)
}

fn show_dock(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("dock") {
        let _ = window.show();
        if let Some(h) = dock_hwnd(&window) {
            win32::ensure_topmost(h);
        }
    }
}

fn current_mode(app: &AppHandle) -> String {
    app.try_state::<AppState>()
        .map(|s| {
            s.config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .settings
                .mode
                .clone()
        })
        .unwrap_or_else(|| "a".to_string())
}

/// Show or hide the mode-B top status bar window.
pub fn set_topbar_visible(app: &AppHandle, visible: bool) {
    if let Some(window) = app.get_webview_window("topbar") {
        if visible {
            let _ = window.show();
            if let Some(h) = dock_hwnd(&window) {
                win32::ensure_topmost(h);
            }
        } else {
            let _ = window.hide();
        }
    }
}

fn show_surfaces(app: &AppHandle) {
    show_dock(app);
    if current_mode(app) == "b" {
        set_topbar_visible(app, true);
    }
}

fn toggle_surfaces(app: &AppHandle) {
    let Some(window) = app.get_webview_window("dock") else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false);
    if visible {
        let _ = window.hide();
        set_topbar_visible(app, false);
    } else {
        show_surfaces(app);
    }
}

/// Initial geometry for the bottom dock window (kept at the bottom in both
/// mode A and mode B).
fn initial_layout(window: &tauri::WebviewWindow, cfg: &config::Config) {
    let Some(h) = dock_hwnd(window) else {
        return;
    };
    let m = win32::primary_monitor_metrics(h);
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let mon_logical_w = (m.right - m.left) as f64 / scale;
    let width_logical = if cfg.settings.bar_form == "capsule" {
        760.0
    } else {
        mon_logical_w
    };
    let height_logical = 68.0;
    let w_px = (width_logical * scale).round().max(1.0) as i32;
    let h_px = (height_logical * scale).round().max(1.0) as i32;
    let x = m.left + (((mon_logical_w - width_logical) / 2.0) * scale).round() as i32;
    let y = if cfg.settings.take_over_taskbar {
        m.bottom - h_px
    } else {
        m.work_bottom - h_px
    };
    let _ = window.set_size(tauri::PhysicalSize::new(w_px as u32, h_px as u32));
    let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    win32::set_window_rect(h, x, y, w_px, h_px, true);
}

/// Initial geometry for the mode-B top status bar (full width, pinned to the
/// top edge of the primary monitor).
fn initial_topbar_layout(window: &tauri::WebviewWindow) {
    let Some(h) = dock_hwnd(window) else {
        return;
    };
    let m = win32::primary_monitor_metrics(h);
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let mon_logical_w = (m.right - m.left) as f64 / scale;
    let height_logical = 44.0;
    let w_px = (mon_logical_w * scale).round().max(1.0) as i32;
    let h_px = (height_logical * scale).round().max(1.0) as i32;
    let _ = window.set_size(tauri::PhysicalSize::new(w_px as u32, h_px as u32));
    let _ = window.set_position(tauri::PhysicalPosition::new(m.left, m.top));
    win32::set_window_rect(h, m.left, m.top, w_px, h_px, true);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if std::env::args().any(|a| a == "--restore-shell") {
        taskbar::force_restore_shell();
        return;
    }

    let initial_config = config::load();
    taskbar::recover_at_startup(initial_config.settings.take_over_taskbar);
    std::thread::spawn(search::warm_app_index);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_surfaces(app);
        }))
        .manage(AppState::new(initial_config))
        .setup(|app| {
            let window = app
                .get_webview_window("dock")
                .ok_or("dock window is missing from tauri.conf.json")?;
            if let Some(h) = dock_hwnd(&window) {
                win32::set_no_activate(h, true);
                taskbar::set_dock_hwnd(h);
            }
            let cfg = app.state::<AppState>().config.lock().unwrap().clone();
            initial_layout(&window, &cfg);
            window.show()?;

            if let Some(topbar) = app.get_webview_window("topbar") {
                if let Some(h) = dock_hwnd(&topbar) {
                    win32::set_no_activate(h, true);
                }
                initial_topbar_layout(&topbar);
                if cfg.settings.mode == "b" {
                    let _ = topbar.show();
                    if let Some(h) = dock_hwnd(&topbar) {
                        win32::ensure_topmost(h);
                    }
                }
            }

            setup_tray(app)?;

            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(800));
                taskbar::enforce_if(|| {
                    handle
                        .try_state::<AppState>()
                        .map(|s| {
                            s.config
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .settings
                                .take_over_taskbar
                        })
                        .unwrap_or(false)
                });
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_shell_state,
            commands::list_windows,
            commands::show_preview,
            commands::hide_preview,
            commands::get_tray_icons,
            commands::click_tray_icon,
            commands::set_surface,
            commands::begin_interaction,
            commands::end_interaction,
            commands::open_start,
            commands::get_icon,
            commands::search_apps,
            commands::start_file_search,
            commands::cancel_search,
            commands::open_result,
            commands::open_uri,
            commands::reveal_path,
            commands::add_paths,
            commands::pick_paths,
            commands::pick_folder,
            commands::remove_entry,
            commands::pin_from_drawer,
            commands::reorder_entries,
            commands::click_entry,
            commands::update_settings,
            commands::get_notifications,
            commands::clear_notifications,
            commands::activate_notification,
            commands::get_audio_state,
            commands::set_volume,
            commands::set_muted,
            commands::set_input_muted,
            commands::set_default_audio_device,
            commands::get_wifi_state,
            commands::scan_wifi,
            commands::connect_wifi,
            commands::disconnect_wifi,
            commands::get_bluetooth_state,
            commands::set_bluetooth_enabled,
            commands::set_autostart,
            commands::restore_native_taskbar,
            commands::quit_app,
            commands::close_window_by_hwnd,
            commands::activate_window_by_hwnd,
        ])
        .build(tauri::generate_context!())
        .expect("error while building RecluseDock");

    app.run(|_app_handle, event| match event {
        RunEvent::ExitRequested { .. } | RunEvent::Exit => {
            preview::hide_force();
            taskbar::restore();
        }
        _ => {}
    });
}

fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "显示 / 隐藏 Dock", true, None::<&str>)?;
    let search = MenuItem::with_id(app, "search", "搜索", true, None::<&str>)?;
    let drawer = MenuItem::with_id(app, "drawer", "应用抽屉", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)?;
    let restore = MenuItem::with_id(app, "restore", "恢复 Windows 任务栏", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 RecluseDock", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &toggle, &search, &drawer, &settings, &sep1, &restore, &sep2, &quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("reclusedock")
        .tooltip("RecluseDock")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => {
                toggle_surfaces(app);
            }
            "search" => {
                show_surfaces(app);
                let _ = app.emit("tray-action", "search");
            }
            "drawer" => {
                show_surfaces(app);
                let _ = app.emit("tray-action", "drawer");
            }
            "settings" => {
                show_surfaces(app);
                let _ = app.emit("tray-action", "settings");
            }
            "restore" => {
                taskbar::restore();
                let _ = app.emit("tray-action", "restore-taskbar");
            }
            "quit" => {
                taskbar::restore();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                toggle_surfaces(app);
            }
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}
