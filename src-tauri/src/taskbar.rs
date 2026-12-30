//! Safe takeover of the native Windows 11 taskbar.
//!
//! Merely calling ShowWindow(SW_HIDE) is not enough: Explorer keeps reserving the
//! work area for the taskbar. We therefore set the AppBar's ABS_AUTOHIDE bit to
//! release the work area, then hide every taskbar window. The original AppBar
//! state is journaled so that a crash, a logout, or simply turning the takeover
//! off restores the system to its previous state.

use crate::config::appdata_dir;
use crate::win32;
use serde::{Deserialize, Serialize};
use std::fs;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, APPBARDATA, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE,
};
use std::time::Duration;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetWindowRect, IsWindow, IsWindowVisible, SetWindowPos,
    ShowWindowAsync, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
};

const ABS_ALWAYSONTOP: u32 = 2;

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Journal {
    original_state: u32,
}

static ORIGINAL_STATE: Mutex<Option<u32>> = Mutex::new(None);
/// Serialises taskbar visibility changes. The tray mirror briefly shows the
/// native taskbar (behind the always-on-top dock) to capture fresh icons; the
/// background enforce tick must not hide it mid-capture.
static PRESENT_LOCK: Mutex<()> = Mutex::new(());
/// The dock window, registered once at startup. Used to keep the dock at the
/// screen edge while the taskbar is temporarily shown for a tray capture.
static DOCK_HWND: Mutex<Option<isize>> = Mutex::new(None);
/// Dock rect captured before showing the taskbar (hwnd, x, y, w, h).
static DOCK_PIN: Mutex<Option<(isize, i32, i32, i32, i32)>> = Mutex::new(None);

pub fn set_dock_hwnd(hwnd: i64) {
    *DOCK_HWND.lock().unwrap_or_else(|e| e.into_inner()) = Some(hwnd as isize);
}

fn dock_rect() -> Option<(isize, i32, i32, i32, i32)> {
    let hwnd = (*DOCK_HWND.lock().unwrap_or_else(|e| e.into_inner()))?;
    let mut r: RECT = unsafe { zeroed() };
    if unsafe { GetWindowRect(hwnd as HWND, &mut r) } == 0 {
        return None;
    }
    Some((hwnd, r.left, r.top, r.right - r.left, r.bottom - r.top))
}

fn apply_dock_pin() {
    let pin = *DOCK_PIN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((hwnd, x, y, w, h)) = pin {
        unsafe {
            SetWindowPos(hwnd as HWND, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
    }
}

/// Re-apply the dock position captured before the taskbar was shown. Windows
/// shifts bottom-docked windows up when the work area shrinks for the shown
/// taskbar; without this the dock visibly jumps while the taskbar is visible.
pub fn reassert_dock() {
    apply_dock_pin();
}

pub fn capture_taskbar<T>(takeover: bool, f: impl FnOnce() -> T) -> T {
    let _guard = PRESENT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tray = taskbar_hwnd();
    let was_hidden = !tray.is_null() && unsafe { IsWindowVisible(tray) == 0 };
    if takeover && was_hidden {
        // With ABS_AUTOHIDE set, the taskbar's XAML island stays collapsed even
        // if ShowWindow makes the frame visible, and UI Automation then exposes
        // no tray buttons. Clear the auto-hide bit for the capture, show the
        // taskbar, then restore both the window and the original AppBar state.
        let original = appbar_state();
        *DOCK_PIN.lock().unwrap_or_else(|e| e.into_inner()) = dock_rect();
        set_appbar_state(original & !ABS_AUTOHIDE);
        unsafe {
            ShowWindowAsync(tray, SW_SHOWNOACTIVATE);
        }
        // Keep re-pinning while the work area settles; Explorer moves the dock
        // up as soon as the taskbar reserves its space again.
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(30));
            apply_dock_pin();
        }
        let result = f();
        unsafe {
            ShowWindowAsync(tray, SW_HIDE);
        }
        std::thread::sleep(Duration::from_millis(35));
        set_appbar_state(original);
        apply_dock_pin();
        *DOCK_PIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return result;
    }
    f()
}

fn journal_path() -> PathBuf {
    appdata_dir().join("taskbar-takeover.json")
}

fn taskbar_hwnd() -> HWND {
    unsafe { FindWindowW(win32::wide("Shell_TrayWnd").as_ptr(), std::ptr::null()) }
}

pub fn appbar_state() -> u32 {
    unsafe {
        let mut data: APPBARDATA = zeroed();
        data.cbSize = size_of::<APPBARDATA>() as u32;
        data.hWnd = taskbar_hwnd();
        if data.hWnd.is_null() {
            return 0;
        }
        SHAppBarMessage(ABM_GETSTATE, &mut data) as u32
    }
}

