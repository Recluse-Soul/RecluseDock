//! Windows 11 system-tray mirror.
//!
//! The Windows 11 notification area is a XAML island: its icons are exposed as
//! UI Automation buttons (`SystemTray.*`, automation id `NotifyItemIcon`). We
//! enumerate them with UIAutomation, capture the real pixels with PrintWindow,
//! and forward clicks through the UIA Invoke / Element3.ShowContextMenu
//! patterns. Hidden icons live in the overflow flyout and are probed on demand.

use base64::Engine;
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::mem::{size_of, zeroed};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::Interface;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationElement3, IUIAutomationInvokePattern,
    TreeScope_Descendants, CUIAutomation, UIA_ButtonControlTypeId, UIA_InvokePatternId,
};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetWindowRect, IsWindowVisible,
};

use crate::win32;
use image::imageops::crop_imm;
use image::RgbaImage;

const VK_ESCAPE: u16 = 0x1B;

#[derive(Serialize, Clone, Debug)]
pub struct TrayIcon {
    pub id: String,
    pub name: String,
    /// PNG data URL captured from the real icon (empty when capture failed).
    pub icon: String,
    pub hidden: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct TraySnapshot {
    /// Icons displayed directly on the taskbar (left to right).
    pub icons: Vec<TrayIcon>,
    /// Hidden icons inside the system-tray overflow flyout.
    pub hidden: Vec<TrayIcon>,
    pub has_overflow: bool,
}

struct Button {
    element: IUIAutomationElement,
    name: String,
    aid: String,
    class: String,
    rect: RECT,
}

fn hidden_cache() -> &'static Mutex<Vec<TrayIcon>> {
    static CACHE: std::sync::OnceLock<Mutex<Vec<TrayIcon>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn find_window(class: &str) -> Option<HWND> {
    unsafe {
        let h = FindWindowW(win32::wide(class).as_ptr(), std::ptr::null());
        if h.is_null() {
            None
        } else {
            Some(h)
        }
    }
}

fn window_rect(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut r: RECT = zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 || r.right <= r.left || r.bottom <= r.top {
            None
        } else {
            Some(r)
        }
    }
}

/// Run `f` with COM initialised on the current thread and a fresh UIAutomation
/// instance. The UIA objects are used synchronously and never cross threads.
fn with_uia<R>(f: impl FnOnce(&IUIAutomation) -> Result<R, String>) -> Result<R, String> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("无法初始化 UI Automation: {e}"))?;
            f(&uia)
        })();
        if hr.0 >= 0 {
            CoUninitialize();
        }
        result
    }
}

fn collect_buttons(uia: &IUIAutomation, hwnd: HWND) -> Result<Vec<Button>, String> {
    unsafe {
        let root = uia
            .ElementFromHandle(windows::Win32::Foundation::HWND(hwnd))
            .map_err(|e| format!("无法读取窗口的自动化树: {e}"))?;
        let condition = uia
            .CreateTrueCondition()
            .map_err(|e| format!("无法创建 UIA 条件: {e}"))?;
        let array = root
            .FindAll(TreeScope_Descendants, &condition)
            .map_err(|e| format!("无法枚举托盘元素: {e}"))?;
        let len = array.Length().unwrap_or(0);
        let mut buttons = Vec::new();
        for i in 0..len {
            let Ok(element) = array.GetElement(i) else {
                continue;
            };
            let Ok(control_type) = element.CurrentControlType() else {
                continue;
            };
            if control_type != UIA_ButtonControlTypeId {
                continue;
            }
            let class = element
                .CurrentClassName()
                .map(|b| b.to_string())
                .unwrap_or_default();
            // Cheap pre-filter: every notification-area element uses SystemTray.*
            if !class.starts_with("SystemTray.") {
                continue;
            }
            let aid = element
                .CurrentAutomationId()
                .map(|b| b.to_string())
                .unwrap_or_default();
            let name = element
                .CurrentName()
                .map(|b| b.to_string())
                .unwrap_or_default();
            let Ok(r) = element.CurrentBoundingRectangle() else {
                continue;
            };
            let rect = RECT {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            };
            if rect.right <= rect.left || rect.bottom <= rect.top {
                continue;
            }
            buttons.push(Button {
                element,
                name,
                aid,
                class,
                rect,
            });
        }
        Ok(buttons)
    }
}

