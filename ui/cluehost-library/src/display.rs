//! The active displays' current modes, to know when the stream's virtual display (at the
//! client's resolution) is the one games will see.

use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ACTIVE,
    DISPLAY_DEVICE_PRIMARY_DEVICE, ENUM_CURRENT_SETTINGS,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    pub device: String,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub primary: bool,
}

/// The current mode of every active display.
pub fn active_modes() -> Vec<Mode> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
            break;
        }
        if dd.StateFlags & DISPLAY_DEVICE_ACTIVE == 0 {
            continue;
        }
        let mut dm: DEVMODEW = unsafe { std::mem::zeroed() };
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if unsafe { EnumDisplaySettingsW(dd.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) } == 0 {
            continue;
        }
        let end = dd.DeviceName.iter().position(|&c| c == 0).unwrap_or(dd.DeviceName.len());
        out.push(Mode {
            device: String::from_utf16_lossy(&dd.DeviceName[..end]),
            width: dm.dmPelsWidth,
            height: dm.dmPelsHeight,
            hz: dm.dmDisplayFrequency,
            primary: dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0,
        });
    }
    out
}

/// The primary display's mode.
pub fn primary() -> Option<Mode> {
    active_modes().into_iter().find(|m| m.primary)
}

/// The stream's client resolution, from the variables the host sets for an app.
pub fn client_resolution() -> Option<(u32, u32)> {
    let num = |n: &str| std::env::var(n).ok()?.trim().parse::<u32>().ok().filter(|v| *v > 0);
    Some((num("SUNSHINE_CLIENT_WIDTH")?, num("SUNSHINE_CLIENT_HEIGHT")?))
}

/// Whether the primary display shows the client's resolution (either orientation).
pub fn primary_matches(want: (u32, u32), modes: &[Mode]) -> bool {
    modes
        .iter()
        .find(|m| m.primary)
        .is_some_and(|m| (m.width, m.height) == want || (m.height, m.width) == want)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_primary_only() {
        let m = |w, h, primary| Mode { device: "x".into(), width: w, height: h, hz: 60, primary };
        assert!(primary_matches((2560, 1600), &[m(3840, 2160, false), m(2560, 1600, true)]));
        assert!(primary_matches((1600, 2560), &[m(2560, 1600, true)]));
        assert!(!primary_matches((2560, 1600), &[m(2560, 1600, false), m(3840, 2160, true)]));
    }

    #[test]
    fn there_is_a_primary_display() {
        assert!(primary().is_some_and(|m| m.width > 0));
    }
}
