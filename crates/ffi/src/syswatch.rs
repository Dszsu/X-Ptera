//! Event-driven OS hardware & display state watcher (zero polling, 0% idle CPU):
//! - Windows:
//!   - Bluetooth: native WinRT `Windows.Devices.Radios.Radio::StateChanged`
//!   - TouchPad: `RegNotifyChangeKeyValue` on `HKCU\...\PrecisionTouchPad\Status`
//!   - ICC profile: `RegNotifyChangeKeyValue` on `HKCU\...\ICM\ProfileAssociations\Display`
//! - Linux:
//!   - Bluetooth: kernel `/dev/rfkill` event stream via `poll()` (zero external processes)

use std::ffi::c_void;

pub const SYS_EVENT_BLUETOOTH: u32 = 1;
#[allow(dead_code)]
pub const SYS_EVENT_TOUCHPAD: u32 = 2;
#[allow(dead_code)]
pub const SYS_EVENT_CAMERA: u32 = 3;
#[allow(dead_code)]
pub const SYS_EVENT_ICC: u32 = 4;

pub type SysEventCallback = extern "C" fn(kind: u32, value: i32, user_data: *mut c_void);

#[cfg(target_os = "windows")]
mod imp {
    use super::{SysEventCallback, SYS_EVENT_BLUETOOTH, SYS_EVENT_ICC, SYS_EVENT_TOUCHPAD};
    use std::ffi::c_void;
    use std::thread::{self, JoinHandle};
    use windows::core::{IInspectable, PCWSTR};
    use windows::Devices::Radios::{Radio, RadioKind, RadioState};
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE,
    };

    pub struct SysWatcher {
        stop_event: isize,
        thread: Option<JoinHandle<()>>,
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_notify_key(root: HKEY, subkey: &str) -> Option<HKEY> {
        let wide = to_wide(subkey);
        let mut hkey = HKEY::default();
        let err = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(wide.as_ptr()),
                Some(0),
                KEY_NOTIFY,
                &mut hkey,
            )
        };
        if err.is_ok() { Some(hkey) } else { None }
    }

    pub fn start(callback: SysEventCallback, user_data: *mut c_void) -> Option<Box<SysWatcher>> {
        let stop_handle = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
        let stop_raw = stop_handle.0 as isize;
        let user_raw = user_data as usize;

        let thread = thread::Builder::new()
            .name("xptera-syswatch".into())
            .spawn(move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();

                // 1. Bluetooth native WinRT Radio::StateChanged subscription
                let mut bt_sub: Option<(Radio, i64)> = None;
                if let Ok(op) = Radio::GetRadiosAsync() {
                    if let Ok(radios) = op.join() {
                        if let Ok(len) = radios.Size() {
                            for i in 0..len {
                                if let Ok(radio) = radios.GetAt(i) {
                                    if radio.Kind().ok() == Some(RadioKind::Bluetooth) {
                                        let handler = TypedEventHandler::<Radio, IInspectable>::new(
                                            move |sender, _| {
                                                if let Some(r) = sender.as_ref() {
                                                    if let Ok(st) = r.State() {
                                                        let val = if st == RadioState::On { 1 } else { 0 };
                                                        callback(
                                                            SYS_EVENT_BLUETOOTH,
                                                            val,
                                                            user_raw as *mut c_void,
                                                        );
                                                    }
                                                }
                                                Ok(())
                                            },
                                        );
                                        if let Ok(token) = radio.StateChanged(&handler) {
                                            bt_sub = Some((radio, token));
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }

                // 2. TouchPad registry change notification (instant, 0% CPU)
                let (tp_key, tp_subtree) =
                    if let Some(k) = open_notify_key(
                        HKEY_CURRENT_USER,
                        r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad\Status",
                    ) {
                        (Some(k), false)
                    } else if let Some(k) = open_notify_key(
                        HKEY_CURRENT_USER,
                        r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad",
                    ) {
                        (Some(k), true)
                    } else {
                        (None, false)
                    };
                let tp_event = tp_key.and_then(|_| {
                    unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok()
                });
                let arm_tp = |k: HKEY, ev: HANDLE| {
                    let _ = unsafe {
                        RegNotifyChangeKeyValue(
                            k,
                            tp_subtree,
                            REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                            Some(ev),
                            true,
                        )
                    };
                };
                if let (Some(k), Some(ev)) = (tp_key, tp_event) {
                    arm_tp(k, ev);
                }

                // 3. ICC color profile association registry notification (both per-user & system-wide)
                let icm_user_key = open_notify_key(
                    HKEY_CURRENT_USER,
                    r"Software\Microsoft\Windows NT\CurrentVersion\ICM\ProfileAssociations\Display",
                )
                .or_else(|| {
                    open_notify_key(
                        HKEY_CURRENT_USER,
                        r"Software\Microsoft\Windows NT\CurrentVersion\ICM\ProfileAssociations",
                    )
                });
                let icm_user_event = icm_user_key.and_then(|_| {
                    unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok()
                });
                let icm_sys_key = open_notify_key(
                    HKEY_LOCAL_MACHINE,
                    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e96e-e325-11ce-bfc1-08002be10318}",
                );
                let icm_sys_event = icm_sys_key.and_then(|_| {
                    unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok()
                });
                let arm_icm = |k: HKEY, ev: HANDLE| {
                    let _ = unsafe {
                        RegNotifyChangeKeyValue(
                            k,
                            true,
                            REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                            Some(ev),
                            true,
                        )
                    };
                };
                if let (Some(k), Some(ev)) = (icm_user_key, icm_user_event) {
                    arm_icm(k, ev);
                }
                if let (Some(k), Some(ev)) = (icm_sys_key, icm_sys_event) {
                    arm_icm(k, ev);
                }

                // Build wait handle table: [stop_event, tp_event?, icm_user_event?, icm_sys_event?]
                let mut handles: Vec<HANDLE> = vec![HANDLE(stop_raw as *mut c_void)];
                let tp_slot = if let Some(ev) = tp_event {
                    let idx = handles.len() as u32;
                    handles.push(ev);
                    Some(idx)
                } else {
                    None
                };
                let icm_user_slot = if let Some(ev) = icm_user_event {
                    let idx = handles.len() as u32;
                    handles.push(ev);
                    Some(idx)
                } else {
                    None
                };
                let icm_sys_slot = if let Some(ev) = icm_sys_event {
                    let idx = handles.len() as u32;
                    handles.push(ev);
                    Some(idx)
                } else {
                    None
                };

                loop {
                    let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                    if wait == WAIT_OBJECT_0 {
                        break;
                    }
                    let idx = wait.0.wrapping_sub(WAIT_OBJECT_0.0);
                    if Some(idx) == tp_slot {
                        let val = crate::sysctrl::get_touchpad();
                        callback(SYS_EVENT_TOUCHPAD, val, user_raw as *mut c_void);
                        if let (Some(k), Some(ev)) = (tp_key, tp_event) {
                            arm_tp(k, ev);
                        }
                    } else if Some(idx) == icm_user_slot {
                        callback(SYS_EVENT_ICC, 0, user_raw as *mut c_void);
                        if let (Some(k), Some(ev)) = (icm_user_key, icm_user_event) {
                            arm_icm(k, ev);
                        }
                    } else if Some(idx) == icm_sys_slot {
                        callback(SYS_EVENT_ICC, 0, user_raw as *mut c_void);
                        if let (Some(k), Some(ev)) = (icm_sys_key, icm_sys_event) {
                            arm_icm(k, ev);
                        }
                    } else {
                        break;
                    }
                }

                if let Some((radio, token)) = bt_sub {
                    let _ = radio.RemoveStateChanged(token);
                }
                if let Some(k) = tp_key {
                    let _ = unsafe { RegCloseKey(k) };
                }
                if let Some(ev) = tp_event {
                    let _ = unsafe { CloseHandle(ev) };
                }
                if let Some(k) = icm_user_key {
                    let _ = unsafe { RegCloseKey(k) };
                }
                if let Some(ev) = icm_user_event {
                    let _ = unsafe { CloseHandle(ev) };
                }
                if let Some(k) = icm_sys_key {
                    let _ = unsafe { RegCloseKey(k) };
                }
                if let Some(ev) = icm_sys_event {
                    let _ = unsafe { CloseHandle(ev) };
                }
                if com_ok {
                    unsafe { CoUninitialize() };
                }
            })
            .ok()?;

        Some(Box::new(SysWatcher {
            stop_event: stop_raw,
            thread: Some(thread),
        }))
    }

    pub fn stop(mut watcher: Box<SysWatcher>) {
        let stop_h = HANDLE(watcher.stop_event as *mut c_void);
        let _ = unsafe { SetEvent(stop_h) };
        if let Some(handle) = watcher.thread.take() {
            let _ = handle.join();
        }
        let _ = unsafe { CloseHandle(stop_h) };
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{SysEventCallback, SYS_EVENT_BLUETOOTH};
    use std::ffi::c_void;
    use std::fs::OpenOptions;
    use std::io::Read;
    use std::os::unix::io::AsRawFd;
    use std::thread::{self, JoinHandle};

    const POLLIN: i16 = 0x0001;
    const RFKILL_TYPE_BLUETOOTH: u8 = 2;

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    extern "C" {
        fn pipe(fds: *mut i32) -> i32;
        fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
        fn write(fd: i32, buf: *const c_void, count: usize) -> isize;
        fn close(fd: i32) -> i32;
    }

    pub struct SysWatcher {
        stop_write_fd: i32,
        thread: Option<JoinHandle<()>>,
    }

    pub fn start(callback: SysEventCallback, user_data: *mut c_void) -> Option<Box<SysWatcher>> {
        let mut rfkill = OpenOptions::new().read(true).open("/dev/rfkill").ok()?;
        let mut pipe_fds = [0i32; 2];
        if unsafe { pipe(pipe_fds.as_mut_ptr()) } != 0 {
            return None;
        }
        let stop_read_fd = pipe_fds[0];
        let stop_write_fd = pipe_fds[1];
        let user_raw = user_data as usize;

        let thread = thread::Builder::new()
            .name("xptera-syswatch".into())
            .spawn(move || {
                let rf_fd = rfkill.as_raw_fd();
                let mut fds = [
                    PollFd { fd: stop_read_fd, events: POLLIN, revents: 0 },
                    PollFd { fd: rf_fd, events: POLLIN, revents: 0 },
                ];
                let mut buf = [0u8; 8];
                loop {
                    fds[0].revents = 0;
                    fds[1].revents = 0;
                    let n = unsafe { poll(fds.as_mut_ptr(), 2, -1) };
                    if n <= 0 || (fds[0].revents & POLLIN) != 0 {
                        break;
                    }
                    if (fds[1].revents & POLLIN) != 0 {
                        if rfkill.read_exact(&mut buf).is_err() {
                            break;
                        }
                        let rf_type = buf[4];
                        let soft = buf[6];
                        let hard = buf[7];
                        if rf_type == RFKILL_TYPE_BLUETOOTH {
                            let val = if soft == 0 && hard == 0 { 1 } else { 0 };
                            callback(SYS_EVENT_BLUETOOTH, val, user_raw as *mut c_void);
                        }
                    }
                }
                unsafe { close(stop_read_fd) };
            })
            .ok()?;

        Some(Box::new(SysWatcher {
            stop_write_fd,
            thread: Some(thread),
        }))
    }

    pub fn stop(mut watcher: Box<SysWatcher>) {
        let byte: u8 = 1;
        unsafe {
            write(watcher.stop_write_fd, (&byte as *const u8).cast::<c_void>(), 1);
            close(watcher.stop_write_fd);
        }
        if let Some(handle) = watcher.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    use super::SysEventCallback;
    use std::ffi::c_void;

    pub struct SysWatcher;

    pub fn start(_: SysEventCallback, _: *mut c_void) -> Option<Box<SysWatcher>> {
        None
    }

    pub fn stop(_: Box<SysWatcher>) {}
}

pub use imp::{start, stop, SysWatcher};
