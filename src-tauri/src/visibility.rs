//! Central visibility coordinator for the dock and topbar windows.
//!
//! Tracks user hide/show (tray), auto-hide (cursor near the bottom edge) and
//! fullscreen hiding, and applies the combined result without the sources
//! fighting each other.

use crate::config::Config;
use crate::win32;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub struct VisInner {
    pub user_hidden: bool,
    pub auto_hidden: bool,
    pub fullscreen_hidden: bool,
    pub locked: bool,
    pub auto_hide: bool,
    pub hide_in_fullscreen: bool,
    pub topbar_enabled: bool,
    pub dock_shown: bool,
    pub topbar_shown: bool,
    pub leave_since: Option<Instant>,
}

pub struct VisState(pub Mutex<VisInner>);

impl VisState {
    pub fn new(auto_hide: bool, hide_in_fullscreen: bool, topbar_enabled: bool) -> Self {
        Self(Mutex::new(VisInner {
            user_hidden: false,
            auto_hidden: false,
            fullscreen_hidden: false,
            locked: false,
            auto_hide,
            hide_in_fullscreen,
            topbar_enabled,
            dock_shown: true,
            topbar_shown: topbar_enabled,
            leave_since: None,
        }))
    }
}

fn apply(app: &AppHandle, inner: &mut VisInner) {
    let dock_visible = !inner.user_hidden && !inner.auto_hidden && !inner.fullscreen_hidden;
    let topbar_visible =
        inner.topbar_enabled && !inner.user_hidden && !inner.fullscreen_hidden;

    if dock_visible != inner.dock_shown {
        if let Some(window) = app.get_webview_window("dock") {
            if dock_visible {
                let _ = window.show();
                if let Some(h) = crate::dock_hwnd(&window) {
                    win32::ensure_topmost(h);
                }
            } else {
                let _ = window.hide();
            }
        }
        inner.dock_shown = dock_visible;
    }

    if topbar_visible != inner.topbar_shown {
        if let Some(window) = app.get_webview_window("topbar") {
            if topbar_visible {
                let _ = window.show();
                if let Some(h) = crate::dock_hwnd(&window) {
                    win32::ensure_topmost(h);
                }
            } else {
                let _ = window.hide();
            }
        }
        inner.topbar_shown = topbar_visible;
    }
}

/// Called from `update_settings` whenever the config changes.
pub fn set_options(app: &AppHandle, cfg: &Config) {
    let Some(st) = app.try_state::<VisState>() else {
        return;
    };
    let mut inner = st.0.lock().unwrap_or_else(|e| e.into_inner());
    let auto_hide = cfg.settings.auto_hide;
    let hide_fs = cfg.settings.hide_in_fullscreen;
    let topbar = cfg.settings.mode == "b";
    if !auto_hide {
        inner.auto_hidden = false;
        inner.leave_since = None;
    }
    if !hide_fs {
        inner.fullscreen_hidden = false;
    }
    inner.auto_hide = auto_hide;
    inner.hide_in_fullscreen = hide_fs;
    inner.topbar_enabled = topbar;
    apply(app, &mut inner);
}

/// Tray / single-instance hide or show of the dock (and topbar in mode B).
pub fn set_user_hidden(app: &AppHandle, hidden: bool) {
    let Some(st) = app.try_state::<VisState>() else {
        return;
    };
    let mut inner = st.0.lock().unwrap_or_else(|e| e.into_inner());
    inner.user_hidden = hidden;
    if !hidden {
        inner.auto_hidden = false;
        inner.leave_since = None;
    }
    apply(app, &mut inner);
}

/// Frontend interaction lock (panel open, dragging, preview, text input).
pub fn set_lock(app: &AppHandle, locked: bool) {
    let Some(st) = app.try_state::<VisState>() else {
        return;
    };
    let mut inner = st.0.lock().unwrap_or_else(|e| e.into_inner());
    inner.locked = locked;
    if locked {
        inner.auto_hidden = false;
        inner.leave_since = None;
    }
    apply(app, &mut inner);
}

pub fn set_topbar_enabled(app: &AppHandle, enabled: bool) {
    let Some(st) = app.try_state::<VisState>() else {
        return;
    };
    let mut inner = st.0.lock().unwrap_or_else(|e| e.into_inner());
    inner.topbar_enabled = enabled;
    apply(app, &mut inner);
}

fn dock_rect(app: &AppHandle) -> Option<(i32, i32, i32, i32)> {
    let window = app.get_webview_window("dock")?;
    let hwnd = crate::dock_hwnd(&window)?;
    win32::window_rect(hwnd)
}

/// Background monitor for auto-hide and fullscreen hiding.
pub fn spawn_monitor(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(70));
        let Some(st) = app.try_state::<VisState>() else {
            continue;
        };
        let (auto_hide, hide_fs, locked, user_hidden) = {
            let inner = st.0.lock().unwrap_or_else(|e| e.into_inner());
            (
                inner.auto_hide,
                inner.hide_in_fullscreen,
                inner.locked,
                inner.user_hidden,
            )
        };
        if !auto_hide && !hide_fs {
            let mut inner = st.0.lock().unwrap_or_else(|e| e.into_inner());
            let mut changed = false;
            if inner.auto_hidden {
                inner.auto_hidden = false;
                changed = true;
            }
            if inner.fullscreen_hidden {
                inner.fullscreen_hidden = false;
                changed = true;
            }
            inner.leave_since = None;
            if changed {
                apply(&app, &mut inner);
            }
            continue;
        }

        let fs_now = if hide_fs {
            win32::is_fullscreen_foreground()
        } else {
            false
        };

        let auto_trigger = if auto_hide && !user_hidden {
            if locked {
                Some(true)
            } else if let Some(rect) = dock_rect(&app) {
                let (cx, cy) = win32::cursor_position();
                let in_x = cx >= rect.0 && cx <= rect.2;
                let inside = in_x && cy >= rect.1 && cy <= rect.3;
                let near = in_x && cy >= rect.3 - 3 && cy <= rect.3 + 12;
                Some(inside || near)
            } else {
                None
            }
        } else {
            Some(true)
        };

        let mut inner = st.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        if inner.fullscreen_hidden != fs_now {
            inner.fullscreen_hidden = fs_now;
            changed = true;
        }
        if !inner.auto_hide || inner.user_hidden || inner.locked {
            if inner.auto_hidden {
                inner.auto_hidden = false;
                changed = true;
            }
            inner.leave_since = None;
        } else if let Some(trigger) = auto_trigger {
            if trigger {
                inner.leave_since = None;
                if inner.auto_hidden {
                    inner.auto_hidden = false;
                    changed = true;
                }
            } else if !inner.auto_hidden {
                let now = Instant::now();
                match inner.leave_since {
                    Some(t) if now.duration_since(t) >= Duration::from_millis(650) => {
                        inner.auto_hidden = true;
                        inner.leave_since = None;
                        changed = true;
                    }
                    Some(_) => {}
                    None => inner.leave_since = Some(now),
                }
            }
        }
        if changed {
            apply(&app, &mut inner);
        }
    });
}
