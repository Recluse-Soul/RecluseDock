use crate::audio;
use crate::autostart;
use crate::bluetooth;
use crate::config::{self, Config, Entry};
use crate::notifications;
use crate::preview;
use crate::wifi;
use crate::search::{self, SearchCtl, SearchHit};
use crate::taskbar;
use crate::tray;
use crate::win32::{self, BatteryInfo, MonitorMetrics, WindowInfo};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State, WebviewWindow};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct AppState {
    pub config: Mutex<Config>,
    pub search: Arc<SearchCtl>,
    pub icons: Mutex<HashMap<String, Option<String>>>,
    pub previous_foreign: Mutex<Option<i64>>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        Self {
            config: Mutex::new(config),
            search: Arc::new(SearchCtl::default()),
            icons: Mutex::new(HashMap::new()),
            previous_foreign: Mutex::new(None),
        }
    }
}

#[derive(Serialize)]
pub struct ShellState {
    pub config: Config,
    pub windows: Vec<WindowInfo>,
    pub metrics: MonitorMetrics,
    pub battery: BatteryInfo,
    pub foreground: i64,
    pub autostart: bool,
    pub version: String,
}

fn hwnd_of(window: &WebviewWindow) -> Option<i64> {
    window.hwnd().ok().map(|h| h.0 as isize as i64)
}

fn emit_config(app: &AppHandle, cfg: &Config) {
    let _ = app.emit("config-changed", cfg.clone());
}

fn persist(app: &AppHandle, cfg: &Config) -> Result<(), String> {
    config::save(cfg)?;
    emit_config(app, cfg);
    Ok(())
}

#[tauri::command]
pub async fn get_shell_state(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<ShellState, String> {
    let cfg = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let hwnd = hwnd_of(&window).unwrap_or(0);
    let metrics = win32::primary_monitor_metrics(hwnd);
    Ok(ShellState {
        config: cfg,
        windows: win32::list_windows(),
        metrics,
        battery: win32::battery(),
        foreground: win32::foreground_hwnd(),
        autostart: autostart::enabled(),
        version: VERSION.to_string(),
    })
}

#[tauri::command]
pub async fn list_windows() -> Vec<WindowInfo> {
    win32::list_windows()
}

/// Show a live DWM thumbnail preview for the first running window of a pinned
/// application. The frontend passes the hovered dock item's centre so the
/// preview opens centred above (or below, in mode B) that item.
#[tauri::command]
pub async fn show_preview(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
    anchor_x: f64,
    scale: Option<f64>,
    item_left: f64,
    item_top: f64,
    item_right: f64,
    item_bottom: f64,
) -> Result<(), String> {
    let (enabled, exe) = {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let exe = cfg
            .pinned
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.exe.clone());
        (cfg.settings.hover_preview, exe)
    };
    if !enabled {
        return Ok(());
    }
    let Some(exe) = exe else {
        return Ok(());
    };
    let exe = exe.to_lowercase();
    let wins = win32::list_windows();
    let Some(win) = wins
        .iter()
        .find(|w| !w.minimized && w.exe.to_lowercase() == exe)
    else {
        preview::hide();
        return Ok(());
    };
    let dock = hwnd_of(&window).ok_or("无法获取窗口句柄")?;
    preview::show(
        dock,
        win.hwnd,
        &win.title,
        anchor_x,
        scale.unwrap_or(1.0),
        (item_left, item_top, item_right, item_bottom),
    )
}

#[tauri::command]
pub async fn hide_preview() {
    preview::hide();
}

#[tauri::command]
pub async fn get_tray_icons(
    state: State<'_, AppState>,
    probe_hidden: Option<bool>,
) -> Result<tray::TraySnapshot, String> {
    let takeover = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings
        .take_over_taskbar;
    let probe = probe_hidden.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || tray::snapshot(probe, takeover))
        .await
        .map_err(|e| format!("托盘镜像刷新失败: {e}"))?
}

