//! Native DWM live-preview host.
//!
//! The dock itself is a WebView and cannot display DWM thumbnails. This module
//! creates one small borderless, non-activating top-level window on its own
//! thread and registers the hovered application window as a DWM thumbnail on
//! it. DWM then composites the real live window content into the host.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW,
    EndPaint, FillRect, InvalidateRect, SelectObject, SetBkMode, SetTextColor,
    SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HGDIOBJ, OUT_DEFAULT_PRECIS,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW,
    GetWindowRect, IsChild, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassExW, SetTimer,
    SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint, CS_HREDRAW, CS_VREDRAW,
    HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_DESTROY, WM_LBUTTONUP, WM_PAINT, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::win32;

const CLASS_NAME: &str = "RecluseDockPreviewHost";
const TIMER_ID: usize = 1;
const PREVIEW_W: f64 = 360.0;
const PREVIEW_H: f64 = 250.0;
const PAD: f64 = 8.0;
const HEADER_H: f64 = 40.0;
const HIDE_GRACE: Duration = Duration::from_millis(420);

struct PreviewCtl {
    host: isize,
    source: i64,
    thumb: isize,
    title: String,
    scale: f64,
    outside_since: Option<Instant>,
    /// Screen-space rectangle of the hovered dock item. The preview stays alive
    /// as long as the cursor is on that item or over the preview itself.
    hover_rect: RECT,
}

impl Default for PreviewCtl {
    fn default() -> Self {
        Self {
            host: 0,
            source: 0,
            thumb: 0,
            title: String::new(),
            scale: 1.0,
            outside_since: None,
            hover_rect: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
        }
    }
}

static PREVIEW: OnceLock<Mutex<PreviewCtl>> = OnceLock::new();

fn ctl() -> &'static Mutex<PreviewCtl> {
    PREVIEW.get_or_init(|| Mutex::new(PreviewCtl::default()))
}

fn lock_ctl() -> std::sync::MutexGuard<'static, PreviewCtl> {
    ctl().lock().unwrap_or_else(|e| e.into_inner())
}

/// Window-procedure handlers must never block on the state lock. The command
/// thread holds it while calling SetWindowPos/ShowWindow, and those calls can
/// synchronously dispatch messages (WM_PAINT/WM_DESTROY) to the host thread.
/// Blocking there would deadlock the two threads, so WndProc uses try_lock.
fn try_lock_ctl() -> Option<std::sync::MutexGuard<'static, PreviewCtl>> {
    ctl().try_lock().ok()
}

fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    (r & 0xff) | ((g & 0xff) << 8) | ((b & 0xff) << 16)
}

/// Spawn the dedicated preview window thread. The window is created hidden;
/// its HWND is returned once the host thread has entered its message loop.
fn spawn_host() -> Result<isize, String> {
    let (tx, rx) = mpsc::channel::<Result<isize, String>>();
    std::thread::Builder::new()
        .name("recluse-preview".into())
        .spawn(move || unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = win32::wide(CLASS_NAME);
            let window_name = win32::wide("RecluseDock 实时预览");
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            // A zero atom is only fatal if the class could not be registered;
            // it can legitimately already exist after a dev hot-reload.
            let _ = RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                window_name.as_ptr(),
                WS_POPUP,
                0,
                0,
                PREVIEW_W as i32,
                PREVIEW_H as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                let _ = tx.send(Err("无法创建实时预览窗口".to_string()));
                return;
            }
            let _ = tx.send(Ok(hwnd as isize));
            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .map_err(|e| format!("无法启动实时预览线程: {e}"))?;
    match rx.recv_timeout(Duration::from_secs(4)) {
        Ok(Ok(h)) => Ok(h),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("实时预览窗口初始化超时".into()),
    }
}

fn ensure_host(ctl: &mut PreviewCtl) -> Result<isize, String> {
    if ctl.host != 0 {
        return Ok(ctl.host);
    }
    let host = spawn_host()?;
    ctl.host = host;
    Ok(host)
}

/// Unregister the thumbnail and hide the host. Caller must hold the lock.
unsafe fn hide_locked(ctl: &mut PreviewCtl) {
    if ctl.host == 0 {
        return;
    }
    let host = ctl.host as HWND;
    if ctl.thumb != 0 {
        DwmUnregisterThumbnail(ctl.thumb);
        ctl.thumb = 0;
    }
    ctl.source = 0;
    ctl.outside_since = None;
    KillTimer(host, TIMER_ID);
    ShowWindow(host, SW_HIDE);
}