/// Poll until the automation tree exposes tray buttons. Right after the
/// native taskbar is shown (takeover) its XAML island may still be collapsed
/// and report no buttons for a moment.
fn wait_for_buttons(
    uia: &IUIAutomation,
    hwnd: HWND,
    timeout: Duration,
) -> Result<Vec<Button>, String> {
    let start = std::time::Instant::now();
    loop {
        crate::taskbar::reassert_dock();
        let buttons = collect_buttons(uia, hwnd)?;
        if !buttons.is_empty() || start.elapsed() >= timeout {
            return Ok(buttons);
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// Wait until the overflow flyout has laid out all hidden buttons and their
/// rectangles stop moving (the flyout slides in and fills its grid over a few
/// frames). Using a partial list made clicks on later icons fail with
/// "hidden tray icons changed".
fn wait_for_overflow_buttons(
    uia: &IUIAutomation,
    hwnd: HWND,
    timeout: Duration,
) -> Result<Vec<Button>, String> {
    let start = std::time::Instant::now();
    let mut signature: Vec<(i32, i32, i32, i32)> = Vec::new();
    loop {
        std::thread::sleep(Duration::from_millis(90));
        let buttons = collect_buttons(uia, hwnd)?;
        let sig: Vec<(i32, i32, i32, i32)> = buttons
            .iter()
            .filter(|b| is_hidden_icon(b))
            .map(|b| (b.rect.left, b.rect.top, b.rect.right, b.rect.bottom))
            .collect();
        let stable = !sig.is_empty() && sig == signature;
        if stable || start.elapsed() >= timeout {
            return Ok(buttons);
        }
        signature = sig;
    }
}

fn visible_top_windows() -> HashSet<isize> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let set = &mut *(lparam as *mut HashSet<isize>);
        if IsWindowVisible(hwnd) != 0 {
            set.insert(hwnd as isize);
        }
        1
    }
    let mut set = HashSet::new();
    unsafe {
        EnumWindows(
            Some(collect),
            &mut set as *mut HashSet<isize> as isize as LPARAM,
        );
    }
    set
}

/// Wait until the context menu opened by `ShowContextMenu` is dismissed.
/// While the taskbar is in takeover mode it has to stay visible for the whole
/// lifetime of the menu: hiding the taskbar closes the menu with it. The menu
/// is detected as the new top-level window that appears after the call, which
/// covers Win32 (`#32768`), XAML and third-party popup menus alike.
fn wait_for_context_menu_close(before: &HashSet<isize>) {
    let mut menu_hwnds: Vec<isize> = Vec::new();
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        menu_hwnds = visible_top_windows()
            .into_iter()
            .filter(|h| !before.contains(h))
            .collect();
        if !menu_hwnds.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    if menu_hwnds.is_empty() {
        return;
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(80));
        crate::taskbar::reassert_dock();
        let still_open = menu_hwnds
            .iter()
            .any(|h| unsafe { IsWindowVisible(*h as HWND) != 0 });
        if !still_open {
            return;
        }
    }
}

fn is_expander(b: &Button) -> bool {
    b.aid == "SystemTrayIcon"
        && b.class == "SystemTray.NormalButton"
        && b.name.contains("显示隐藏的图标")
}

fn is_visible_icon(b: &Button) -> bool {
    if !b.class.starts_with("SystemTray.") {
        return false;
    }
    // Clock (OmniButton), the clock-side OmniButtonRight is the volume icon and
    // is kept, ShowDesktopButton and the overflow chevron are not tray icons.
    if b.class == "SystemTray.OmniButton" || b.class == "SystemTray.ShowDesktopButton" {
        return false;
    }
    if is_expander(b) {
        return false;
    }
    // Do not mirror RecluseDock's own notification icon.
    if b.name.trim() == "RecluseDock" {
        return false;
    }
    true
}

fn is_hidden_icon(b: &Button) -> bool {
    if !b.class.starts_with("SystemTray.") {
        return false;
    }
    if b.aid != "NotifyItemIcon" && b.class != "SystemTray.NormalButton" {
        return false;
    }
    b.name.trim() != "RecluseDock"
}