#[tauri::command]
pub async fn click_tray_icon(
    state: State<'_, AppState>,
    id: String,
    button: Option<String>,
) -> Result<(), String> {
    let takeover = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings
        .take_over_taskbar;
    let button = button.unwrap_or_else(|| "left".to_string());
    tauri::async_runtime::spawn_blocking(move || tray::click(&id, &button, takeover))
        .await
        .map_err(|e| format!("托盘图标点击失败: {e}"))?
}

#[tauri::command]
pub async fn set_surface(
    window: WebviewWindow,
    state: State<'_, AppState>,
    width: f64,
    height: f64,
    anchor: String,
    scale: Option<f64>,
) -> Result<MonitorMetrics, String> {
    let hwnd = hwnd_of(&window).ok_or("无法获取窗口句柄")?;
    // Tauri/WebView2 use the window scale factor for all CSS -> physical conversions.
    // GetDpiForWindow can disagree with it on custom display scaling, which would
    // make the dock a few pixels too short, so use the window's own factor here.
    // The WebView2 CSS pixel ratio (window.devicePixelRatio) is the authoritative
    // CSS -> physical factor. On machines whose display scale is reported by
    // WebView2 but not by Tao's scale_factor, relying on the latter makes the
    // dock a few pixels too short. The frontend passes its devicePixelRatio.
    let scale = scale
        .filter(|s| s.is_finite() && *s >= 0.5 && *s <= 8.0)
        .unwrap_or_else(|| window.scale_factor().unwrap_or(1.0))
        .clamp(0.5, 8.0);
    let takeover = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings
        .take_over_taskbar;
    let m = win32::primary_monitor_metrics(hwnd);
    let mon_logical_w = (m.right - m.left) as f64 / scale;
    let width = width.clamp(200.0, mon_logical_w.max(200.0));
    let width = width.min(mon_logical_w);
    let height = height.clamp(24.0, 2000.0);
    let w_px = (width * scale).round().max(1.0) as i32;
    let h_px = (height * scale).round().max(1.0) as i32;
    let x = m.left + (((mon_logical_w - width) / 2.0) * scale).round() as i32;
    let y = if anchor == "top" {
        m.top
    } else if takeover {
        m.bottom - h_px
    } else {
        m.work_bottom - h_px
    };
    let _ = window.set_size(tauri::PhysicalSize::new(w_px as u32, h_px as u32));
    let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    win32::ensure_topmost(hwnd);
    Ok(m)
}

#[tauri::command]
pub async fn begin_interaction(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let hwnd = hwnd_of(&window).ok_or("无法获取窗口句柄")?;
    let fg = win32::foreground_hwnd();
    if fg != hwnd && fg != 0 {
        *state
            .previous_foreign
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(fg);
    }
    win32::set_no_activate(hwnd, false);
    win32::ensure_topmost(hwnd);
    Ok(())
}

