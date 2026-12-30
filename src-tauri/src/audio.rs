//! Core Audio control: master volume / mute, microphone mute, endpoint list
//! and switching the default output/input device.
#![allow(non_snake_case)]

use serde::Serialize;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToStringAlloc,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};

#[derive(Serialize, Clone, Debug)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct AudioState {
    pub volume: f32,
    pub muted: bool,
    pub output_id: String,
    pub output_name: String,
    pub input_id: String,
    pub input_name: String,
    pub input_muted: bool,
    pub outputs: Vec<AudioDevice>,
    pub inputs: Vec<AudioDevice>,
    pub error: String,
}

impl AudioState {
    fn empty(error: &str) -> Self {
        Self {
            volume: 0.0,
            muted: false,
            output_id: String::new(),
            output_name: String::new(),
            input_id: String::new(),
            input_name: String::new(),
            input_muted: false,
            outputs: Vec::new(),
            inputs: Vec::new(),
            error: error.to_string(),
        }
    }
}

struct ComGuard {
    active: bool,
}

impl ComGuard {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            active: hr.0 >= 0,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.active {
            unsafe { CoUninitialize() };
        }
    }
}

// Undocumented but stable IPolicyConfig from mmdevapi.dll / PolicyConfig.h; it
// is what the Windows sound settings UI uses to switch the default endpoint.
#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    fn GetMixFormat(&self, device_id: PCWSTR, format: *mut *mut core::ffi::c_void) -> windows::core::HRESULT;
    fn GetDeviceFormat(
        &self,
        device_id: PCWSTR,
        default: i32,
        format: *mut *mut core::ffi::c_void,
    ) -> windows::core::HRESULT;
    fn ResetDeviceFormat(&self, device_id: PCWSTR) -> windows::core::HRESULT;
    fn SetDeviceFormat(
        &self,
        device_id: PCWSTR,
        endpoint: *mut core::ffi::c_void,
        mix: *mut core::ffi::c_void,
    ) -> windows::core::HRESULT;
    fn GetProcessingPeriod(
        &self,
        device_id: PCWSTR,
        default: i32,
        min: *mut i64,
        max: *mut i64,
    ) -> windows::core::HRESULT;
    fn SetProcessingPeriod(&self, device_id: PCWSTR, period: *mut i64) -> windows::core::HRESULT;
    fn GetShareMode(&self, device_id: PCWSTR, mode: *mut core::ffi::c_void) -> windows::core::HRESULT;
    fn SetShareMode(&self, device_id: PCWSTR, mode: *mut core::ffi::c_void) -> windows::core::HRESULT;
    fn GetPropertyValue(
        &self,
        device_id: PCWSTR,
        key: *const windows::Win32::Foundation::PROPERTYKEY,
        value: *mut windows::Win32::System::Com::StructuredStorage::PROPVARIANT,
    ) -> windows::core::HRESULT;
    fn SetPropertyValue(
        &self,
        device_id: PCWSTR,
        key: *const windows::Win32::Foundation::PROPERTYKEY,
        value: *const windows::Win32::System::Com::StructuredStorage::PROPVARIANT,
    ) -> windows::core::HRESULT;
    fn SetDefaultEndpoint(&self, device_id: PCWSTR, role: i32) -> windows::core::HRESULT;
    fn SetEndpointVisibility(&self, device_id: PCWSTR, visible: i32) -> windows::core::HRESULT;
}

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

fn enumerator() -> Result<IMMDeviceEnumerator, String> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| format!("无法访问音频设备: {e}"))
}

fn device_id(device: &IMMDevice) -> String {
    unsafe {
        match device.GetId() {
            Ok(ptr) => {
                let id = ptr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(ptr.0 as *const core::ffi::c_void));
                id
            }
            Err(_) => String::new(),
        }
    }
}

fn device_name(device: &IMMDevice) -> String {
    unsafe {
        let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
            return String::new();
        };
        let Ok(mut value) = store.GetValue(&PKEY_Device_FriendlyName) else {
            return String::new();
        };
        let name = PropVariantToStringAlloc(&value)
            .map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
                s
            })
            .unwrap_or_default();
        let _ = PropVariantClear(&mut value);
        name.trim().to_string()
    }
}

fn endpoint_volume(device: &IMMDevice) -> Result<IAudioEndpointVolume, String> {
    unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }
        .map_err(|e| format!("无法访问音频端点: {e}"))
}

fn list_devices(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
    default_id: &str,
) -> Vec<AudioDevice> {
    let mut result = Vec::new();
    let Ok(collection) = (unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) })
    else {
        return result;
    };
    let count = unsafe { collection.GetCount() }.unwrap_or(0);
    for i in 0..count {
        let Ok(device) = (unsafe { collection.Item(i) }) else {
            continue;
        };
        let id = device_id(&device);
        let mut name = device_name(&device);
        if name.is_empty() {
            name = "未命名音频设备".to_string();
        }
        result.push(AudioDevice {
            is_default: !default_id.is_empty() && id == default_id,
            id,
            name,
        });
    }
    result
}