fn set_appbar_state(state: u32) {
    unsafe {
        let mut data: APPBARDATA = zeroed();
        data.cbSize = size_of::<APPBARDATA>() as u32;
        data.hWnd = taskbar_hwnd();
        if data.hWnd.is_null() {
            return;
        }
        data.lParam = state as isize;
        SHAppBarMessage(ABM_SETSTATE, &mut data);
    }
}

struct CollectCtx {
    hwnds: Vec<HWND>,
}

unsafe extern "system" fn collect_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut CollectCtx);
    let cls = win32::window_class(hwnd);
    if cls == "Shell_TrayWnd" || cls == "Shell_SecondaryTrayWnd" {
        ctx.hwnds.push(hwnd);
    }
    1
}

fn taskbar_windows() -> Vec<HWND> {
    unsafe {
        let mut ctx = CollectCtx { hwnds: Vec::new() };
        EnumWindows(
            Some(collect_proc),
            &mut ctx as *mut CollectCtx as isize as LPARAM,
        );
        ctx.hwnds
    }
}

fn hide_taskbar_windows() {
    // Only the primary taskbar is taken over; secondary taskbars stay visible
    // so their notification areas remain usable on multi-monitor setups.
    let h = taskbar_hwnd();
    if !h.is_null() && unsafe { IsWindow(h) } != 0 {
        unsafe {
            ShowWindowAsync(h, SW_HIDE);
        }
    }
}

fn show_taskbar_windows() {
    for h in taskbar_windows() {
        unsafe {
            if IsWindow(h) != 0 {
                ShowWindowAsync(h, SW_SHOW);
            }
        }
    }
}

/// Start, search or the shell's own flyouts need Explorer's taskbar window to
/// finish their show animations; while one is in the foreground we must not
/// force-hide the taskbar.
pub fn system_menu_open() -> bool {
    let exe = win32::foreground_process_exe().unwrap_or_default().to_lowercase();
    let name = std::path::Path::new(&exe)
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        name.as_str(),
        "startmenuexperiencehost.exe"
            | "searchhost.exe"
            | "searchapp.exe"
            | "shellexperiencehost.exe"
            | "textinputhost.exe"
    )
}

fn write_journal(original_state: u32) {
    let entry = Journal { original_state };
    if let Ok(json) = serde_json::to_string_pretty(&entry) {
        let _ = fs::write(journal_path(), json);
    }
}

fn read_journal() -> Option<u32> {
    fs::read_to_string(journal_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Journal>(&s).ok())
        .map(|j| j.original_state)
}

fn remove_journal() {
    let _ = fs::remove_file(journal_path());
}

/// Hide the native taskbar and release its reserved work area.
pub fn enable_takeover() {
    let _present = PRESENT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut guard = ORIGINAL_STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let original = read_journal().unwrap_or_else(appbar_state);
        write_journal(original);
        *guard = Some(original);
    }
    set_appbar_state(appbar_state() | ABS_AUTOHIDE);
    hide_taskbar_windows();
}

/// Re-assert the takeover state. Called from a background tick; `wanted` is
/// evaluated again while holding the presentation lock so a concurrent
/// "restore native taskbar" can never be undone by a tick that read the old
/// setting just before it was cleared.
pub fn enforce_if<F: FnOnce() -> bool>(wanted: F) {
    let _present = PRESENT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !wanted() {
        return;
    }
    if system_menu_open() {
        return;
    }
    if appbar_state() & ABS_AUTOHIDE == 0 {
        set_appbar_state(appbar_state() | ABS_AUTOHIDE);
    }
    hide_taskbar_windows();
}

/// Restore the taskbar and the AppBar state that existed before takeover.
pub fn restore() {
    let _present = PRESENT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut guard = ORIGINAL_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let original = guard.take().or_else(read_journal);
    show_taskbar_windows();
    if let Some(state) = original {
        set_appbar_state(state);
        remove_journal();
    } else {
        let state = appbar_state();
        if state & ABS_AUTOHIDE != 0 {
            set_appbar_state(state & !ABS_AUTOHIDE);
        }
    }
}

/// Called once at startup, before the dock is shown.
pub fn recover_at_startup(takeover_wanted: bool) {
    match read_journal() {
        Some(original) if takeover_wanted => {
            let mut guard = ORIGINAL_STATE.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(original);
            set_appbar_state(original | ABS_AUTOHIDE);
            hide_taskbar_windows();
        }
        Some(_) => {
            // A previous process was killed while the taskbar was hidden, but
            // takeover is currently disabled: undo the leftover state.
            restore();
        }
        None if takeover_wanted => {
            enable_takeover();
        }
        None => {}
    }
}

/// Used by the `--restore-shell` command line switch, including from another process.
pub fn force_restore_shell() {
    let _present = PRESENT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original = read_journal().unwrap_or_else(|| {
        let s = appbar_state();
        if s & ABS_AUTOHIDE != 0 {
            ABS_ALWAYSONTOP
        } else {
            s
        }
    });
    show_taskbar_windows();
    set_appbar_state(original);
    remove_journal();
}