#[tauri::command]
pub async fn end_interaction(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let hwnd = hwnd_of(&window).ok_or("无法获取窗口句柄")?;
    win32::set_no_activate(hwnd, true);
    let previous = state
        .previous_foreign
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    // Only hand focus back while we still own it; never steal focus from a newly
    // launched app or a window the user just clicked.
    if win32::is_foreground(hwnd) {
        if let Some(prev) = previous {
            if prev != hwnd && win32::is_window(prev) {
                win32::activate(prev);
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn open_start() -> Result<(), String> {
    win32::open_start_menu();
    Ok(())
}

#[tauri::command]
pub async fn get_icon(state: State<'_, AppState>, path: String) -> Result<Option<String>, String> {
    {
        let cache = state.icons.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.get(&path) {
            return Ok(hit.clone());
        }
    }
    let icon = win32::icon_data_url(&path);
    state
        .icons
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path, icon.clone());
    Ok(icon)
}

#[tauri::command]
pub async fn search_apps(query: String) -> Vec<SearchHit> {
    search::search_apps(&query, 30)
}

#[tauri::command]
pub async fn start_file_search(
    app: AppHandle,
    state: State<'_, AppState>,
    query: String,
    request_id: u64,
) -> Result<u64, String> {
    let (enabled, content, roots) = {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        (
            cfg.settings.search_files,
            cfg.settings.search_content,
            cfg.settings.search_roots.clone(),
        )
    };
    let id = request_id.max(1);
    state.search.set_current(id);
    if !enabled || query.trim().is_empty() {
        return Ok(id);
    }
    let ctl = Arc::clone(&state.search);
    search::spawn_file_search(app, ctl, id, query, content, roots);
    Ok(id)
}

#[tauri::command]
pub async fn cancel_search(state: State<'_, AppState>) -> Result<(), String> {
    state.search.cancel_all();
    Ok(())
}

#[tauri::command]
pub async fn open_result(path: String, reveal: Option<bool>) -> Result<(), String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("路径为空".into());
    }
    if path.to_lowercase().starts_with("shell:appsfolder\\") {
        return win32::open_apps_folder(&path);
    }
    if reveal.unwrap_or(false) {
        win32::reveal_path(&path);
        return Ok(());
    }
    if !Path::new(&path).exists() {
        return Err(format!("路径不存在：{path}"));
    }
    win32::open_path(&path, None, false)
}

#[tauri::command]
pub async fn open_uri(uri: String) -> Result<(), String> {
    if !uri.starts_with("ms-settings:") && !uri.starts_with("https://") && !uri.starts_with("http://") {
        return Err("不支持的地址".into());
    }
    win32::open_path(&uri, None, false)
}

#[tauri::command]
pub async fn reveal_path(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err(format!("路径不存在：{path}"));
    }
    win32::reveal_path(&path);
    Ok(())
}

fn add_entries_to_list(list: &mut Vec<Entry>, paths: &[String]) -> Result<usize, String> {
    let mut added = 0;
    for raw in paths {
        let path = raw.trim().trim_matches('"');
        if path.is_empty() {
            continue;
        }
        let p = Path::new(path);
        if !p.exists() {
            return Err(format!("路径不存在：{path}"));
        }
        if list.iter().any(|e| e.path.eq_ignore_ascii_case(path)) {
            continue;
        }
        let kind = config::kind_for_path(path);
        let exe = if kind == "app" {
            let ext = p
                .extension()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if ext == "exe" {
                Some(path.to_string())
            } else if ext == "lnk" {
                win32::resolve_shortcut(path)
                    .filter(|t| t.to_lowercase().ends_with(".exe"))
            } else {
                None
            }
        } else {
            None
        };
        list.push(config::make_entry(path, exe));
        added += 1;
    }
    Ok(added)
}

#[tauri::command]
pub async fn add_paths(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    paths: Vec<String>,
) -> Result<Config, String> {
    let cfg = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let list = if target == "pinned" {
            &mut cfg.pinned
        } else {
            &mut cfg.drawer
        };
        add_entries_to_list(list, &paths)?;
        config::normalize(&mut cfg);
        cfg.clone()
    };
    persist(&app, &cfg)?;
    Ok(cfg)
}

#[tauri::command]
pub async fn pick_paths(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    kind: String,
) -> Result<Option<Config>, String> {
    let picked: Option<Vec<std::path::PathBuf>> = if kind == "folder" {
        rfd::FileDialog::new().pick_folders()
    } else {
        rfd::FileDialog::new().pick_files()
    };
    let Some(paths) = picked else {
        return Ok(None);
    };
    let paths: Vec<String> = paths
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    let cfg = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let list = if target == "pinned" {
            &mut cfg.pinned
        } else {
            &mut cfg.drawer
        };
        add_entries_to_list(list, &paths)?;
        config::normalize(&mut cfg);
        cfg.clone()
    };
    persist(&app, &cfg)?;
    Ok(Some(cfg))
}

