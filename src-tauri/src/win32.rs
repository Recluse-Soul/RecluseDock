#![allow(clippy::missing_safety_doc)]

use base64::Engine;
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::c_void;
use std::io::Cursor;
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{
    CloseHandle, BOOL, HANDLE, HINSTANCE, HWND, LPARAM, POINT, RECT,
};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, GetObjectW,
    MonitorFromPoint, MonitorFromWindow, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_LWIN,
};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, SHParseDisplayName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL,
    ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, EnumWindows, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetIconInfo, GetWindow, GetWindowLongPtrW,
    GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible,
    PostMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    ShowWindowAsync, GWL_EXSTYLE, GW_OWNER, HICON, HWND_NOTOPMOST, HWND_TOPMOST, ICONINFO,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const PROCESS_DPI: u32 = 96;

#[derive(Serialize, Clone, Debug)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub pid: u32,
    pub exe: String,
    pub name: String,
    pub title: String,
    pub class: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aumid: Option<String>,
    pub minimized: bool,
    pub foreground: bool,
}

#[derive(Serialize, Clone, Copy, Debug)]
pub struct MonitorMetrics {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    pub dpi: u32,
    pub scale: f64,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub unsafe fn hwnd_from_i64(hwnd: i64) -> HWND {
    hwnd as HWND
}

pub fn foreground_hwnd() -> i64 {
    unsafe { GetForegroundWindow() as i64 }
}

pub fn foreground_process_exe() -> Option<String> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == 0 {
            return None;
        }
        process_path(pid)
    }
}

pub fn is_window(hwnd: i64) -> bool {
    unsafe { !hwnd_from_i64(hwnd).is_null() && IsWindow(hwnd_from_i64(hwnd)) != 0 }
}

pub fn window_class(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 128];
        let len = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let handle: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    };
    hr == 0 && cloaked != 0
}

struct EnumCtx {
    wins: Vec<WindowInfo>,
    foreground: HWND,
    own_pid: u32,
    paths: HashMap<u32, Option<String>>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumCtx);
    if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let class = window_class(hwnd);
    const SKIP_CLASSES: &[&str] = &[
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow",
        "XamlExplorerHostIslandWindow",
        "Shell_ToastWindow",
        "DV2ControlHost",
        "ForegroundStaging",
        "Default IME",
        "IME",
        "MSCTFIME UI",
        "ConsoleWindowClass",
        "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland",
    ];
    if SKIP_CLASSES.iter().any(|c| class.eq_ignore_ascii_case(c)) {
        return 1;
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
        return 1;
    }
    let owner = GetWindow(hwnd, GW_OWNER);
    if !owner.is_null() && IsWindowVisible(owner) != 0 {
        return 1;
    }
    if is_cloaked(hwnd) {
        return 1;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == ctx.own_pid {
        return 1;
    }
    let mut title_buf = [0u16; 1024];
    let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
    if title_len <= 0 {
        return 1;
    }
    let title = String::from_utf16_lossy(&title_buf[..title_len as usize]);
    if title.trim().is_empty() {
        return 1;
    }
    let path = ctx
        .paths
        .entry(pid)
        .or_insert_with(|| process_path(pid))
        .clone();
    let exe = match path {
        Some(p) => p,
        None => return 1,
    };
    let name = std::path::Path::new(&exe)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let aumid = window_aumid(hwnd);
    ctx.wins.push(WindowInfo {
        hwnd: hwnd as i64,
        pid,
        name,
        exe,
        title,
        class,
        aumid,
        minimized: IsIconic(hwnd) != 0,
        foreground: hwnd == ctx.foreground,
    });
    1
}

pub fn list_windows() -> Vec<WindowInfo> {
    unsafe {
        let com_init = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        )
        .is_ok();
        let mut ctx = EnumCtx {
            wins: Vec::new(),
            foreground: GetForegroundWindow(),
            own_pid: GetCurrentProcessId(),
            paths: HashMap::new(),
        };
        EnumWindows(
            Some(enum_proc),
            &mut ctx as *mut EnumCtx as isize as LPARAM,
        );
        if com_init {
            windows::Win32::System::Com::CoUninitialize();
        }
        ctx.wins
    }
}

/// Read `System.AppUserModel.ID` from a window so Store (UWP) apps can be
/// matched to their `shell:AppsFolder\<AUMID>` entries.
fn window_aumid(hwnd: HWND) -> Option<String> {
    use windows::core::GUID;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::{
        PropVariantClear, PropVariantToStringAlloc, PROPVARIANT,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    const PKEY_APPUSER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(
            windows::Win32::Foundation::HWND(hwnd as *mut c_void),
        )
        .ok()?;
        let mut pv: PROPVARIANT = store.GetValue(&PKEY_APPUSER_MODEL_ID).ok()?;
        let pw = PropVariantToStringAlloc(&pv);
        let s = pw.as_ref().ok().and_then(|p| p.to_string().ok());
        let _ = PropVariantClear(&mut pv);
        if let Ok(p) = pw {
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const c_void));
        }
        let s = s?;
        if s.trim().is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

