#![allow(unsafe_op_in_unsafe_fn, dead_code)]
//! Cross-platform OS-level hardware toggles:
//! - Bluetooth: Windows native WinRT `Windows.Devices.Radios.Radio` / Linux `bluetoothctl` & `rfkill`
//! - TouchPad: Windows `PrecisionTouchPad\Status\Enabled` + `Ctrl+Win+F24` (official) / Linux `gsettings`
//! - Camera: Windows SetupAPI device-level enable/disable (`GUID_DEVCLASS_CAMERA`, matches official
//!   ControlCenter; reads without UAC, elevates on-demand via `runas` when standard user) /
//!   Linux USB UVC `authorized` sysfs (+ `pkexec` on-demand)
//! - NumLock: Windows `GetKeyState` + `SendInput(VK_NUMLOCK)` (official) / Linux sysfs LEDs

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::c_void;
    use std::ptr;
    use windows::Devices::Radios::{Radio, RadioKind, RadioState};
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DICS_DISABLE, DICS_ENABLE, DICS_FLAG_GLOBAL, DIF_PROPERTYCHANGE, DIGCF_PRESENT,
        SP_CLASSINSTALL_HEADER, SP_DEVINFO_DATA, SP_PROPCHANGE_PARAMS, SPDRP_CONFIGFLAGS,
        SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME, SetupDiChangeState, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW,
        SetupDiSetClassInstallParamsW,
    };
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_CANCELLED, GetLastError,
    };
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{GUID, PCWSTR};

    const HKEY_CURRENT_USER: isize = -2147483647isize; // 0x80000001
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    const ERROR_SUCCESS: i32 = 0;

    /// `GUID_DEVCLASS_CAMERA = {ca3e7ab9-b4c3-4ae6-8251-579ef933890f}` (matches official Win32.cs)
    const GUID_DEVCLASS_CAMERA: GUID = GUID::from_u128(0xca3e7ab9_b4c3_4ae6_8251_579ef933890f);
    const CONFIGFLAG_DISABLED: u32 = 0x0000_0001;
    const ERROR_ELEVATION_REQUIRED_CODE: u32 = 740;
    const ERROR_NOT_IN_ADMIN_GROUP_CODE: u32 = 0xE000_0235;

    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const VK_LCONTROL: u16 = 0xA2;
    const VK_LWIN: u16 = 0x5B;
    const VK_F24: u16 = 0x87;
    const VK_NUMLOCK: u16 = 0x90;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    union InputUnion {
        ki: KeybdInput,
        _pad: [u8; 32],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Input {
        r#type: u32,
        _pad: u32,
        u: InputUnion,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyState(n_virt_key: i32) -> i16;
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            hkey: isize,
            lp_sub_key: *const u16,
            lp_value: *const u16,
            dw_flags: u32,
            pdw_type: *mut u32,
            pv_data: *mut c_void,
            pcb_data: *mut u32,
        ) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn key_input(vk: u16, scan: u16, flags: u32) -> Input {
        Input {
            r#type: INPUT_KEYBOARD,
            _pad: 0,
            u: InputUnion {
                ki: KeybdInput {
                    w_vk: vk,
                    w_scan: scan,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        }
    }

    // --- Bluetooth (Native WinRT, non-admin, zero PowerShell) ---
    pub fn get_bluetooth() -> i32 {
        let Ok(op) = Radio::GetRadiosAsync() else {
            return -1;
        };
        let Ok(radios) = op.join() else {
            return -1;
        };
        let Ok(len) = radios.Size() else {
            return -1;
        };
        for i in 0..len {
            if let Ok(radio) = radios.GetAt(i) {
                if radio.Kind().ok() == Some(RadioKind::Bluetooth) {
                    return match radio.State().ok() {
                        Some(RadioState::On) => 1,
                        Some(_) => 0,
                        None => -1,
                    };
                }
            }
        }
        -1
    }

    pub fn set_bluetooth(enabled: bool) -> i32 {
        if let Ok(access_op) = Radio::RequestAccessAsync() {
            let _ = access_op.join();
        }
        let Ok(op) = Radio::GetRadiosAsync() else {
            return -1;
        };
        let Ok(radios) = op.join() else {
            return -1;
        };
        let Ok(len) = radios.Size() else {
            return -1;
        };
        let target = if enabled {
            RadioState::On
        } else {
            RadioState::Off
        };
        for i in 0..len {
            if let Ok(radio) = radios.GetAt(i) {
                if radio.Kind().ok() == Some(RadioKind::Bluetooth) {
                    if let Ok(set_op) = radio.SetStateAsync(target) {
                        if set_op.join().is_ok() {
                            return 0;
                        }
                    }
                }
            }
        }
        -1
    }

    // --- TouchPad (Official: PrecisionTouchPad\Status\Enabled + Ctrl+Win+F24) ---
    pub fn get_touchpad() -> i32 {
        let sub = to_wide(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad\Status");
        let val = to_wide("Enabled");
        let mut data: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                sub.as_ptr(),
                val.as_ptr(),
                RRF_RT_REG_DWORD,
                ptr::null_mut(),
                (&mut data as *mut u32).cast::<c_void>(),
                &mut size,
            )
        };
        if rc == ERROR_SUCCESS {
            return if data != 0 { 1 } else { 0 };
        }
        // On a fresh Windows install that has never toggled the touchpad, `Status\Enabled`
        // may not exist yet while the parent `PrecisionTouchPad` key does.
        let parent = to_wide(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad");
        let probe = to_wide("TapsEnabled");
        let mut probe_data: u32 = 0;
        let mut probe_size: u32 = std::mem::size_of::<u32>() as u32;
        let rc_parent = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                parent.as_ptr(),
                probe.as_ptr(),
                RRF_RT_REG_DWORD,
                ptr::null_mut(),
                (&mut probe_data as *mut u32).cast::<c_void>(),
                &mut probe_size,
            )
        };
        if rc_parent == ERROR_SUCCESS { 1 } else { -1 }
    }

    pub fn set_touchpad(enabled: bool) -> i32 {
        let cur = get_touchpad();
        if cur < 0 {
            return -1;
        }
        if cur == i32::from(enabled) {
            return 0;
        }
        // Exact sequence from official Central.WMI.KeyboardInput.SendCtrlWinF24()
        let inputs = [
            key_input(VK_LCONTROL, 0, 0),
            key_input(VK_LWIN, 0, 0),
            key_input(VK_F24, 0, 0),
            key_input(VK_F24, 0, KEYEVENTF_KEYUP),
            key_input(VK_LWIN, 0, KEYEVENTF_KEYUP),
            key_input(VK_LCONTROL, 0, KEYEVENTF_KEYUP),
        ];
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<Input>() as i32,
            )
        };
        if sent == inputs.len() as u32 { 0 } else { -1 }
    }

    // --- Camera (Official SetupAPI device-level enable/disable on GUID_DEVCLASS_CAMERA) ---
    // Reads real Device Manager state without UAC; excludes Windows Hello IR cameras when a
    // standard RGB webcam is present (matching official ControlCenter on YiLong 16X).
    // Toggling attempts direct SetupDiChangeState first (works silently if already elevated),
    // and falls back to on-demand elevation for direct camera toggling.
    fn is_ir_camera_name(name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        if lower.contains("infrared") || lower.contains("windows hello") {
            return true;
        }
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == "ir")
    }

    fn read_dev_string_prop(
        hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
        devinfo: &SP_DEVINFO_DATA,
        prop: windows::Win32::Devices::DeviceAndDriverInstallation::SETUP_DI_REGISTRY_PROPERTY,
    ) -> Option<String> {
        let mut buf = [0u8; 512];
        let mut required = 0u32;
        let ok = unsafe {
            SetupDiGetDeviceRegistryPropertyW(
                hdev,
                devinfo,
                prop,
                None,
                Some(&mut buf),
                Some(&mut required),
            )
        };
        if ok.is_err() || required < 2 {
            return None;
        }
        let u16_len = (required as usize).min(buf.len()) / 2;
        let wide: Vec<u16> = buf[..u16_len * 2]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        if wide.is_empty() {
            None
        } else {
            Some(String::from_utf16_lossy(&wide))
        }
    }

    fn read_dev_config_flags(
        hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
        devinfo: &SP_DEVINFO_DATA,
    ) -> u32 {
        let mut buf = [0u8; 4];
        let mut required = 0u32;
        let ok = unsafe {
            SetupDiGetDeviceRegistryPropertyW(
                hdev,
                devinfo,
                SPDRP_CONFIGFLAGS,
                None,
                Some(&mut buf),
                Some(&mut required),
            )
        };
        if ok.is_ok() && required >= 4 {
            u32::from_le_bytes(buf)
        } else {
            0
        }
    }

    fn enumerate_cameras() -> Option<(
        windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
        Vec<(SP_DEVINFO_DATA, bool, bool)>,
    )> {
        let hdev = unsafe {
            SetupDiGetClassDevsW(
                Some(&GUID_DEVCLASS_CAMERA),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT,
            )
        }
        .ok()?;
        let mut all = Vec::new();
        let mut idx = 0u32;
        loop {
            let mut devinfo = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if unsafe { SetupDiEnumDeviceInfo(hdev, idx, &mut devinfo) }.is_err() {
                break;
            }
            let name = read_dev_string_prop(hdev, &devinfo, SPDRP_FRIENDLYNAME)
                .or_else(|| read_dev_string_prop(hdev, &devinfo, SPDRP_DEVICEDESC))
                .unwrap_or_default();
            let flags = read_dev_config_flags(hdev, &devinfo);
            let enabled = (flags & CONFIGFLAG_DISABLED) == 0;
            let is_ir = is_ir_camera_name(&name);
            all.push((devinfo, is_ir, enabled));
            idx += 1;
        }
        if all.is_empty() {
            let _ = unsafe { SetupDiDestroyDeviceInfoList(hdev) };
            return None;
        }
        let has_non_ir = all.iter().any(|(_, is_ir, _)| !*is_ir);
        if has_non_ir {
            all.retain(|(_, is_ir, _)| !*is_ir);
        }
        Some((hdev, all))
    }

    pub fn get_camera() -> i32 {
        let Some((hdev, targets)) = enumerate_cameras() else {
            return -1;
        };
        let any_enabled = targets.iter().any(|(_, _, en)| *en);
        let _ = unsafe { SetupDiDestroyDeviceInfoList(hdev) };
        if any_enabled { 1 } else { 0 }
    }

    /// Direct SetupDiChangeState without UAC elevation wrapper.
    /// Returns: `0` on success, `-2` if admin elevation is required, `-1` on other failure.
    pub fn set_camera_direct(enabled: bool) -> i32 {
        let Some((hdev, mut targets)) = enumerate_cameras() else {
            return -1;
        };
        let mut rc = 0i32;
        for (devinfo, _, cur_enabled) in &mut targets {
            if *cur_enabled == enabled {
                continue;
            }
            let params = SP_PROPCHANGE_PARAMS {
                ClassInstallHeader: SP_CLASSINSTALL_HEADER {
                    cbSize: std::mem::size_of::<SP_CLASSINSTALL_HEADER>() as u32,
                    InstallFunction: DIF_PROPERTYCHANGE,
                },
                StateChange: if enabled { DICS_ENABLE } else { DICS_DISABLE },
                Scope: DICS_FLAG_GLOBAL,
                HwProfile: 0,
            };
            let set_res = unsafe {
                SetupDiSetClassInstallParamsW(
                    hdev,
                    Some(devinfo as *const SP_DEVINFO_DATA),
                    Some(&params.ClassInstallHeader as *const SP_CLASSINSTALL_HEADER),
                    std::mem::size_of::<SP_PROPCHANGE_PARAMS>() as u32,
                )
            };
            if set_res.is_err() {
                rc = -1;
                break;
            }
            if let Err(err) = unsafe { SetupDiChangeState(hdev, devinfo) } {
                let raw = err.code().0 as u32;
                let win32 = unsafe { GetLastError() }.0;
                if win32 == ERROR_ACCESS_DENIED.0
                    || win32 == ERROR_ELEVATION_REQUIRED_CODE
                    || win32 == ERROR_NOT_IN_ADMIN_GROUP_CODE
                    || (raw & 0xFFFF) == ERROR_ACCESS_DENIED.0
                    || (raw & 0xFFFF) == ERROR_ELEVATION_REQUIRED_CODE
                    || raw == ERROR_NOT_IN_ADMIN_GROUP_CODE
                {
                    rc = -2;
                } else {
                    rc = -1;
                }
                break;
            }
        }
        let _ = unsafe { SetupDiDestroyDeviceInfoList(hdev) };
        rc
    }

    fn run_elevated_camera_helper(enabled: bool) -> i32 {
        let mut exe_buf = [0u16; 1024];
        let len = unsafe { GetModuleFileNameW(None, &mut exe_buf) } as usize;
        if len == 0 || len >= exe_buf.len() {
            return -1;
        }
        let exe_path = String::from_utf16_lossy(&exe_buf[..len]);
        let exe_dir = std::path::Path::new(&exe_path)
            .parent()
            .and_then(|p| p.to_str())
            .unwrap_or("");

        let verb = to_wide("runas");
        let file = to_wide(&exe_path);
        let params = to_wide(if enabled {
            "--set-camera on"
        } else {
            "--set-camera off"
        });
        let dir = to_wide(exe_dir);

        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            lpDirectory: if exe_dir.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(dir.as_ptr())
            },
            nShow: SW_HIDE.0,
            ..Default::default()
        };

        if unsafe { ShellExecuteExW(&mut sei) }.is_err() {
            let err = unsafe { GetLastError() };
            return if err == ERROR_CANCELLED { -3 } else { -1 };
        }
        if sei.hProcess.is_invalid() {
            return -1;
        }
        let _ = unsafe { WaitForSingleObject(sei.hProcess, 15_000) };
        let mut exit_code = 1u32;
        let got_exit = unsafe { GetExitCodeProcess(sei.hProcess, &mut exit_code) }.is_ok();
        let _ = unsafe { CloseHandle(sei.hProcess) };
        if got_exit && exit_code == 0 { 0 } else { -1 }
    }

    /// Returns: `0` on success, `-3` if UAC cancelled, `-1` on error.
    pub fn set_camera(enabled: bool) -> i32 {
        match set_camera_direct(enabled) {
            0 => 0,
            -2 => run_elevated_camera_helper(enabled),
            other => other,
        }
    }

    // --- NumLock (Official: GetKeyState + VK_NUMLOCK toggle) ---
    pub fn get_numlock() -> i32 {
        if (unsafe { GetKeyState(i32::from(VK_NUMLOCK)) } & 1) != 0 {
            1
        } else {
            0
        }
    }

    pub fn set_numlock(enabled: bool) -> i32 {
        let cur = get_numlock() == 1;
        if cur == enabled {
            return 0;
        }
        let inputs = [
            key_input(VK_NUMLOCK, 0x45, KEYEVENTF_EXTENDEDKEY),
            key_input(VK_NUMLOCK, 0x45, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
        ];
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<Input>() as i32,
            )
        };
        if sent == inputs.len() as u32 { 0 } else { -1 }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::{Mutex, OnceLock};

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct CachedUsbCam {
        path: PathBuf,
        vid: String,
        pid: String,
    }

    static UVC_CACHE: OnceLock<Mutex<Vec<CachedUsbCam>>> = OnceLock::new();

    fn uvc_cache() -> &'static Mutex<Vec<CachedUsbCam>> {
        UVC_CACHE.get_or_init(|| Mutex::new(load_uvc_cache_file()))
    }

    fn uvc_cache_file() -> Option<PathBuf> {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(
                    PathBuf::from(xdg)
                        .join("xptera")
                        .join("uvc_usb_devices.txt"),
                );
            }
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join(".config").join("xptera").join("uvc_usb_devices.txt"))
    }

    fn read_trimmed(path: &Path) -> Option<String> {
        let s = fs::read_to_string(path).ok()?;
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    }

    fn load_uvc_cache_file() -> Vec<CachedUsbCam> {
        let Some(file) = uvc_cache_file() else {
            return Vec::new();
        };
        let Ok(content) = fs::read_to_string(file) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for line in content.lines() {
            let mut parts = line.split('\t');
            let (Some(p), Some(vid), Some(pid)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            if !p.is_empty() && !vid.is_empty() && !pid.is_empty() {
                out.push(CachedUsbCam {
                    path: PathBuf::from(p),
                    vid: vid.to_string(),
                    pid: pid.to_string(),
                });
            }
        }
        out
    }

    fn save_uvc_cache_file(entries: &[CachedUsbCam]) {
        let Some(file) = uvc_cache_file() else {
            return;
        };
        if let Some(parent) = file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut text = String::new();
        for e in entries {
            text.push_str(&format!("{}\t{}\t{}\n", e.path.display(), e.vid, e.pid));
        }
        let _ = fs::write(file, text);
    }

    fn cached_entry_still_valid(entry: &CachedUsbCam) -> bool {
        if !entry.path.join("authorized").exists() {
            return false;
        }
        let Some(vid) = read_trimmed(&entry.path.join("idVendor")) else {
            return false;
        };
        let Some(pid) = read_trimmed(&entry.path.join("idProduct")) else {
            return false;
        };
        vid.eq_ignore_ascii_case(&entry.vid) && pid.eq_ignore_ascii_case(&entry.pid)
    }

    pub fn get_bluetooth() -> i32 {
        if let Ok(out) = Command::new("bluetoothctl").arg("show").output() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("Powered:") {
                    return if rest.trim() == "yes" { 1 } else { 0 };
                }
            }
        }
        -1
    }

    pub fn set_bluetooth(enabled: bool) -> i32 {
        let arg = if enabled { "on" } else { "off" };
        if let Ok(st) = Command::new("bluetoothctl").args(["power", arg]).status() {
            if st.success() {
                return 0;
            }
        }
        let rf = if enabled { "unblock" } else { "block" };
        if let Ok(st) = Command::new("rfkill").args([rf, "bluetooth"]).status() {
            if st.success() {
                return 0;
            }
        }
        -1
    }

    fn find_xinput_touchpad_id() -> Option<String> {
        let out = Command::new("xinput")
            .args(["list", "--short"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let lower = line.to_ascii_lowercase();
            if lower.contains("touchpad") || lower.contains("trackpad") {
                if let Some(pos) = line.find("id=") {
                    let id: String = line[pos + 3..]
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if !id.is_empty() {
                        return Some(id);
                    }
                }
            }
        }
        None
    }

    pub fn get_touchpad() -> i32 {
        if let Ok(out) = Command::new("gsettings")
            .args([
                "get",
                "org.gnome.desktop.peripherals.touchpad",
                "send-events",
            ])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                return if text.contains("disabled") { 0 } else { 1 };
            }
        }
        if let Some(id) = find_xinput_touchpad_id() {
            if let Ok(out) = Command::new("xinput").args(["list-props", &id]).output() {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    for line in text.lines() {
                        if line.contains("Device Enabled") {
                            if let Some((_, rhs)) = line.rsplit_once(':') {
                                return if rhs.trim() == "1" { 1 } else { 0 };
                            }
                        }
                    }
                }
            }
        }
        -1
    }

    pub fn set_touchpad(enabled: bool) -> i32 {
        let val = if enabled { "enabled" } else { "disabled" };
        if let Ok(st) = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.peripherals.touchpad",
                "send-events",
                val,
            ])
            .status()
        {
            if st.success() {
                return 0;
            }
        }
        if let Some(id) = find_xinput_touchpad_id() {
            let act = if enabled { "enable" } else { "disable" };
            if let Ok(st) = Command::new("xinput").args([act, &id]).status() {
                if st.success() {
                    return 0;
                }
            }
        }
        -1
    }

    fn find_uvc_usb_devices() -> Vec<PathBuf> {
        let mut devices = Vec::new();
        let mut newly_found = Vec::new();

        // 1. Scan active UVC video interfaces (`bInterfaceClass == 0e`).
        if let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") {
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(cls) = fs::read_to_string(path.join("bInterfaceClass")) else {
                    continue;
                };
                if cls.trim().eq_ignore_ascii_case("0e") {
                    // Interface dir like `1-1:1.0` -> parent USB device `1-1`
                    let name = entry.file_name();
                    let s = name.to_string_lossy();
                    if let Some((dev_id, _)) = s.split_once(':') {
                        let dev_path = PathBuf::from("/sys/bus/usb/devices").join(dev_id);
                        if dev_path.join("authorized").exists() && !devices.contains(&dev_path) {
                            devices.push(dev_path.clone());
                            if let (Some(vid), Some(pid)) = (
                                read_trimmed(&dev_path.join("idVendor")),
                                read_trimmed(&dev_path.join("idProduct")),
                            ) {
                                newly_found.push(CachedUsbCam {
                                    path: dev_path,
                                    vid,
                                    pid,
                                });
                            }
                        }
                    }
                }
            }
        }

        // 2. Merge with cached UVC devices so disabled cameras (`authorized == 0`, whose
        //    interface dirs are removed by the kernel) can still be queried and re-enabled.
        if let Ok(mut cache) = uvc_cache().lock() {
            let mut changed = false;
            for item in newly_found {
                if !cache.contains(&item) {
                    cache.push(item);
                    changed = true;
                }
            }
            for item in cache.iter() {
                if cached_entry_still_valid(item) && !devices.contains(&item.path) {
                    devices.push(item.path.clone());
                }
            }
            if changed {
                save_uvc_cache_file(&cache);
            }
        }

        // 3. Cold-start fallback if camera was already de-authorized before cache existed.
        if devices.is_empty() {
            if let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().contains(':'))
                    {
                        continue;
                    }
                    if read_trimmed(&path.join("authorized")).as_deref() != Some("0") {
                        continue;
                    }
                    let prod = read_trimmed(&path.join("product"))
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if prod.contains("webcam") || prod.contains("camera") {
                        devices.push(path);
                    }
                }
            }
        }

        devices
    }

    pub fn get_camera() -> i32 {
        let devs = find_uvc_usb_devices();
        if !devs.is_empty() {
            let any_auth = devs.iter().any(|d| {
                fs::read_to_string(d.join("authorized"))
                    .map(|s| s.trim() == "1")
                    .unwrap_or(false)
            });
            return if any_auth { 1 } else { 0 };
        }
        if Path::new("/dev/video0").exists() {
            1
        } else {
            -1
        }
    }

    pub fn set_camera_direct(enabled: bool) -> i32 {
        let val = if enabled { "1" } else { "0" };
        let devs = find_uvc_usb_devices();
        if devs.is_empty() {
            return -1;
        }
        for d in &devs {
            if fs::write(d.join("authorized"), val).is_err() {
                return -2;
            }
        }
        0
    }

    pub fn set_camera(enabled: bool) -> i32 {
        match set_camera_direct(enabled) {
            0 => 0,
            -2 => {
                let val = if enabled { "1" } else { "0" };
                let devs = find_uvc_usb_devices();
                let mut cmd = String::new();
                for d in &devs {
                    let p = d.join("authorized");
                    cmd.push_str(&format!("echo {} > '{}'; ", val, p.display()));
                }
                if let Ok(st) = Command::new("pkexec").args(["sh", "-c", &cmd]).status() {
                    return if st.success() {
                        0
                    } else if st.code() == Some(126) {
                        -3
                    } else {
                        -1
                    };
                }
                -1
            }
            other => other,
        }
    }

    pub fn get_numlock() -> i32 {
        let Ok(entries) = fs::read_dir("/sys/class/leds") else {
            return -1;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().ends_with("::numlock") {
                if let Ok(s) = fs::read_to_string(entry.path().join("brightness")) {
                    return if s.trim() == "1" { 1 } else { 0 };
                }
            }
        }
        -1
    }

    fn find_xptera_toggle_numlock_path() -> Option<PathBuf> {
        if let Ok(override_dir) = std::env::var("XPTERA_SYSFS") {
            let p = PathBuf::from(override_dir).join("toggle_numlock");
            if p.exists() {
                return Some(p);
            }
        }
        const GUID_LOWER: &str = "3161c7c3-489f-4074-82ae-538101cce1c2";
        for base in ["/sys/bus/wmi/drivers/xptera-wmi", "/sys/bus/wmi/devices"] {
            if let Ok(entries) = fs::read_dir(base) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.starts_with(GUID_LOWER) {
                        let p = entry.path().join("toggle_numlock");
                        if p.exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
        None
    }

    pub fn set_numlock(enabled: bool) -> i32 {
        let cur = get_numlock();
        if cur < 0 {
            return -1;
        }
        let target = i32::from(enabled);
        if cur == target {
            return 0;
        }
        if let Some(toggle_path) = find_xptera_toggle_numlock_path() {
            if fs::write(&toggle_path, "1").is_ok() {
                for _ in 0..15 {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    if get_numlock() == target {
                        return 0;
                    }
                }
            }
        }
        if let Ok(st) = Command::new("xdotool").args(["key", "Num_Lock"]).status() {
            if st.success() && get_numlock() == target {
                return 0;
            }
        }
        if let Ok(st) = Command::new("ydotool")
            .args(["key", "69:1", "69:0"])
            .status()
        {
            if st.success() && get_numlock() == target {
                return 0;
            }
        }
        -1
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    pub fn get_bluetooth() -> i32 {
        -1
    }
    pub fn set_bluetooth(_: bool) -> i32 {
        -1
    }
    pub fn get_touchpad() -> i32 {
        -1
    }
    pub fn set_touchpad(_: bool) -> i32 {
        -1
    }
    pub fn get_camera() -> i32 {
        -1
    }
    pub fn set_camera(_: bool) -> i32 {
        -1
    }
    pub fn set_camera_direct(_: bool) -> i32 {
        -1
    }
    pub fn get_numlock() -> i32 {
        -1
    }
    pub fn set_numlock(_: bool) -> i32 {
        -1
    }
}

pub use imp::{
    get_bluetooth, get_camera, get_numlock, get_touchpad, set_bluetooth, set_camera_direct,
    set_numlock, set_touchpad,
};
