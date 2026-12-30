//! Read the Windows notification center through WinRT `UserNotificationListener`.
//!
//! `UserNotificationListener` is available to unpackaged desktop apps on
//! Windows 10 1809+ / Windows 11, but the user has to allow access the first
//! time `RequestAccessAsync` is called. Everything here runs on a blocking
//! worker thread (Tauri `spawn_blocking`) with the Windows Runtime initialised
//! on that thread.

use serde::Serialize;
use windows::core::HSTRING;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{NotificationBinding, NotificationKinds, UserNotification};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
};

#[derive(Serialize, Clone, Debug)]
pub struct NotificationItem {
    pub id: u32,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    /// Unix seconds.
    pub created: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct NotificationSnapshot {
    /// "allowed" | "denied" | "unspecified" | "unavailable"
    pub status: String,
    pub items: Vec<NotificationItem>,
    pub error: String,
}

impl NotificationSnapshot {
    fn new(status: &str) -> Self {
        Self {
            status: status.to_string(),
            items: Vec::new(),
            error: String::new(),
        }
    }
}

/// Initialise the Windows Runtime for the lifetime of the guard.
pub(crate) struct WinRtGuard {
    active: bool,
}

impl WinRtGuard {
    pub(crate) fn new() -> Self {
        let active = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        Self { active }
    }
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        if self.active {
            unsafe { RoUninitialize() };
        }
    }
}

fn status_name(status: UserNotificationListenerAccessStatus) -> &'static str {
    if status == UserNotificationListenerAccessStatus::Allowed {
        "allowed"
    } else if status == UserNotificationListenerAccessStatus::Denied {
        "denied"
    } else {
        "unspecified"
    }
}

fn datetime_to_unix(dt: windows::Foundation::DateTime) -> i64 {
    // WinRT DateTime is 100 ns ticks since 1601-01-01 UTC.
    const EPOCH_DIFF_TICKS: i64 = 116_444_736_000_000_000;
    (dt.UniversalTime - EPOCH_DIFF_TICKS) / 10_000_000
}

fn hstring_to_string(h: windows::core::Result<HSTRING>) -> String {
    h.map(|s| s.to_string()).unwrap_or_default()
}

fn collect_binding_texts(binding: &NotificationBinding, texts: &mut Vec<String>) {
    let Ok(elements) = binding.GetTextElements() else {
        return;
    };
    let len = elements.Size().unwrap_or(0);
    for i in 0..len {
        let Ok(el) = elements.GetAt(i) else {
            continue;
        };
        let Ok(text) = el.Text() else {
            continue;
        };
        let text = text.to_string().trim().to_string();
        if !text.is_empty() && !texts.contains(&text) {
            texts.push(text);
        }
    }
}

/// Extract the title and body from a toast notification's visual bindings.
fn toast_text(un: &UserNotification) -> (String, String) {
    let Ok(notification) = un.Notification() else {
        return (String::new(), String::new());
    };
    let Ok(visual) = notification.Visual() else {
        return (String::new(), String::new());
    };
    let mut texts: Vec<String> = Vec::new();
    if let Ok(bindings) = visual.Bindings() {
        let len = bindings.Size().unwrap_or(0);
        for i in 0..len {
            if let Ok(binding) = bindings.GetAt(i) {
                collect_binding_texts(&binding, &mut texts);
            }
        }
    }
    if texts.is_empty() {
        if let Ok(binding) = visual.GetBinding(&HSTRING::from("ToastGeneric")) {
            collect_binding_texts(&binding, &mut texts);
        }
    }
    match texts.len() {
        0 => (String::new(), String::new()),
        1 => (texts.remove(0), String::new()),
        _ => {
            let title = texts.remove(0);
            (title, texts.join("\n"))
        }
    }
}