/// Pick a single directory for the file-content search scope.
#[tauri::command]
pub async fn pick_folder() -> Result<Option<String>, String> {
    Ok(rfd::FileDialog::new()
        .pick_folder()
        .map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
pub async fn remove_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    id: String,
) -> Result<Config, String> {
    let cfg = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let list = if target == "pinned" {
            &mut cfg.pinned
        } else {
            &mut cfg.drawer
        };
        list.retain(|e| e.id != id);
        cfg.clone()
    };
    persist(&app, &cfg)?;
    Ok(cfg)
}

#[tauri::command]
pub async fn pin_from_drawer(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Config, String> {
    let cfg = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = cfg.drawer.iter().find(|e| e.id == id).cloned() {
            if !cfg
                .pinned
                .iter()
                .any(|e| e.path.eq_ignore_ascii_case(&found.path))
            {
                cfg.pinned.push(found);
            }
        }
        config::normalize(&mut cfg);
        cfg.clone()
    };
    persist(&app, &cfg)?;
    Ok(cfg)
}

#[tauri::command]
pub async fn pin_search_app(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    path: String,
) -> Result<Config, String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("路径为空".into());
    }
    let shell_app = is_shell_app_path(&path);
    if !shell_app && !Path::new(&path).exists() {
        return Err(format!("路径不存在：{path}"));
    }
    let cfg = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        if !cfg.pinned.iter().any(|e| e.path.eq_ignore_ascii_case(&path)) {
            let exe = if shell_app {
                None
            } else {
                let p = Path::new(&path);
                let ext = p
                    .extension()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if ext == "exe" {
                    Some(path.clone())
                } else if ext == "lnk" {
                    win32::resolve_shortcut(&path)
                        .filter(|t| t.to_lowercase().ends_with(".exe"))
                } else {
                    None
                }
            };
            let mut entry = config::make_entry(&path, exe);
            let clean_name = name.trim();
            if !clean_name.is_empty() {
                entry.name = clean_name.to_string();
            }
            entry.kind = "app".into();
            cfg.pinned.push(entry);
        }
        config::normalize(&mut cfg);
        cfg.clone()
    };
    persist(&app, &cfg)?;
    Ok(cfg)
}

#[tauri::command]
pub async fn reorder_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    ids: Vec<String>,
) -> Result<Config, String> {
    let cfg = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let list = if target == "pinned" {
            &mut cfg.pinned
        } else {
            &mut cfg.drawer
        };
        let mut ordered: Vec<Entry> = Vec::new();
        for id in &ids {
            if let Some(e) = list.iter().find(|e| &e.id == id).cloned() {
                ordered.push(e);
            }
        }
        for e in list.iter() {
            if !ordered.iter().any(|o| o.id == e.id) {
                ordered.push(e.clone());
            }
        }
        *list = ordered;
        cfg.clone()
    };
    persist(&app, &cfg)?;
    Ok(cfg)
}

fn is_shell_app_path(path: &str) -> bool {
    path.trim().to_lowercase().starts_with("shell:appsfolder\\")
}

fn entry_aumid(path: &str) -> Option<String> {
    let trimmed = path.trim();
    if !is_shell_app_path(trimmed) {
        return None;
    }
    let rest = trimmed["shell:AppsFolder\\".len()..].trim();
    if rest.is_empty() {
        None
    } else {
        Some(rest.to_string())
    }
}