/// Show (or update) the live preview of `source_hwnd` above the dock.
///
/// `anchor_x` is the horizontal centre of the hovered dock item in CSS pixels
/// relative to the dock window; `scale` is the WebView's devicePixelRatio.
pub fn show(
    dock_hwnd: i64,
    source_hwnd: i64,
    title: &str,
    anchor_x: f64,
    scale: f64,
    item_rect: (f64, f64, f64, f64),
) -> Result<(), String> {
    if source_hwnd == 0 || !win32::is_window(source_hwnd) {
        return Err("要预览的窗口已不存在".into());
    }
    let scale = if scale.is_finite() {
        scale.clamp(0.5, 8.0)
    } else {
        1.0
    };
    let anchor_x = if anchor_x.is_finite() {
        anchor_x.clamp(-10000.0, 100000.0)
    } else {
        0.0
    };
    let mut ctl = lock_ctl();
    let host = ensure_host(&mut ctl)?;
    unsafe {
        let host_hwnd = host as HWND;
        // Always re-register on show: it is cheap, and the old source may have
        // been destroyed while the preview was hidden.
        if ctl.thumb != 0 {
            DwmUnregisterThumbnail(ctl.thumb);
            ctl.thumb = 0;
        }
        let mut thumb: isize = 0;
        let hr = DwmRegisterThumbnail(host_hwnd, source_hwnd as HWND, &mut thumb);
        if hr < 0 {
            return Err(format!("DWM 无法创建实时预览 (0x{:08X})", hr as u32));
        }
        ctl.thumb = thumb;
        ctl.source = source_hwnd;
        ctl.title = if title.trim().is_empty() {
            "窗口预览".to_string()
        } else {
            title.to_string()
        };
        ctl.scale = scale;
        ctl.outside_since = None;

        let mut dock_rect: RECT = zeroed();
        if GetWindowRect(dock_hwnd as HWND, &mut dock_rect) == 0 {
            hide_locked(&mut ctl);
            return Err("无法读取 Dock 窗口位置".into());
        }
        let margin_item = (3.0 * scale).ceil();
        ctl.hover_rect = RECT {
            left: dock_rect.left + (item_rect.0 * scale).round() as i32 - margin_item as i32,
            top: dock_rect.top + (item_rect.1 * scale).round() as i32 - margin_item as i32,
            right: dock_rect.left + (item_rect.2 * scale).round() as i32 + margin_item as i32,
            bottom: dock_rect.top + (item_rect.3 * scale).round() as i32 + margin_item as i32,
        };
        let m = win32::primary_monitor_metrics(dock_hwnd);
        let w_px = (PREVIEW_W * scale).round().max(160.0) as i32;
        let h_px = (PREVIEW_H * scale).round().max(120.0) as i32;
        let gap = (10.0 * scale).round() as i32;
        let margin = (8.0 * scale).round() as i32;
        let desired_x = dock_rect.left + (anchor_x * scale).round() as i32 - w_px / 2;
        let min_x = m.left + margin;
        let max_x = (m.right - w_px - margin).max(min_x);
        let x = desired_x.clamp(min_x, max_x);
        let mut y = dock_rect.top - h_px - gap;
        if y < m.top + margin {
            // Top-anchored surface (mode B): open below the bar instead.
            y = dock_rect.bottom + gap;
        }
        let max_y = (m.bottom - h_px - margin).max(m.top + margin);
        let y = y.clamp(m.top + margin, max_y);

        // Rounded corners: ask DWM and also clip to a rounded region so the
        // result is identical on builds where the corner preference is ignored.
        let pref: i32 = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            host_hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &pref as *const i32 as *const c_void,
            size_of::<i32>() as u32,
        );
        let radius = (22.0 * scale).round() as i32;
        let rgn = CreateRoundRectRgn(0, 0, w_px + 1, h_px + 1, radius, radius);
        if !rgn.is_null() && SetWindowRgn(host_hwnd, rgn, 1) == 0 {
            DeleteObject(rgn as HGDIOBJ);
        }

        SetWindowPos(
            host_hwnd,
            HWND_TOPMOST,
            x,
            y,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );

        let pad = (PAD * scale).round() as i32;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_VISIBLE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: pad,
                top: pad + (HEADER_H * scale).round() as i32,
                right: w_px - pad,
                bottom: h_px - pad,
            },
            rcSource: zeroed(),
            opacity: 255,
            fVisible: 1,
            fSourceClientAreaOnly: 1,
        };
        let hr = DwmUpdateThumbnailProperties(thumb, &props);
        if hr < 0 {
            hide_locked(&mut ctl);
            return Err(format!("DWM 无法显示实时预览 (0x{:08X})", hr as u32));
        }
        ShowWindow(host_hwnd, SW_SHOWNOACTIVATE);
        SetTimer(host_hwnd, TIMER_ID, 120, None);
        InvalidateRect(host_hwnd, std::ptr::null(), 1);
    }
    Ok(())
}