fn capture_window(hwnd: HWND) -> Option<(RgbaImage, RECT)> {
    let rect = window_rect(hwnd)?;
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    if w <= 0 || h <= 0 || w > 8000 || h > 3000 {
        return None;
    }
    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return None;
        }
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        if bmp.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return None;
        }
        let old = SelectObject(mem_dc, bmp as HGDIOBJ);
        // PW_RENDERFULLCONTENT asks DWM for the window's composition surface,
        // so this also works when the taskbar is behind our topmost dock.
        // PW_RENDERFULLCONTENT = 2: ask DWM for the composed surface.
        let ok = PrintWindow(hwnd, mem_dc, 2);
        SelectObject(mem_dc, old);
        let mut result = None;
        if ok != 0 {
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
                bmp,
                0,
                h as u32,
                pixels.as_mut_ptr().cast::<c_void>(),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if lines > 0 {
                // GDI rows are bottom-up BGRA; convert to top-down RGBA.
                let mut rgba = vec![0u8; pixels.len()];
                for y in 0..h as usize {
                    let src_y = (h as usize - 1 - y) * (w as usize) * 4;
                    let dst_y = y * (w as usize) * 4;
                    for x in 0..w as usize {
                        let si = src_y + x * 4;
                        let di = dst_y + x * 4;
                        rgba[di] = pixels[si + 2];
                        rgba[di + 1] = pixels[si + 1];
                        rgba[di + 2] = pixels[si];
                        rgba[di + 3] = 255;
                    }
                }
                if let Some(img) = RgbaImage::from_raw(w as u32, h as u32, rgba) {
                    result = Some((img, rect));
                }
            }
        }
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        result
    }
}

fn crop_icon(img: &RgbaImage, win: &RECT, b: &Button) -> Option<RgbaImage> {
    let bw = b.rect.right - b.rect.left;
    let bh = b.rect.bottom - b.rect.top;
    let side = bw.min(bh).saturating_sub(4).clamp(18, 36);
    let cx = (b.rect.left + b.rect.right) / 2 - win.left;
    let cy = (b.rect.top + b.rect.bottom) / 2 - win.top;
    let x0 = cx - side / 2;
    let y0 = cy - side / 2;
    if x0 < 0 || y0 < 0 {
        return None;
    }
    let x1 = x0 + side;
    let y1 = y0 + side;
    if x1 > img.width() as i32 || y1 > img.height() as i32 {
        return None;
    }
    Some(crop_imm(img, x0 as u32, y0 as u32, side as u32, side as u32).to_image())
}

fn png_data_url(img: &RgbaImage) -> Option<String> {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img.clone())
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&png)
    ))
}

fn name_hash(name: &str) -> u64 {
    let mut h = DefaultHasher::new();
    name.trim().hash(&mut h);
    h.finish()
}

/// Stable id independent of the icon's current position in the tray. Tray
/// icons appear/disappear (and thus shift indices) all the time; a click must
/// still target the icon the user actually saw. The id is
/// `kind|automationId|class|nameHash|ordinalAmongSameName`.
fn stable_id(hidden: bool, b: &Button, ordinal: usize) -> String {
    format!(
        "{}|{}|{}|{:x}|{}",
        if hidden { "h" } else { "v" },
        b.aid,
        b.class,
        name_hash(&b.name),
        ordinal
    )
}

fn find_by_id<'a>(id: &str, hidden: bool, buttons: &'a [Button]) -> Option<&'a Button> {
    let parts: Vec<&str> = id.split('|').collect();
    if parts.len() != 5 {
        return None;
    }
    let want_kind = if hidden { "h" } else { "v" };
    if parts[0] != want_kind {
        return None;
    }
    let want_hash = u64::from_str_radix(parts[3], 16).ok()?;
    let want_ordinal: usize = parts[4].parse().ok()?;
    let mut seen = 0usize;
    for b in buttons.iter().filter(|b| {
        if hidden {
            is_hidden_icon(b)
        } else {
            is_visible_icon(b)
        }
    }) {
        if b.aid == parts[1] && b.class == parts[2] && name_hash(&b.name) == want_hash {
            if seen == want_ordinal {
                return Some(b);
            }
            seen += 1;
        }
    }
    None
}

fn build_icons(
    img: Option<&RgbaImage>,
    win: &RECT,
    buttons: &[&Button],
    hidden: bool,
) -> Vec<TrayIcon> {
    let mut counts: HashMap<(String, String, u64), usize> = HashMap::new();
    buttons
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let clean = b.name.trim();
            let name = if clean.is_empty() {
                format!("托盘图标 {}", i + 1)
            } else {
                clean.to_string()
            };
            let icon = img
                .and_then(|im| crop_icon(im, win, b))
                .and_then(|c| png_data_url(&c))
                .unwrap_or_default();
            let key = (b.aid.clone(), b.class.clone(), name_hash(&b.name));
            let ordinal = *counts.get(&key).unwrap_or(&0);
            counts.insert(key, ordinal + 1);
            TrayIcon {
                id: stable_id(hidden, b, ordinal),
                name,
                icon,
                hidden,
            }
        })
        .collect()
}

