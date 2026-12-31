use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::core::PCWSTR;

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "cmfbuds";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillPosition {
    Left,
    Right,
}

impl Default for PillPosition {
    fn default() -> Self {
        PillPosition::Left
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub pill_position: PillPosition,
    pub pill_offset_x: i32,
    pub pill_offset_y: i32,
    pub hide_when_disconnected: bool,
    pub show_case_battery: bool,
    pub follow_rustyfiles_look: bool,
    pub use_nothing_fonts: bool,
    pub device_mac: String,
    pub poll_interval_sec: u64,
    pub autostart: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            pill_position: PillPosition::Left,
            pill_offset_x: 8,
            pill_offset_y: 0,
            hide_when_disconnected: false,
            show_case_battery: true,
            follow_rustyfiles_look: true,
            use_nothing_fonts: true,
            device_mac: "auto".to_string(),
            poll_interval_sec: 30,
            autostart: false,
        }
    }
}

impl AppSettings {
    pub fn data_dir() -> PathBuf {
        let base = env::var_os("RUSTYFILES_CONFIG_DIR")
            .or_else(|| env::var_os("APPDATA"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("cmfbuds")
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("settings.toml")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        toml::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = Self::data_dir();
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        if let Ok(serialized) = toml::to_string_pretty(self) {
            let tmp = dir.join("settings.toml.tmp");
            let dst = Self::config_path();
            if fs::write(&tmp, serialized).is_ok() {
                let _ = fs::rename(&tmp, &dst);
            }
        }
    }
}

pub fn set_autostart(enabled: bool) {
    let subkey: Vec<u16> = format!("{RUN_SUBKEY}\0").encode_utf16().collect();
    let val_name: Vec<u16> = format!("{RUN_VALUE_NAME}\0").encode_utf16().collect();

    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    } != ERROR_SUCCESS
    {
        return;
    }

    if enabled {
        if let Ok(exe) = env::current_exe() {
            let cmd = format!("\"{}\"", exe.display());
            let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = unsafe {
                std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
            };
            unsafe {
                let _ = RegSetValueExW(
                    hkey,
                    PCWSTR(val_name.as_ptr()),
                    0,
                    REG_SZ,
                    Some(bytes),
                );
            }
        }
    } else {
        unsafe {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
        }
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

/// Called on `--uninstall` per docs/addons.md: removes sign-in entries cleanly
/// while preserving user settings in %APPDATA%\cmfbuds.
pub fn cleanup_on_uninstall() {
    set_autostart(false);
}