fn collect_items(listener: &UserNotificationListener) -> Result<Vec<NotificationItem>, String> {
    let list = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .map_err(|e| format!("读取通知失败: {e}"))?
        .join()
        .map_err(|e| format!("读取通知失败: {e}"))?;
    let mut items = Vec::new();
    let len = list.Size().unwrap_or(0);
    for i in 0..len {
        let Ok(un) = list.GetAt(i) else {
            continue;
        };
        let id = un.Id().unwrap_or(0);
        let created = un
            .CreationTime()
            .ok()
            .map(datetime_to_unix)
            .filter(|t| *t > 0)
            .unwrap_or(0);
        let mut app_id = String::new();
        let mut app_name = String::new();
        if let Ok(info) = un.AppInfo() {
            app_id = hstring_to_string(info.AppUserModelId());
            if let Ok(display) = info.DisplayInfo() {
                app_name = hstring_to_string(display.DisplayName());
            }
        }
        let (mut title, body) = toast_text(&un);
        if app_name.trim().is_empty() {
            app_name = app_id.clone();
        }
        if app_name.trim().is_empty() {
            app_name = "系统通知".to_string();
        }
        if title.trim().is_empty() {
            title = "通知".to_string();
        }
        items.push(NotificationItem {
            id,
            app_id,
            app_name,
            title,
            body,
            created,
        });
    }
    items.sort_by(|a, b| b.created.cmp(&a.created).then(b.id.cmp(&a.id)));
    Ok(items)
}

/// Read current toast notifications. When `request_access` is true and access
/// is still unspecified, Windows is asked for permission (first-run consent).
pub fn snapshot(request_access: bool) -> NotificationSnapshot {
    let _winrt = WinRtGuard::new();
    let listener = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(e) => {
            let mut snap = NotificationSnapshot::new("unavailable");
            snap.error = format!("无法访问 Windows 通知服务: {e}");
            return snap;
        }
    };
    let mut status = match listener.GetAccessStatus() {
        Ok(s) => s,
        Err(e) => {
            let mut snap = NotificationSnapshot::new("unavailable");
            snap.error = format!("无法读取通知权限状态: {e}");
            return snap;
        }
    };
    let mut error = String::new();
    if status == UserNotificationListenerAccessStatus::Unspecified && request_access {
        match listener.RequestAccessAsync() {
            Ok(op) => match op.join() {
                Ok(s) => status = s,
                Err(e) => error = format!("请求通知访问权限失败: {e}"),
            },
            Err(e) => error = format!("请求通知访问权限失败: {e}"),
        }
    }
    let mut snap = NotificationSnapshot::new(status_name(status));
    snap.error = error;
    if status != UserNotificationListenerAccessStatus::Allowed {
        return snap;
    }
    match collect_items(&listener) {
        Ok(items) => snap.items = items,
        Err(e) => snap.error = e,
    }
    snap
}

/// Clear every toast notification and return the fresh (empty) snapshot.
pub fn clear() -> Result<NotificationSnapshot, String> {
    let _winrt = WinRtGuard::new();
    let listener = UserNotificationListener::Current()
        .map_err(|e| format!("无法访问 Windows 通知服务: {e}"))?;
    listener
        .ClearNotifications()
        .map_err(|e| format!("清空通知失败: {e}"))?;
    Ok(snapshot(false))
}

fn activate_aumid(app_id: &str) -> Result<u32, String> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Result<u32, String> {
            let manager: IApplicationActivationManager =
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                    .map_err(|e| format!("无法创建应用激活管理器: {e}"))?;
            manager
                .ActivateApplication(
                    &HSTRING::from(app_id),
                    windows::core::w!(""),
                    AO_NONE,
                )
                .map_err(|e| format!("激活应用失败: {e}"))
        })();
        if hr.0 >= 0 {
            CoUninitialize();
        }
        result
    }
}

/// Open the application that produced a notification.
pub fn activate(app_id: &str) -> Result<(), String> {
    let id = app_id.trim();
    if id.is_empty() {
        return Err("缺少通知来源应用标识".into());
    }
    if std::path::Path::new(id).exists() {
        return crate::win32::open_path(id, None, false);
    }
    // Classic Win32 toast AUMIDs are sometimes `{GUID}\C:\path\app.exe`; try
    // the embedded executable path before the shell fallbacks.
    if let Some(pos) = id.find(":\\") {
        if pos > 0 {
            let candidate = &id[pos - 1..];
            if candidate.to_lowercase().ends_with(".exe") && std::path::Path::new(candidate).exists()
            {
                return crate::win32::open_path(candidate, None, false);
            }
        }
    }
    if let Ok(_pid) = activate_aumid(id) {
        return Ok(());
    }
    crate::win32::open_apps_folder(&format!("shell:AppsFolder\\{id}"))
}
