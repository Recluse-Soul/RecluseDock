//! Wi-Fi control through the native WLAN API (wlanapi.dll).

use serde::Serialize;
use std::collections::HashMap;
use std::time::Duration;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, wlan_connection_mode_profile, wlan_interface_state_connected,
    WlanCloseHandle, WlanConnect, WlanDisconnect, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetAvailableNetworkList, WlanGetProfileList, WlanOpenHandle, WlanQueryInterface, WlanScan,
    WlanSetProfile, DOT11_AUTH_ALGORITHM, DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_OWE,
    DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3,
    DOT11_AUTH_ALGO_WPA3_SAE, DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGORITHM,
    DOT11_CIPHER_ALGO_WEP, DOT11_CIPHER_ALGO_WEP104, DOT11_CIPHER_ALGO_WEP40,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_ADHOC_PROFILES,
    WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES, WLAN_AVAILABLE_NETWORK_LIST,
    WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
    WLAN_INTERFACE_STATE, WLAN_PROFILE_INFO_LIST, wlan_intf_opcode_current_connection,
};

#[derive(Serialize, Clone, Debug)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: u32,
    pub secured: bool,
    pub has_profile: bool,
    pub connected: bool,
    pub security: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct WifiState {
    pub available: bool,
    pub connected: bool,
    pub ssid: String,
    pub signal: u32,
    pub interface: String,
    pub networks: Vec<WifiNetwork>,
    pub error: String,
}

impl WifiState {
    fn unavailable(error: &str) -> Self {
        Self {
            available: false,
            connected: false,
            ssid: String::new(),
            signal: 0,
            interface: String::new(),
            networks: Vec::new(),
            error: error.to_string(),
        }
    }
}

struct WlanHandle(HANDLE);

impl WlanHandle {
    fn open() -> Result<Self, String> {
        let mut negotiated = 0u32;
        let mut handle: HANDLE = std::ptr::null_mut();
        let res = unsafe {
            WlanOpenHandle(
                2,
                std::ptr::null(),
                &mut negotiated,
                &mut handle,
            )
        };
        if res != 0 {
            return Err(format!("无法打开 WLAN 服务 (错误 {res})"));
        }
        Ok(Self(handle))
    }
}

impl Drop for WlanHandle {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.0, std::ptr::null());
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn fixed_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim_end().to_string()
}

fn dot11_ssid(ssid: &windows_sys::Win32::NetworkManagement::WiFi::DOT11_SSID) -> String {
    let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
    String::from_utf8_lossy(&ssid.ucSSID[..len]).to_string()
}

fn first_interface(handle: HANDLE) -> Result<(GUID, String, WLAN_INTERFACE_STATE), String> {
    let mut ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    let res = unsafe { WlanEnumInterfaces(handle, std::ptr::null(), &mut ptr) };
    if res != 0 || ptr.is_null() {
        return Err(format!("无法枚举无线网卡 (错误 {res})"));
    }
    let result = unsafe {
        let list = &*ptr;
        if list.dwNumberOfItems == 0 {
            Err("未找到无线网卡".to_string())
        } else {
            let info = &list.InterfaceInfo[0];
            Ok((
                info.InterfaceGuid,
                fixed_wide(&info.strInterfaceDescription),
                info.isState,
            ))
        }
    };
    unsafe { WlanFreeMemory(ptr as *const core::ffi::c_void) };
    result
}

fn current_connection(handle: HANDLE, guid: &GUID) -> Option<(String, u32)> {
    let mut size = 0u32;
    let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut opcode = 0i32;
    let res = unsafe {
        WlanQueryInterface(
            handle,
            guid,
            wlan_intf_opcode_current_connection,
            std::ptr::null(),
            &mut size,
            &mut data,
            &mut opcode,
        )
    };
    if res != 0 || data.is_null() {
        return None;
    }
    let out = unsafe {
        let attrs = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
        if attrs.isState == wlan_interface_state_connected {
            Some((
                dot11_ssid(&attrs.wlanAssociationAttributes.dot11Ssid),
                attrs.wlanAssociationAttributes.wlanSignalQuality,
            ))
        } else {
            None
        }
    };
    unsafe { WlanFreeMemory(data) };
    out
}

fn profile_exists(handle: HANDLE, guid: &GUID, ssid: &str) -> bool {
    let mut ptr: *mut WLAN_PROFILE_INFO_LIST = std::ptr::null_mut();
    let res = unsafe { WlanGetProfileList(handle, guid, std::ptr::null(), &mut ptr) };
    if res != 0 || ptr.is_null() {
        return false;
    }
    let mut found = false;
    unsafe {
        let list = &*ptr;
        for i in 0..list.dwNumberOfItems as usize {
            let info = list.ProfileInfo.as_ptr().add(i);
            if fixed_wide(&(*info).strProfileName) == ssid {
                found = true;
                break;
            }
        }
        WlanFreeMemory(ptr as *const core::ffi::c_void);
    }
    found
}