/// Hide the preview unless the mouse is currently over it (then the user is
/// moving from the dock onto the preview and we keep it alive).
pub fn hide() {
    let mut ctl = lock_ctl();
    if ctl.host == 0 {
        return;
    }
    unsafe {
        let host = ctl.host as HWND;
        let mut pt: POINT = zeroed();
        if GetCursorPos(&mut pt) != 0 {
            let hit = WindowFromPoint(pt);
            if !hit.is_null() && (hit == host || IsChild(host, hit) != 0) {
                ctl.outside_since = None;
                return;
            }
        }
        hide_locked(&mut ctl);
    }
}

/// Hide unconditionally (settings changed, app quitting, etc.).
pub fn hide_force() {
    let mut ctl = lock_ctl();
    unsafe {
        hide_locked(&mut ctl);
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc.is_null() {
        EndPaint(hwnd, &ps);
        return;
    }
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let bg = CreateSolidBrush(rgb(30, 34, 46));
    if !bg.is_null() {
        FillRect(hdc, &rc, bg);
        DeleteObject(bg as HGDIOBJ);
    }
    let (title, scale) = match try_lock_ctl() {
        Some(ctl) => (ctl.title.clone(), ctl.scale),
        None => (String::new(), 1.0),
    };
    if title.is_empty() {
        EndPaint(hwnd, &ps);
        return;
    }
    let face = win32::wide("Microsoft YaHei UI");
    let font = CreateFontW(
        -((15.0 * scale).round() as i32).max(11),
        0,
        0,
        0,
        FW_SEMIBOLD as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        face.as_ptr(),
    );
    let old_font = if !font.is_null() {
        SelectObject(hdc, font as HGDIOBJ)
    } else {
        std::ptr::null_mut()
    };
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, rgb(242, 245, 252));
    let text: Vec<u16> = title.encode_utf16().collect();
    let pad = (14.0 * scale).round() as i32;
    let mut tr = RECT {
        left: pad,
        top: (PAD * scale).round() as i32,
        right: (rc.right - pad).max(pad + 1),
        bottom: ((PAD + HEADER_H - 4.0) * scale).round() as i32,
    };
    DrawTextW(
        hdc,
        text.as_ptr(),
        text.len() as i32,
        &mut tr,
        DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
    );
    if !old_font.is_null() {
        SelectObject(hdc, old_font);
    }
    if !font.is_null() {
        DeleteObject(font as HGDIOBJ);
    }
    EndPaint(hwnd, &ps);
}

unsafe fn timer_tick(hwnd: HWND) {
    let Some(mut ctl) = try_lock_ctl() else {
        return;
    };
    if ctl.host != hwnd as isize || ctl.source == 0 {
        return;
    }
    if !win32::is_window(ctl.source) || win32::is_minimized(ctl.source) {
        hide_locked(&mut ctl);
        return;
    }
    let mut over = false;
    let mut pt: POINT = zeroed();
    if GetCursorPos(&mut pt) != 0 {
        let hit = WindowFromPoint(pt);
        over = !hit.is_null() && (hit == hwnd || IsChild(hwnd, hit) != 0);
        if !over {
            let r = ctl.hover_rect;
            over = pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom;
        }
    }
    if over {
        ctl.outside_since = None;
    } else {
        match ctl.outside_since {
            None => ctl.outside_since = Some(Instant::now()),
            Some(t) if t.elapsed() >= HIDE_GRACE => hide_locked(&mut ctl),
            _ => {}
        }
    }
}

unsafe fn preview_clicked() {
    let source = try_lock_ctl().map(|c| c.source).unwrap_or(0);
    if source != 0 && win32::is_window(source) {
        win32::activate(source);
    }
    hide_force();
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_TIMER if wparam == TIMER_ID => {
            timer_tick(hwnd);
            0
        }
        WM_LBUTTONUP => {
            preview_clicked();
            0
        }
        WM_DESTROY => {
            if let Some(mut ctl) = try_lock_ctl() {
                if ctl.host == hwnd as isize {
                    hide_locked(&mut ctl);
                    ctl.host = 0;
                }
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