pub fn activate(hwnd: i64) {
    unsafe {
        let h = hwnd_from_i64(hwnd);
        if h.is_null() || IsWindow(h) == 0 {
            return;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        let fg_thread = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        };
        let this_thread = GetCurrentThreadId();
        let attached = !fg.is_null()
            && fg_thread != 0
            && fg_thread != this_thread
            && AttachThreadInput(this_thread, fg_thread, 1) != 0;
        SetForegroundWindow(h);
        BringWindowToTop(h);
        if attached {
            AttachThreadInput(this_thread, fg_thread, 0);
        }
    }
}

pub fn minimize(hwnd: i64) {
    unsafe {
        let h = hwnd_from_i64(hwnd);
        if IsWindow(h) != 0 {
            ShowWindowAsync(h, SW_MINIMIZE);
        }
    }
}

pub fn close_window(hwnd: i64) {
    unsafe {
        let h = hwnd_from_i64(hwnd);
        if IsWindow(h) != 0 {
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
    }
}

/// ShellExecute wrapper. Returns a readable error string on failure.
pub fn open_path(path: &str, args: Option<&str>, as_admin: bool) -> Result<(), String> {
    unsafe {
        let verb = wide(if as_admin { "runas" } else { "open" });
        let file = wide(path);
        let params = args.map(wide);
        let result: HINSTANCE = ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            std::ptr::null(),
            SW_SHOW,
        );
        let code = result as isize;
        if code > 32 {
            Ok(())
        } else {
            Err(format!(
                "无法启动（错误码 {code}）。请确认路径存在且文件关联正常。"
            ))
        }
    }
}

pub fn reveal_path(path: &str) {
    let params = format!("/select,\"{}\"", path);
    let _ = open_path("explorer.exe", Some(&params), false);
}

/// Launch a shell AppsFolder item (Store/UWP app or a shell-registered desktop app).
pub fn open_apps_folder(path: &str) -> Result<(), String> {
    let arg = format!("\"{}\"", path.replace('"', ""));
    open_path("explorer.exe", Some(&arg), false)
}

/// Resolve the target of an Windows shortcut (.lnk) via IShellLinkW.
/// Used to associate pinned launchers with their running windows; None when the
/// file is not a shortcut or cannot be read.
pub fn resolve_shortcut(path: &str) -> Option<String> {
    if !path.to_lowercase().ends_with(".lnk") {
        return None;
    }
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Option<String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL).ok()?;
            let file: IPersistFile = link.cast().ok()?;
            file.Load(&HSTRING::from(path), STGM_READ).ok()?;
            let mut buf = vec![0u16; 1024];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
            let len = buf.iter().position(|&c| c == 0)?;
            if len == 0 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf[..len]))
        })();
        if hr.0 >= 0 {
            CoUninitialize();
        }
        result
    }
}

#[derive(Serialize, Clone, Copy, Debug)]
pub struct BatteryInfo {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
    pub on_ac: bool,
}

pub fn battery() -> BatteryInfo {
    unsafe {
        let mut status: SYSTEM_POWER_STATUS = zeroed();
        if GetSystemPowerStatus(&mut status) == 0 {
            return BatteryInfo {
                present: false,
                percent: 0,
                charging: false,
                on_ac: true,
            };
        }
        let present = status.BatteryFlag != 128 && status.BatteryFlag != 255;
        BatteryInfo {
            present,
            percent: if status.BatteryLifePercent == 255 {
                0
            } else {
                status.BatteryLifePercent
            },
            charging: status.BatteryFlag & 8 != 0,
            on_ac: status.ACLineStatus == 1,
        }
    }
}

pub fn primary_monitor_metrics(hwnd: i64) -> MonitorMetrics {
    unsafe {
        let point = POINT { x: 0, y: 0 };
        let monitor: HMONITOR = MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let mut metrics = MonitorMetrics {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            work_left: 0,
            work_top: 0,
            work_right: 1920,
            work_bottom: 1040,
            dpi: PROCESS_DPI,
            scale: 1.0,
        };
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            metrics.left = info.rcMonitor.left;
            metrics.top = info.rcMonitor.top;
            metrics.right = info.rcMonitor.right;
            metrics.bottom = info.rcMonitor.bottom;
            metrics.work_left = info.rcWork.left;
            metrics.work_top = info.rcWork.top;
            metrics.work_right = info.rcWork.right;
            metrics.work_bottom = info.rcWork.bottom;
        }
        let dpi = if !hwnd_from_i64(hwnd).is_null() {
            let d = GetDpiForWindow(hwnd_from_i64(hwnd));
            if d == 0 {
                PROCESS_DPI
            } else {
                d
            }
        } else {
            PROCESS_DPI
        };
        metrics.dpi = dpi;
        metrics.scale = dpi as f64 / PROCESS_DPI as f64;
        metrics
    }
}

