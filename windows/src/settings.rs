//! Tiny persistent state in HKCU (no files written anywhere).
//!   HKCU\Software\HueInvert\OnboardingDone           DWORD
//!   HKCU\Software\Microsoft\Windows\CurrentVersion\Run\HueInvert   (launch at sign-in)

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR};

const APP_KEY: &str = r"Software\HueInvert";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "HueInvert";

fn read_dword(key: &str, name: &str) -> Option<u32> {
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}

fn write_value(key: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> bool {
    let mut hkey = HKEY::default();
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let ok = RegSetValueExW(hkey, &HSTRING::from(name), None, kind, Some(bytes)) == ERROR_SUCCESS;
        let _ = RegCloseKey(hkey);
        ok
    }
}

fn delete_value(key: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name));
    }
}

static KEEP_PICTURES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Load settings that the capture threads read every frame.
pub fn load() {
    let on = read_dword(APP_KEY, "KeepPictures").unwrap_or(1) != 0;
    KEEP_PICTURES.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// "Keep pictures original": photos & video stay un-inverted. On by default.
pub fn keep_pictures() -> bool {
    KEEP_PICTURES.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_keep_pictures(on: bool) {
    KEEP_PICTURES.store(on, std::sync::atomic::Ordering::Relaxed);
    write_value(APP_KEY, "KeepPictures", REG_DWORD, &(on as u32).to_le_bytes());
}

pub fn onboarding_done() -> bool {
    read_dword(APP_KEY, "OnboardingDone").unwrap_or(0) != 0
}

pub fn set_onboarding_done() {
    write_value(APP_KEY, "OnboardingDone", REG_DWORD, &1u32.to_le_bytes());
}

/// Whether the taskbar uses the light theme (for picking the tray icon colour).
pub fn taskbar_is_light() -> bool {
    read_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    )
    .unwrap_or(0)
        != 0
}

fn exe_path() -> String {
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn run_command() -> String {
    format!("\"{}\"", exe_path())
}

pub fn launch_at_login() -> bool {
    let mut size: u32 = 0;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(RUN_KEY),
            &HSTRING::from(RUN_VALUE),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || size == 0 {
        return false;
    }
    let mut buf = vec![0u16; size as usize / 2];
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(RUN_KEY),
            &HSTRING::from(RUN_VALUE),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return false;
    }
    let value = String::from_utf16_lossy(&buf);
    // Only "on" if it points at *this* copy (moving the exe silently breaks a stale entry).
    value.trim_end_matches('\0').eq_ignore_ascii_case(&run_command())
}

pub fn set_launch_at_login(on: bool) {
    if on {
        let wide: Vec<u16> = run_command().encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
        write_value(RUN_KEY, RUN_VALUE, REG_SZ, bytes);
    } else {
        delete_value(RUN_KEY, RUN_VALUE);
    }
}