fn find_overflow() -> Option<HWND> {
    find_window("TopLevelWindowForOverflowXamlIsland")
        .filter(|h| unsafe { IsWindowVisible(*h) != 0 })
        .or_else(|| {
            find_window("NotifyIconOverflowWindow").filter(|h| unsafe { IsWindowVisible(*h) != 0 })
        })
}

fn press_escape() {
    win32::send_input_key(VK_ESCAPE, false);
    std::thread::sleep(Duration::from_millis(28));
    win32::send_input_key(VK_ESCAPE, true);
}

fn close_overflow_if_open(expander: &Button) {
    if find_overflow().is_none() {
        return;
    }
    // Toggling the chevron is focus independent; Esc can be swallowed by a
    // popup that the invoked tray app opened.
    if invoke_expander(expander).is_err() {
        press_escape();
    }
    std::thread::sleep(Duration::from_millis(110));
    if find_overflow().is_some() {
        press_escape();
        std::thread::sleep(Duration::from_millis(90));
    }
}

fn invoke_expander(expander: &Button) -> Result<(), String> {
    unsafe {
        let pattern: IUIAutomationInvokePattern = expander
            .element
            .GetCurrentPatternAs(UIA_InvokePatternId)
            .map_err(|e| format!("无法展开托盘溢出区: {e}"))?;
        pattern
            .Invoke()
            .map_err(|e| format!("无法展开托盘溢出区: {e}"))
    }
}

/// Open the native overflow flyout, capture every hidden icon, then close it.
/// Must be called while the native taskbar is visible.
fn probe_overflow_icons(uia: &IUIAutomation, expander: &Button) -> Option<Vec<TrayIcon>> {
    invoke_expander(expander).ok()?;
    let mut overflow = None;
    for _ in 0..16 {
        std::thread::sleep(Duration::from_millis(55));
        if let Some(h) = find_overflow() {
            overflow = Some(h);
            break;
        }
    }
    let Some(hwnd) = overflow else {
        return None;
    };
    // The overflow flyout slides in and lays out its grid over a few frames;
    // wait until the icon count and rectangles stop changing before capturing.
    let settled = match wait_for_overflow_buttons(uia, hwnd, Duration::from_millis(1800)) {
        Ok(b) => b,
        Err(_) => {
            close_overflow_if_open(expander);
            return None;
        }
    };
    if !settled.iter().any(is_hidden_icon) {
        close_overflow_if_open(expander);
        return None;
    }
    // Capture with fresh rectangles; retry if the flyout is still painting.
    let mut icons: Vec<TrayIcon> = Vec::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(140));
        }
        let Ok(buttons) = collect_buttons(uia, hwnd) else {
            continue;
        };
        let hidden: Vec<&Button> = buttons.iter().filter(|b| is_hidden_icon(b)).collect();
        if hidden.is_empty() {
            continue;
        }
        let Some((img, win)) = capture_window(hwnd) else {
            continue;
        };
        let built = build_icons(Some(&img), &win, &hidden, true);
        let missing = built.iter().filter(|i| i.icon.is_empty()).count();
        let prev_missing = icons.iter().filter(|i| i.icon.is_empty()).count();
        if icons.is_empty()
            || built.len() > icons.len()
            || (built.len() == icons.len() && missing < prev_missing)
        {
            icons = built;
        }
        if !icons.is_empty() && icons.iter().all(|i| !i.icon.is_empty()) {
            break;
        }
    }
    close_overflow_if_open(expander);
    if icons.is_empty() {
        None
    } else {
        Some(icons)
    }
}