fn security_label(
    auth: DOT11_AUTH_ALGORITHM,
    cipher: DOT11_CIPHER_ALGORITHM,
    secured: bool,
) -> String {
    if !secured {
        return "开放".to_string();
    }
    if auth == DOT11_AUTH_ALGO_WPA3_SAE || auth == DOT11_AUTH_ALGO_WPA3 {
        "WPA3".to_string()
    } else if auth == DOT11_AUTH_ALGO_RSNA_PSK {
        "WPA2-Personal".to_string()
    } else if auth == DOT11_AUTH_ALGO_RSNA {
        "WPA2-Enterprise".to_string()
    } else if auth == DOT11_AUTH_ALGO_WPA_PSK {
        "WPA-Personal".to_string()
    } else if auth == DOT11_AUTH_ALGO_WPA {
        "WPA-Enterprise".to_string()
    } else if auth == DOT11_AUTH_ALGO_OWE {
        "OWE".to_string()
    } else if auth == DOT11_AUTH_ALGO_80211_OPEN
        && (cipher == DOT11_CIPHER_ALGO_WEP
            || cipher == DOT11_CIPHER_ALGO_WEP40
            || cipher == DOT11_CIPHER_ALGO_WEP104)
    {
        "WEP".to_string()
    } else {
        "加密".to_string()
    }
}

struct RawNet {
    ssid: String,
    profile: String,
    signal: u32,
    secured: bool,
    has_profile: bool,
    connected: bool,
    auth: DOT11_AUTH_ALGORITHM,
    security: String,
}

fn available_networks(handle: HANDLE, guid: &GUID) -> Vec<RawNet> {
    let mut ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
    let flags = WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_ADHOC_PROFILES
        | WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES;
    let res = unsafe {
        WlanGetAvailableNetworkList(handle, guid, flags, std::ptr::null(), &mut ptr)
    };
    if res != 0 || ptr.is_null() {
        return Vec::new();
    }
    let mut map: HashMap<String, RawNet> = HashMap::new();
    unsafe {
        let list = &*ptr;
        let base = list.Network.as_ptr();
        for i in 0..list.dwNumberOfItems as usize {
            let n: &WLAN_AVAILABLE_NETWORK = &*base.add(i);
            let ssid = dot11_ssid(&n.dot11Ssid);
            if ssid.is_empty() {
                continue;
            }
            let secured = n.bSecurityEnabled != 0;
            let connected = (n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0;
            let has_profile = (n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE) != 0;
            let net = RawNet {
                ssid: ssid.clone(),
                profile: fixed_wide(&n.strProfileName),
                signal: n.wlanSignalQuality.min(100),
                secured,
                has_profile,
                connected,
                auth: n.dot11DefaultAuthAlgorithm,
                security: security_label(
                    n.dot11DefaultAuthAlgorithm,
                    n.dot11DefaultCipherAlgorithm,
                    secured,
                ),
            };
            match map.get(&ssid) {
                Some(old)
                    if (old.connected && !net.connected)
                        || (old.connected == net.connected && old.signal >= net.signal) => {}
                _ => {
                    map.insert(ssid, net);
                }
            }
        }
        WlanFreeMemory(ptr as *const core::ffi::c_void);
    }
    let mut nets: Vec<RawNet> = map.into_values().collect();
    nets.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(b.has_profile.cmp(&a.has_profile))
            .then(b.signal.cmp(&a.signal))
            .then(a.ssid.cmp(&b.ssid))
    });
    nets
}

fn build_state(handle: HANDLE, guid: GUID, interface: String) -> WifiState {
    let conn = current_connection(handle, &guid);
    let raw = available_networks(handle, &guid);
    let networks: Vec<WifiNetwork> = raw
        .iter()
        .map(|n| WifiNetwork {
            ssid: n.ssid.clone(),
            signal: n.signal,
            secured: n.secured,
            has_profile: n.has_profile,
            connected: n.connected,
            security: n.security.clone(),
        })
        .collect();
    let (connected, ssid, signal) = match conn {
        Some((ssid, signal)) => (true, ssid, signal),
        None => (false, String::new(), 0),
    };
    WifiState {
        available: true,
        connected,
        ssid,
        signal,
        interface,
        networks,
        error: String::new(),
    }
}

pub fn state() -> WifiState {
    let handle = match WlanHandle::open() {
        Ok(h) => h,
        Err(e) => return WifiState::unavailable(&e),
    };
    match first_interface(handle.0) {
        Ok((guid, desc, _)) => build_state(handle.0, guid, desc),
        Err(e) => WifiState::unavailable(&e),
    }
}