pub fn cursor_position() -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

pub fn window_rect(hwnd: i64) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let h = hwnd_from_i64(hwnd);
        if h.is_null() {
            return None;
        }
        let mut r: RECT = zeroed();
        if GetWindowRect(h, &mut r) == 0 {
            return None;
        }
        Some((r.left, r.top, r.right, r.bottom))
    }
}

/// True when the foreground window is a third-party fullscreen app (covers its
/// whole monitor), excluding the desktop/shell and our own windows.
pub fn is_fullscreen_foreground() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == GetCurrentProcessId() {
            return false;
        }
        let cls = window_class(fg);
        if matches!(
            cls.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "MultitaskingViewFrame"
                | "ForegroundStaging"
        ) {
            return false;
        }
        if IsIconic(fg) != 0 || IsWindowVisible(fg) == 0 {
            return false;
        }
        let mut r: RECT = zeroed();
        if GetWindowRect(fg, &mut r) == 0 {
            return false;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut info) == 0 {
            return false;
        }
        let m = info.rcMonitor;
        r.left <= m.left + 1
            && r.top <= m.top + 1
            && r.right >= m.right - 1
            && r.bottom >= m.bottom - 1
    }
}

pub fn set_window_rect(hwnd: i64, x: i32, y: i32, w: i32, h: i32, topmost: bool) {
    unsafe {
        let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        SetWindowPos(
            hwnd_from_i64(hwnd),
            insert_after,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE,
        );
    }
}

/// Make the dock window non-activating (it stays out of Alt+Tab and does not steal focus).
pub fn set_no_activate(hwnd: i64, no_activate: bool) {
    unsafe {
        let h = hwnd_from_i64(hwnd);
        let mut style = GetWindowLongPtrW(h, GWL_EXSTYLE) as usize;
        if no_activate {
            style |= WS_EX_NOACTIVATE as usize;
            style |= WS_EX_TOOLWINDOW as usize;
        } else {
            style &= !(WS_EX_NOACTIVATE as usize);
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, style as isize);
        if !no_activate {
            SetForegroundWindow(h);
        }
    }
}

pub fn ensure_topmost(hwnd: i64) {
    unsafe {
        SetWindowPos(
            hwnd_from_i64(hwnd),
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn send_input_key(vk: u16, up: bool) {
    unsafe {
        let mut input: INPUT = zeroed();
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        };
        SendInput(1, &input, size_of::<INPUT>() as i32);
    }
}

/// Sends a single Win key tap (down + up), which opens the Windows 11 Start menu.
pub fn open_start_menu() {
    send_input_key(VK_LWIN, false);
    std::thread::sleep(std::time::Duration::from_millis(35));
    send_input_key(VK_LWIN, true);
}

pub fn hicon_to_png_data_url(icon: HICON) -> Option<String> {
    if icon.is_null() {
        return None;
    }
    unsafe {
        let mut info: ICONINFO = zeroed();
        let icon_ok = GetIconInfo(icon, &mut info);
        #[cfg(debug_assertions)]
        eprintln!("[icon] GetIconInfo={icon_ok} hbmColor={:?}", info.hbmColor);
        if icon_ok == 0 || info.hbmColor.is_null() {
            return None;
        }
        let hdc = GetDC(std::ptr::null_mut());
        let mem_dc = CreateCompatibleDC(hdc);
        if hdc.is_null() || mem_dc.is_null() {
            if !mem_dc.is_null() {
                DeleteDC(mem_dc);
            }
            if !hdc.is_null() {
                ReleaseDC(std::ptr::null_mut(), hdc);
            }
            return None;
        }
        let mut bmp: BITMAP = zeroed();
        let got = GetObjectW(
            info.hbmColor,
            size_of::<BITMAP>() as i32,
            &mut bmp as *mut BITMAP as *mut c_void,
        );
        #[cfg(debug_assertions)]
        eprintln!("[icon] GetObject got={got} w={} h={} bpp={}", bmp.bmWidth, bmp.bmHeight, bmp.bmBitsPixel);
        let mut result = None;
        if got != 0 && bmp.bmWidth > 0 && bmp.bmHeight > 0 {
            let w = bmp.bmWidth;
            let h = bmp.bmHeight;
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
            let lines = GetDIBits(
                mem_dc,
                info.hbmColor,
                0,
                h as u32,
                pixels.as_mut_ptr().cast(),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            #[cfg(debug_assertions)]
            eprintln!("[icon] GetDIBits lines={lines} lines>0? {}", lines > 0);
            if lines > 0 {
                // GDI rows are bottom-up BGRA; image expects top-down RGBA.
                let mut rgba = vec![0u8; pixels.len()];
                let mut any_alpha = false;
                for y in 0..h as usize {
                    let src_y = (h as usize - 1 - y) * (w as usize) * 4;
                    let dst_y = y * (w as usize) * 4;
                    for x in 0..w as usize {
                        let si = src_y + x * 4;
                        let di = dst_y + x * 4;
                        rgba[di] = pixels[si + 2];
                        rgba[di + 1] = pixels[si + 1];
                        rgba[di + 2] = pixels[si];
                        rgba[di + 3] = pixels[si + 3];
                        if pixels[si + 3] != 0 {
                            any_alpha = true;
                        }
                    }
                }
                if !any_alpha {
                    for chunk in rgba.chunks_exact_mut(4) {
                        chunk[3] = 255;
                    }
                }
                if let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                    let mut png = Vec::new();
                    if image::DynamicImage::ImageRgba8(img)
                        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                        .is_ok()
                    {
                        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
                        result = Some(format!("data:image/png;base64,{b64}"));
                    }
                }
            }
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), hdc);
        result
    }
}

/// Extract the shell icon for a file or folder as a PNG data URL.
pub fn icon_data_url(path: &str) -> Option<String> {
    // SHGetFileInfoW / shell icon extraction expects COM on the calling thread and
    // does not like concurrent Shell COM calls. Tauri runs each async command on a
    // runtime thread, so initialise COM there and serialise extraction.
    static ICON_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = ICON_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let hr = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
        let result = icon_data_url_inner(path);
        if hr.0 >= 0 {
            windows::Win32::System::Com::CoUninitialize();
        }
        result
    }
}