fn click_entry_inner(entry: &Entry) -> (String, String) {
    if is_shell_app_path(&entry.path) {
        if let Some(aumid) = entry_aumid(&entry.path) {
            let wins = win32::list_windows();
            let related: Vec<&WindowInfo> = wins
                .iter()
                .filter(|w| {
                    w.aumid
                        .as_deref()
                        .map(|a| a.eq_ignore_ascii_case(&aumid))
                        .unwrap_or(false)
                })
                .collect();
            if let Some(fg) = related.iter().find(|w| w.foreground) {
                win32::minimize(fg.hwnd);
                return ("minimized".into(), String::new());
            }
            if let Some(w) = related.iter().find(|w| !w.minimized) {
                win32::activate(w.hwnd);
                return ("activated".into(), String::new());
            }
            if let Some(w) = related.first() {
                win32::activate(w.hwnd);
                return ("activated".into(), String::new());
            }
        }
        return match win32::open_apps_folder(&entry.path) {
            Ok(()) => ("launched".into(), String::new()),
            Err(e) => ("failed".into(), e),
        };
    }
    if entry.kind == "app" {
        if let Some(exe) = entry.exe.as_deref() {
            let wins = win32::list_windows();
            let related: Vec<&WindowInfo> = wins
                .iter()
                .filter(|w| w.exe.eq_ignore_ascii_case(exe))
                .collect();
            if let Some(fg) = related.iter().find(|w| w.foreground) {
                win32::minimize(fg.hwnd);
                return ("minimized".into(), String::new());
            }
            if let Some(w) = related.iter().find(|w| !w.minimized) {
                win32::activate(w.hwnd);
                return ("activated".into(), String::new());
            }
            if let Some(w) = related.first() {
                win32::activate(w.hwnd);
                return ("activated".into(), String::new());
            }
        }
    }
    match win32::open_path(&entry.path, None, false) {
        Ok(()) => ("launched".into(), String::new()),
        Err(e) => ("failed".into(), e),
    }
}

#[derive(Serialize)]
pub struct ClickResult {
    pub action: String,
    pub message: String,
}

#[tauri::command]
pub async fn click_entry(
    state: State<'_, AppState>,
    target: String,
    id: String,
) -> Result<ClickResult, String> {
    let entry = {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let list = if target == "pinned" {
            &cfg.pinned
        } else {
            &cfg.drawer
        };
        list.iter().find(|e| e.id == id).cloned()
    }
    .ok_or("入口不存在")?;
    if !is_shell_app_path(&entry.path) && !Path::new(&entry.path).exists() {
        return Ok(ClickResult {
            action: "missing".into(),
            message: format!("路径不存在：{}", entry.path),
        });
    }
    let (action, message) = click_entry_inner(&entry);
    Ok(ClickResult { action, message })
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: serde_json::Value,
) -> Result<Config, String> {
    let (cfg, prev_take, new_take) = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let prev_take = cfg.settings.take_over_taskbar;
        let mut base = serde_json::to_value(&cfg.settings).map_err(|e| e.to_string())?;
        if let (Some(dst), Some(src)) = (base.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        let settings: config::Settings =
            serde_json::from_value(base).map_err(|e| format!("设置无效: {e}"))?;
        cfg.settings = settings;
        config::normalize(&mut cfg);
        let new_take = cfg.settings.take_over_taskbar;
        (cfg.clone(), prev_take, new_take)
    };
    if new_take != prev_take {
        if new_take {
            taskbar::enable_takeover();
        } else {
            taskbar::restore();
        }
    }
    persist(&app, &cfg)?;
    crate::visibility::set_options(&app, &cfg);
    Ok(cfg)
}

#[tauri::command]
pub fn set_dock_lock(app: AppHandle, locked: bool) {
    crate::visibility::set_lock(&app, locked);
}

#[tauri::command]
pub async fn get_notifications(
    request_access: Option<bool>,
) -> Result<notifications::NotificationSnapshot, String> {
    let ask = request_access.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || notifications::snapshot(ask))
        .await
        .map_err(|e| format!("读取通知失败: {e}"))
}

#[tauri::command]
pub async fn clear_notifications() -> Result<notifications::NotificationSnapshot, String> {
    tauri::async_runtime::spawn_blocking(notifications::clear)
        .await
        .map_err(|e| format!("清空通知失败: {e}"))?
}

#[tauri::command]
pub async fn activate_notification(app_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || notifications::activate(&app_id))
        .await
        .map_err(|e| format!("打开通知来源应用失败: {e}"))?
}