/// Snapshot visible tray icons; optionally open the overflow flyout to refresh
/// the cached hidden icons. `takeover` tells us whether the native taskbar is
/// currently hidden (in which case it is briefly shown behind the topmost dock
/// for the duration of the capture).
pub fn snapshot(probe_hidden: bool, takeover: bool) -> Result<TraySnapshot, String> {
    with_uia(|uia| {
        let tray = find_window("Shell_TrayWnd").ok_or("找不到 Windows 任务栏")?;
        // While the native taskbar is hidden its XAML automation tree exposes no
        // tray buttons, so the taskbar must be shown *before* enumerating.
        let captured = crate::taskbar::capture_taskbar(takeover, || {
            let buttons = wait_for_buttons(uia, tray, Duration::from_millis(1500))?;
            let expander = buttons.iter().find(|b| is_expander(b));
            let has_overflow = expander.is_some();
            let visible: Vec<&Button> = buttons.iter().filter(|b| is_visible_icon(b)).collect();
            let img_rect = capture_window(tray);
            let visible_icons = match &img_rect {
                Some((img, win)) => build_icons(Some(img), win, &visible, false),
                None => build_icons(
                    None,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                    &visible,
                    false,
                ),
            };
            let probed = if probe_hidden {
                expander.and_then(|e| probe_overflow_icons(uia, e))
            } else {
                None
            };
            Ok::<_, String>((visible_icons, has_overflow, probed))
        });
        let (visible_icons, has_overflow, probed) = captured?;

        if probe_hidden {
            if let Some(hidden) = probed {
                *hidden_cache().lock().unwrap_or_else(|e| e.into_inner()) = hidden;
            }
        }
        let hidden = hidden_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        Ok(TraySnapshot {
            icons: visible_icons,
            hidden,
            has_overflow,
        })
    })
}

fn invoke_left(b: &Button) -> Result<(), String> {
    unsafe {
        let pattern: IUIAutomationInvokePattern = b
            .element
            .GetCurrentPatternAs(UIA_InvokePatternId)
            .map_err(|e| format!("该托盘图标不支持左键转发: {e}"))?;
        pattern.Invoke().map_err(|e| format!("托盘图标点击失败: {e}"))
    }
}

fn show_context_menu(b: &Button) -> Result<(), String> {
    unsafe {
        let element3: IUIAutomationElement3 = b
            .element
            .cast()
            .map_err(|e| format!("该托盘图标不支持右键菜单: {e}"))?;
        element3
            .ShowContextMenu()
            .map_err(|e| format!("托盘图标右键菜单失败: {e}"))
    }
}

/// Forward a mirrored tray click to the real notification icon.
pub fn click(id: &str, button: &str, takeover: bool) -> Result<(), String> {
    let right = button == "right";
    with_uia(|uia| {
        if id.starts_with("v|") {
            let tray = find_window("Shell_TrayWnd").ok_or("找不到 Windows 任务栏")?;
            crate::taskbar::capture_taskbar(takeover, || {
                let buttons = wait_for_buttons(uia, tray, Duration::from_millis(1500))?;
                let target = find_by_id(id, false, &buttons)
                    .ok_or("托盘图标已变化，请刷新后重试")?;
                if right {
                    let before = visible_top_windows();
                    show_context_menu(target)?;
                    wait_for_context_menu_close(&before);
                    Ok(())
                } else {
                    invoke_left(target)
                }
            })
        } else if id.starts_with("h|") {
            crate::taskbar::capture_taskbar(takeover, || {
                let tray = find_window("Shell_TrayWnd").ok_or("找不到 Windows 任务栏")?;
                let buttons = wait_for_buttons(uia, tray, Duration::from_millis(1500))?;
                let expander = buttons
                    .iter()
                    .find(|b| is_expander(b))
                    .ok_or("当前没有托盘溢出区")?;
                invoke_expander(expander)?;
                let mut overflow = None;
                for _ in 0..16 {
                    std::thread::sleep(Duration::from_millis(55));
                    if let Some(h) = find_overflow() {
                        overflow = Some(h);
                        break;
                    }
                }
                let hwnd = overflow.ok_or("托盘溢出区没有打开")?;
                let result = (|| -> Result<(), String> {
                    let buttons = wait_for_overflow_buttons(uia, hwnd, Duration::from_millis(1800))?;
                    let target = find_by_id(id, true, &buttons)
                        .ok_or("隐藏的托盘图标已变化，请刷新后重试")?;
                    if right {
                        let before = visible_top_windows();
                        show_context_menu(target)?;
                        wait_for_context_menu_close(&before);
                        Ok(())
                    } else {
                        let result = invoke_left(target);
                        std::thread::sleep(Duration::from_millis(120));
                        result
                    }
                })();
                close_overflow_if_open(expander);
                result
            })
        } else {
            Err("未知的托盘图标".into())
        }
    })
}