fn icon_from_pidl(pidl: *const ITEMIDLIST) -> Option<String> {
    unsafe {
        let mut info: SHFILEINFOW = zeroed();
        let ok = SHGetFileInfoW(
            pidl as *const u16,
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok == 0 || info.hIcon.is_null() {
            return None;
        }
        let result = hicon_to_png_data_url(info.hIcon);
        DestroyIcon(info.hIcon);
        result
    }
}

fn icon_from_path_wide(wide_path: &[u16]) -> Option<String> {
    unsafe {
        let mut info: SHFILEINFOW = zeroed();
        let ok = SHGetFileInfoW(
            wide_path.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        #[cfg(debug_assertions)]
        eprintln!("[icon] SHGetFileInfoW ok={ok} hIcon={:?}", info.hIcon);
        if ok == 0 || info.hIcon.is_null() {
            return None;
        }
        let result = hicon_to_png_data_url(info.hIcon);
        DestroyIcon(info.hIcon);
        result
    }
}

fn icon_data_url_inner(path: &str) -> Option<String> {
    let wide_path = wide(path);
    if let Some(result) = icon_from_path_wide(&wide_path) {
        return Some(result);
    }
    // Store / shell-registered apps have no filesystem path; resolve the
    // `shell:AppsFolder\<AppID>` parsing name to a PIDL and ask the shell for
    // its icon instead of falling back to a letter tile.
    if path.to_lowercase().starts_with("shell:appsfolder\\") {
        unsafe {
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let hr = SHParseDisplayName(
                wide_path.as_ptr(),
                std::ptr::null_mut(),
                &mut pidl,
                0,
                std::ptr::null_mut(),
            );
            if hr >= 0 && !pidl.is_null() {
                let result = icon_from_pidl(pidl);
                CoTaskMemFree(pidl as *const c_void);
                if result.is_some() {
                    return result;
                }
            }
        }
    }
    // Shortcut whose own icon is missing: fall back to the target's icon.
    if path.to_lowercase().ends_with(".lnk") {
        if let Some(target) = resolve_shortcut(path) {
            if !target.eq_ignore_ascii_case(path) && std::path::Path::new(&target).exists() {
                if let Some(result) = icon_from_path_wide(&wide(&target)) {
                    return Some(result);
                }
            }
        }
    }
    None
}

pub fn is_foreground(hwnd: i64) -> bool {
    unsafe { hwnd_from_i64(hwnd) == GetForegroundWindow() }
}

pub fn is_minimized(hwnd: i64) -> bool {
    unsafe { IsIconic(hwnd_from_i64(hwnd)) != 0 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_probe() {
        let result = crate::win32::icon_data_url(r"C:\Windows\System32\notepad.exe");
        eprintln!("[icon] result len={:?}", result.as_ref().map(|s| s.len()));
        assert!(result.is_some());
    }
}