#[tauri::command]
pub async fn get_audio_state() -> Result<audio::AudioState, String> {
    tauri::async_runtime::spawn_blocking(audio::state)
        .await
        .map_err(|e| format!("读取音频状态失败: {e}"))?
}

#[tauri::command]
pub async fn set_volume(volume: f32) -> Result<audio::AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || audio::set_volume(volume))
        .await
        .map_err(|e| format!("设置音量失败: {e}"))?
}

#[tauri::command]
pub async fn set_muted(muted: bool) -> Result<audio::AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || audio::set_muted(muted))
        .await
        .map_err(|e| format!("切换静音失败: {e}"))?
}

#[tauri::command]
pub async fn set_input_muted(muted: bool) -> Result<audio::AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || audio::set_input_muted(muted))
        .await
        .map_err(|e| format!("切换麦克风静音失败: {e}"))?
}

#[tauri::command]
pub async fn set_default_audio_device(
    id: String,
    direction: String,
) -> Result<audio::AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || audio::set_default_device(&id, &direction))
        .await
        .map_err(|e| format!("切换音频设备失败: {e}"))?
}

#[tauri::command]
pub async fn get_wifi_state() -> Result<wifi::WifiState, String> {
    tauri::async_runtime::spawn_blocking(wifi::state)
        .await
        .map_err(|e| format!("读取 Wi-Fi 状态失败: {e}"))
}

#[tauri::command]
pub async fn scan_wifi() -> Result<wifi::WifiState, String> {
    tauri::async_runtime::spawn_blocking(wifi::scan)
        .await
        .map_err(|e| format!("扫描 Wi-Fi 失败: {e}"))?
}

#[tauri::command]
pub async fn connect_wifi(
    ssid: String,
    password: Option<String>,
) -> Result<wifi::WifiState, String> {
    tauri::async_runtime::spawn_blocking(move || wifi::connect(&ssid, password.as_deref()))
        .await
        .map_err(|e| format!("连接 Wi-Fi 失败: {e}"))?
}

#[tauri::command]
pub async fn disconnect_wifi() -> Result<wifi::WifiState, String> {
    tauri::async_runtime::spawn_blocking(wifi::disconnect)
        .await
        .map_err(|e| format!("断开 Wi-Fi 失败: {e}"))?
}

#[tauri::command]
pub async fn get_bluetooth_state() -> Result<bluetooth::BluetoothState, String> {
    tauri::async_runtime::spawn_blocking(bluetooth::state)
        .await
        .map_err(|e| format!("读取蓝牙状态失败: {e}"))
}

#[tauri::command]
pub async fn set_bluetooth_enabled(enabled: bool) -> Result<bluetooth::BluetoothState, String> {
    tauri::async_runtime::spawn_blocking(move || bluetooth::set_enabled(enabled))
        .await
        .map_err(|e| format!("切换蓝牙失败: {e}"))?
}

#[tauri::command]
pub async fn set_autostart(enabled: bool) -> Result<bool, String> {
    autostart::set(enabled)?;
    Ok(autostart::enabled())
}

#[tauri::command]
pub async fn restore_native_taskbar(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Config, String> {
    let cfg = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.settings.take_over_taskbar = false;
        cfg.clone()
    };
    persist(&app, &cfg)?;
    taskbar::restore();
    Ok(cfg)
}

#[tauri::command]
pub async fn quit_app(app: AppHandle) -> Result<(), String> {
    preview::hide_force();
    taskbar::restore();
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn close_window_by_hwnd(hwnd: i64) -> Result<(), String> {
    if win32::is_window(hwnd) {
        win32::close_window(hwnd);
    }
    Ok(())
}

#[tauri::command]
pub async fn activate_window_by_hwnd(hwnd: i64) -> Result<(), String> {
    if win32::is_window(hwnd) {
        win32::activate(hwnd);
    }
    Ok(())
}