fn build_state() -> AudioState {
    let Ok(enumerator) = enumerator() else {
        return AudioState::empty("无法访问音频设备");
    };

    let default_out = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok();
    let default_in = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }.ok();

    let output_id = default_out.as_ref().map(device_id).unwrap_or_default();
    let output_name = default_out
        .as_ref()
        .map(device_name)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "未检测到输出设备".to_string());
    let input_id = default_in.as_ref().map(device_id).unwrap_or_default();
    let input_name = default_in
        .as_ref()
        .map(device_name)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "未检测到输入设备".to_string());

    let mut volume = 0.0f32;
    let mut muted = false;
    let mut error = String::new();
    if let Some(dev) = &default_out {
        match endpoint_volume(dev) {
            Ok(ep) => {
                volume = unsafe { ep.GetMasterVolumeLevelScalar() }.unwrap_or(0.0) * 100.0;
                muted = unsafe { ep.GetMute() }.map(|m| m.as_bool()).unwrap_or(false);
            }
            Err(e) => error = e,
        }
    } else {
        error = "未检测到音频输出设备".to_string();
    }

    let mut input_muted = false;
    if let Some(dev) = &default_in {
        if let Ok(ep) = endpoint_volume(dev) {
            input_muted = unsafe { ep.GetMute() }.map(|m| m.as_bool()).unwrap_or(false);
        }
    }

    let outputs = list_devices(&enumerator, eRender, &output_id);
    let inputs = list_devices(&enumerator, eCapture, &input_id);

    AudioState {
        volume: volume.clamp(0.0, 100.0),
        muted,
        output_id,
        output_name,
        input_id,
        input_name,
        input_muted,
        outputs,
        inputs,
        error,
    }
}

pub fn state() -> Result<AudioState, String> {
    let _com = ComGuard::new();
    Ok(build_state())
}

fn default_render(enumerator: &IMMDeviceEnumerator) -> Result<IMMDevice, String> {
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|e| format!("未检测到音频输出设备: {e}"))
}

fn default_capture(enumerator: &IMMDeviceEnumerator) -> Result<IMMDevice, String> {
    unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }
        .map_err(|e| format!("未检测到音频输入设备: {e}"))
}

pub fn set_volume(volume: f32) -> Result<AudioState, String> {
    let _com = ComGuard::new();
    let enumerator = enumerator()?;
    let device = default_render(&enumerator)?;
    let ep = endpoint_volume(&device)?;
    let level = (volume.clamp(0.0, 100.0)) / 100.0;
    unsafe { ep.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
        .map_err(|e| format!("设置音量失败: {e}"))?;
    Ok(build_state())
}

pub fn set_muted(muted: bool) -> Result<AudioState, String> {
    let _com = ComGuard::new();
    let enumerator = enumerator()?;
    let device = default_render(&enumerator)?;
    let ep = endpoint_volume(&device)?;
    unsafe { ep.SetMute(muted, std::ptr::null()) }
        .map_err(|e| format!("切换静音失败: {e}"))?;
    Ok(build_state())
}

pub fn set_input_muted(muted: bool) -> Result<AudioState, String> {
    let _com = ComGuard::new();
    let enumerator = enumerator()?;
    let device = default_capture(&enumerator)?;
    let ep = endpoint_volume(&device)?;
    unsafe { ep.SetMute(muted, std::ptr::null()) }
        .map_err(|e| format!("切换麦克风静音失败: {e}"))?;
    Ok(build_state())
}

pub fn set_default_device(id: &str, direction: &str) -> Result<AudioState, String> {
    let _com = ComGuard::new();
    let id = id.trim();
    if id.is_empty() {
        return Err("缺少音频设备标识".into());
    }
    let flow = if direction == "input" {
        eCapture
    } else {
        eRender
    };
    // Validate that the device belongs to the requested flow before switching.
    let enumerator = enumerator()?;
    let collection = unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }
        .map_err(|e| format!("无法枚举音频设备: {e}"))?;
    let count = unsafe { collection.GetCount() }.unwrap_or(0);
    let mut found = false;
    for i in 0..count {
        if let Ok(device) = unsafe { collection.Item(i) } {
            if device_id(&device) == id {
                found = true;
                break;
            }
        }
    }
    if !found {
        return Err("目标音频设备不存在或已断开".into());
    }

    unsafe {
        let config: IPolicyConfig =
            CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
                .map_err(|e| format!("无法访问音频策略配置: {e}"))?;
        let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
        let ptr = PCWSTR(wide.as_ptr());
        for role in [eConsole, eMultimedia, eCommunications] {
            let hr = config.SetDefaultEndpoint(ptr, role.0);
            if hr.is_err() {
                return Err(format!("切换默认音频设备失败: {hr:?}"));
            }
        }
    }
    Ok(build_state())
}