pub fn scan() -> Result<WifiState, String> {
    let handle = WlanHandle::open()?;
    let (guid, desc, _) = first_interface(handle.0)?;
    let res = unsafe {
        WlanScan(
            handle.0,
            &guid,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if res != 0 {
        return Err(format!("扫描 Wi-Fi 失败 (错误 {res})"));
    }
    std::thread::sleep(Duration::from_millis(1800));
    Ok(build_state(handle.0, guid, desc))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn build_profile_xml(ssid: &str, password: Option<&str>, auth: DOT11_AUTH_ALGORITHM) -> String {
    let name = xml_escape(ssid);
    let security = match password {
        None => "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string(),
        Some(pw) => {
            let wpa3 = auth == DOT11_AUTH_ALGO_WPA3_SAE || auth == DOT11_AUTH_ALGO_WPA3;
            let (auth_name, cipher) = if wpa3 {
                ("WPA3SAE", "AES")
            } else {
                ("WPA2PSK", "AES")
            };
            format!(
                "<authEncryption><authentication>{auth_name}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>\
                 <sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
                xml_escape(pw)
            )
        }
    };
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
         <name>{name}</name><SSIDConfig><SSID><name>{name}</name></SSID></SSIDConfig>\
         <connectionType>ESS</connectionType><connectionMode>auto</connectionMode>\
         <MSM><security>{security}</security></MSM></WLANProfile>"
    )
}

fn set_profile(handle: HANDLE, guid: &GUID, xml: &str) -> Result<(), String> {
    let xml_w = wide(xml);
    let mut reason = 0u32;
    let res = unsafe {
        WlanSetProfile(
            handle,
            guid,
            0,
            xml_w.as_ptr(),
            std::ptr::null(),
            1,
            std::ptr::null(),
            &mut reason,
        )
    };
    if res != 0 {
        return Err(format!(
            "保存 Wi-Fi 配置失败 (错误 {res}, 原因 {reason})"
        ));
    }
    Ok(())
}

fn connect_profile(handle: HANDLE, guid: &GUID, profile: &str) -> Result<(), String> {
    let profile_w = wide(profile);
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: profile_w.as_ptr(),
        pDot11Ssid: std::ptr::null_mut(),
        pDesiredBssidList: std::ptr::null_mut(),
        dot11BssType: dot11_BSS_type_any,
        dwFlags: 0,
    };
    let res = unsafe { WlanConnect(handle, guid, &params, std::ptr::null()) };
    if res != 0 {
        return Err(format!("发起 Wi-Fi 连接失败 (错误 {res})"));
    }
    Ok(())
}

pub fn connect(ssid: &str, password: Option<&str>) -> Result<WifiState, String> {
    let ssid = ssid.trim();
    if ssid.is_empty() {
        return Err("SSID 不能为空".into());
    }
    let handle = WlanHandle::open()?;
    let (guid, desc, _) = first_interface(handle.0)?;
    let nets = available_networks(handle.0, &guid);
    let net = nets.iter().find(|n| n.ssid == ssid);
    let has_profile = profile_exists(handle.0, &guid, ssid);
    let secured = net.map(|n| n.secured).unwrap_or(false);
    let auth = net.map(|n| n.auth).unwrap_or(DOT11_AUTH_ALGO_RSNA_PSK);

    if !has_profile {
        let password = match (secured, password) {
            (true, Some(pw)) => {
                let pw = pw.trim();
                if pw.is_empty() {
                    return Err("密码不能为空".into());
                }
                if pw.len() < 8 {
                    return Err("WPA 密码至少需要 8 位".into());
                }
                Some(pw)
            }
            (true, None) => return Err("该网络需要密码".into()),
            (false, _) => None,
        };
        let xml = build_profile_xml(ssid, password, auth);
        set_profile(handle.0, &guid, &xml)?;
    }

    let profile_name = net
        .map(|n| n.profile.clone())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ssid.to_string());
    connect_profile(handle.0, &guid, &profile_name)?;

    let mut connected = false;
    for _ in 0..24 {
        std::thread::sleep(Duration::from_millis(250));
        if let Some((cur, _)) = current_connection(handle.0, &guid) {
            if cur == ssid {
                connected = true;
                break;
            }
        }
    }
    let mut state = build_state(handle.0, guid, desc);
    if !connected && !state.connected {
        state.error = "连接超时，请检查密码、信号或系统提示".to_string();
    }
    Ok(state)
}

pub fn disconnect() -> Result<WifiState, String> {
    let handle = WlanHandle::open()?;
    let (guid, desc, _) = first_interface(handle.0)?;
    let res = unsafe { WlanDisconnect(handle.0, &guid, std::ptr::null()) };
    if res != 0 {
        return Err(format!("断开 Wi-Fi 失败 (错误 {res})"));
    }
    std::thread::sleep(Duration::from_millis(350));
    Ok(build_state(handle.0, guid, desc))
}
