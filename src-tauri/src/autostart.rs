use crate::win32;
use std::mem::size_of;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "RecluseDock";

fn open_run_key(access: u32) -> Option<HKEY> {
    unsafe {
        let subkey = win32::wide(RUN_KEY);
        let mut key: HKEY = std::ptr::null_mut();
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, access, &mut key);
        if rc == ERROR_SUCCESS {
            Some(key)
        } else {
            None
        }
    }
}

pub fn enabled() -> bool {
    unsafe {
        let Some(key) = open_run_key(KEY_QUERY_VALUE) else {
            return false;
        };
        let name = win32::wide(VALUE_NAME);
        let mut size: u32 = 0;
        let rc = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        );
        RegCloseKey(key);
        rc == ERROR_SUCCESS && size > 2
    }
}

pub fn set(enabled: bool) -> Result<(), String> {
    unsafe {
        if !enabled {
            let Some(key) = open_run_key(KEY_SET_VALUE) else {
                return Err("无法打开开机启动注册表项".into());
            };
            let name = win32::wide(VALUE_NAME);
            let rc = RegDeleteValueW(key, name.as_ptr());
            RegCloseKey(key);
            return if rc == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("移除开机启动项失败（{rc}）"))
            };
        }
        let exe = std::env::current_exe().map_err(|e| format!("无法确定程序路径: {e}"))?;
        let command = format!("\"{}\" --startup", exe.display());
        let bytes = win32::wide(&command);
        let Some(key) = open_run_key(KEY_SET_VALUE) else {
            return Err("无法打开开机启动注册表项".into());
        };
        let name = win32::wide(VALUE_NAME);
        let rc = RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            bytes.as_ptr() as *const u8,
            (bytes.len() * size_of::<u16>()) as u32,
        );
        RegCloseKey(key);
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("写入开机启动项失败（{rc}）"))
        }
    }
}
