#[cfg(target_os = "windows")]
mod imp {
    use windows::Win32::Graphics::Gdi::{
        CDS_TEST, CDS_UPDATEREGISTRY, ChangeDisplaySettingsW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
        DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
        EnumDisplaySettingsW,
    };

    pub fn query_display_info() -> (u32, u32, u32, Vec<u32>) {
        let mut cur = DEVMODEW::default();
        cur.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if !unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut cur) }.as_bool() {
            return (0, 0, 0, Vec::new());
        }
        let current_hz = cur.dmDisplayFrequency;
        let width = cur.dmPelsWidth;
        let height = cur.dmPelsHeight;
        let mut rates = std::collections::BTreeSet::new();
        let mut dm = DEVMODEW::default();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        let mut idx = 0u32;
        while unsafe { EnumDisplaySettingsW(None, ENUM_DISPLAY_SETTINGS_MODE(idx), &mut dm) }
            .as_bool()
        {
            if dm.dmPelsWidth == width && dm.dmPelsHeight == height && dm.dmDisplayFrequency >= 30 {
                rates.insert(dm.dmDisplayFrequency);
            }
            idx += 1;
        }
        if current_hz >= 30 {
            rates.insert(current_hz);
        }
        (width, height, current_hz, rates.into_iter().collect())
    }

    pub fn set_refresh_rate(hz: u32) -> bool {
        let mut dm = DEVMODEW::default();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if !unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
            return false;
        }
        dm.dmDisplayFrequency = hz;
        dm.dmFields = DM_DISPLAYFREQUENCY;
        if unsafe { ChangeDisplaySettingsW(Some(&dm), CDS_TEST) } != DISP_CHANGE_SUCCESSFUL {
            return false;
        }
        if unsafe { ChangeDisplaySettingsW(Some(&dm), CDS_UPDATEREGISTRY) }
            != DISP_CHANGE_SUCCESSFUL
        {
            return false;
        }
        // Read-back verification.
        let mut after = DEVMODEW::default();
        after.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut after) }.as_bool() {
            after.dmDisplayFrequency == hz
        } else {
            true
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub fn query_display_info() -> (u32, u32, u32, Vec<u32>) {
        (0, 0, 0, Vec::new())
    }
    pub fn set_refresh_rate(_hz: u32) -> bool {
        false
    }
}

pub use imp::{query_display_info, set_refresh_rate};
