//! The machine's own details that sysinfo doesn't give: Windows' release
//! and update number, and each monitor with its scale and graphics adapter.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    DEVMODEW, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplayMonitors,
    EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

/// A string from HKLM\…\CurrentVersion, as `DisplayVersion` ("24H2").
fn version_str(name: &str) -> Option<String> {
    let (key, name) = (wide(CURRENT_VERSION), wide(name));
    let mut buf = [0u16; 256];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: the buffer and its size in bytes are ours.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (r == 0).then(|| from_wide(&buf))
}

/// A number from the same key, as `UBR` (the update's build revision).
fn version_dword(name: &str) -> Option<u32> {
    let (key, name) = (wide(CURRENT_VERSION), wide(name));
    let mut v = 0u32;
    let mut size = 4u32;
    // SAFETY: a DWORD-sized value into a u32.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut v as *mut u32).cast(),
            &mut size,
        )
    };
    (r == 0).then_some(v)
}

/// "Windows 11 Pro 24H2, build 26100.2605", as winver says it.
pub fn windows() -> String {
    let product = version_str("ProductName").unwrap_or_else(|| "Windows".into());
    let build: u32 = version_str("CurrentBuildNumber")
        .and_then(|b| b.parse().ok())
        .unwrap_or(0);
    // The registry still says "Windows 10" on 11; the build tells them apart.
    let product = if build >= 22000 {
        product.replace("Windows 10", "Windows 11")
    } else {
        product
    };
    let release = version_str("DisplayVersion").unwrap_or_default();
    let ubr = version_dword("UBR")
        .map(|u| format!(".{u}"))
        .unwrap_or_default();
    format!("{product} {release}, build {build}{ubr}")
        .replace("  ", " ")
        .replace(" ,", ",")
}

/// One line per monitor: where, how big, its scale and refresh, and the
/// adapter that drives it.
pub fn monitors() -> Vec<String> {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> i32 {
        // SAFETY: `out` is the Vec passed below, alive for the call.
        unsafe { (*(out as *mut Vec<HMONITOR>)).push(h) };
        1
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes into `handles`.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(each),
            &mut handles as *mut _ as LPARAM,
        )
    };
    let adapters = adapters();
    handles.into_iter().map(|h| monitor(h, &adapters)).collect()
}

fn monitor(h: HMONITOR, adapters: &[(String, String)]) -> String {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: MONITORINFOEXW starts with MONITORINFO and says its size.
    if unsafe { GetMonitorInfoW(h, (&mut mi as *mut MONITORINFOEXW).cast::<MONITORINFO>()) } == 0 {
        return "(unreadable monitor)".into();
    }
    let name = from_wide(&mi.szDevice);
    let (r, w) = (mi.monitorInfo.rcMonitor, mi.monitorInfo.rcWork);
    let mut s = format!(
        "{name}{}  {}x{} at {},{}  work area {}x{}",
        if mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0 {
            " (primary)"
        } else {
            ""
        },
        r.right - r.left,
        r.bottom - r.top,
        r.left,
        r.top,
        w.right - w.left,
        w.bottom - w.top,
    );
    let (mut dx, mut dy) = (0u32, 0u32);
    // SAFETY: plain out-parameters.
    if unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } == 0 {
        s += &format!("  {}% ({dx} dpi)", dx * 100 / 96);
    }
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let dev = wide(&name);
    // SAFETY: DEVMODEW says its size; the name is NUL-terminated.
    if unsafe { EnumDisplaySettingsW(dev.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) } != 0 {
        s += &format!(
            "  mode {}x{} {} Hz {} bpp",
            dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency, dm.dmBitsPerPel
        );
    }
    if let Some((_, adapter)) = adapters.iter().find(|(d, _)| *d == name) {
        s += &format!("  on {adapter}");
    }
    s
}

/// Every display output: (device name, adapter name).
fn adapters() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut dd = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // SAFETY: DISPLAY_DEVICEW says its size.
        if unsafe { EnumDisplayDevicesW(null(), i, &mut dd, 0) } == 0 {
            break;
        }
        out.push((from_wide(&dd.DeviceName), from_wide(&dd.DeviceString)));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_windows_and_its_build() {
        let w = super::windows();
        assert!(w.starts_with("Windows"), "{w}");
        assert!(w.contains("build "), "{w}");
    }

    #[test]
    fn finds_a_monitor() {
        // A test run always has a desktop here, even over RDP.
        assert!(!super::monitors().is_empty());
    }
}
