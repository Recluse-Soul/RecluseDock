//! Bluetooth radio status/toggle and paired device list through WinRT.

use crate::notifications::WinRtGuard;
use serde::Serialize;
use windows::core::HSTRING;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};

#[derive(Serialize, Clone, Debug)]
pub struct BluetoothDeviceInfo {
    pub name: String,
    pub connected: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct BluetoothState {
    pub available: bool,
    pub enabled: bool,
    /// "on" | "off" | "disabled" | "unavailable" | "unknown"
    pub state: String,
    pub devices: Vec<BluetoothDeviceInfo>,
    pub error: String,
}

impl BluetoothState {
    fn unavailable(error: &str) -> Self {
        Self {
            available: false,
            enabled: false,
            state: "unavailable".to_string(),
            devices: Vec::new(),
            error: error.to_string(),
        }
    }
}

fn find_radio() -> Result<Option<Radio>, String> {
    let radios = Radio::GetRadiosAsync()
        .map_err(|e| format!("无法访问蓝牙适配器: {e}"))?
        .join()
        .map_err(|e| format!("无法访问蓝牙适配器: {e}"))?;
    let len = radios.Size().unwrap_or(0);
    for i in 0..len {
        if let Ok(radio) = radios.GetAt(i) {
            if radio
                .Kind()
                .map(|k| k == RadioKind::Bluetooth)
                .unwrap_or(false)
            {
                return Ok(Some(radio));
            }
        }
    }
    Ok(None)
}

fn paired_devices() -> Vec<BluetoothDeviceInfo> {
    let mut devices = Vec::new();
    let Ok(selector) = BluetoothDevice::GetDeviceSelectorFromPairingState(true) else {
        return devices;
    };
    let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else {
        return devices;
    };
    let Ok(list) = op.join() else {
        return devices;
    };
    let len = list.Size().unwrap_or(0);
    for i in 0..len {
        let Ok(info) = list.GetAt(i) else {
            continue;
        };
        let name = info
            .Name()
            .map(|h| h.to_string().trim().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let id = info.Id().map(|h| h.to_string()).unwrap_or_default();
        let mut connected = false;
        if !id.is_empty() {
            if let Ok(op) = BluetoothDevice::FromIdAsync(&HSTRING::from(id)) {
                if let Ok(device) = op.join() {
                    connected = device
                        .ConnectionStatus()
                        .map(|s| s == BluetoothConnectionStatus::Connected)
                        .unwrap_or(false);
                }
            }
        }
        devices.push(BluetoothDeviceInfo { name, connected });
    }
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(a.name.cmp(&b.name))
    });
    devices
}

pub fn state() -> BluetoothState {
    let _winrt = WinRtGuard::new();
    let radio = match find_radio() {
        Ok(Some(radio)) => radio,
        Ok(None) => return BluetoothState::unavailable("未找到蓝牙适配器"),
        Err(e) => return BluetoothState::unavailable(&e),
    };
    let radio_state = radio.State().unwrap_or(RadioState::Unknown);
    let (enabled, name) = if radio_state == RadioState::On {
        (true, "on")
    } else if radio_state == RadioState::Off {
        (false, "off")
    } else if radio_state == RadioState::Disabled {
        (false, "disabled")
    } else {
        (false, "unknown")
    };
    let devices = if enabled {
        paired_devices()
    } else {
        Vec::new()
    };
    BluetoothState {
        available: true,
        enabled,
        state: name.to_string(),
        devices,
        error: String::new(),
    }
}

pub fn set_enabled(enabled: bool) -> Result<BluetoothState, String> {
    {
        let _winrt = WinRtGuard::new();
        let Some(radio) = find_radio()? else {
            return Err("未找到蓝牙适配器".into());
        };
        let target = if enabled {
            RadioState::On
        } else {
            RadioState::Off
        };
        let status = radio
            .SetStateAsync(target)
            .map_err(|e| format!("切换蓝牙失败: {e}"))?
            .join()
            .map_err(|e| format!("切换蓝牙失败: {e}"))?;
        if status != RadioAccessStatus::Allowed {
            return Err("系统拒绝了蓝牙状态切换".into());
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(450));
    Ok(state())
}
