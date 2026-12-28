//! Event-driven OS hardware, display & power-source watcher (zero polling, 0% idle CPU):
//! - Windows:
//!   - Bluetooth: native WinRT `Windows.Devices.Radios.Radio::StateChanged`
//!   - TouchPad: `RegNotifyChangeKeyValue` on `HKCU\...\PrecisionTouchPad\Status`
//!   - ICC profile: `RegNotifyChangeKeyValue` on `HKCU\...\ICM\ProfileAssociations\Display`
//!   - Power source (AC/Battery): `PowerSettingRegisterNotification` (`GUID_ACDC_POWER_SOURCE`)
//! - Linux:
//!   - Bluetooth: kernel `/dev/rfkill` event stream via `poll()` (zero external processes)
//!   - Power source (AC/Battery): `NETLINK_KOBJECT_UEVENT` (`power_supply`) via `poll()`

use std::ffi::c_void;

pub const SYS_EVENT_BLUETOOTH: u32 = 1;
#[allow(dead_code)]
pub const SYS_EVENT_TOUCHPAD: u32 = 2;
#[allow(dead_code)]
pub const SYS_EVENT_CAMERA: u32 = 3;
#[allow(dead_code)]
pub const SYS_EVENT_ICC: u32 = 4;
pub const SYS_EVENT_POWER: u32 = 5;
#[allow(dead_code)]
pub const SYS_EVENT_POWER_RESUME: u32 = 6;

pub type SysEventCallback = extern "C" fn(kind: u32, value: i32, user_data: *mut c_void);

#[cfg(target_os = "windows")]
mod imp {
    use super::{
        SysEventCallback, SYS_EVENT_BLUETOOTH, SYS_EVENT_ICC, SYS_EVENT_POWER, SYS_EVENT_TOUCHPAD,
    };
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use windows::core::{IInspectable, GUID, PCWSTR};
    use windows::Devices::Radios::{Radio, RadioKind, RadioState};
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WIN32_ERROR};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Power::{
        PowerSettingRegisterNotification, PowerSettingUnregisterNotification,
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_POWERSETTINGCHANGE};

    // winnt.h GUID_ACDC_POWER_SOURCE {5D3E9A59-E9D5-4B00-A6BD-FF34FF516548}
    const GUID_ACDC_POWER_SOURCE: GUID = GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548);

    struct PowerNotifyCtx {
        callback: SysEventCallback,
        user_raw: usize,
        active: Arc<AtomicBool>,
    }

    unsafe extern "system" fn power_setting_cb(
        context: *const c_void,
        event_type: u32,
        setting: *const c_void,
    ) -> u32 {
        if event_type != PBT_POWERSETTINGCHANGE || context.is_null() || setting.is_null() {
            return 0;
        }
        let ctx = &*(context as *const PowerNotifyCtx);
        if !ctx.active.load(Ordering::Acquire) {
            return 0;
        }
        let pbs = &*(setting as *const POWERBROADCAST_SETTING);
        if pbs.DataLength >= 4 {
            let raw = std::ptr::read_unaligned(pbs.Data.as_ptr() as *const u32);
            let ac_online = if raw == 0 { 1 } else { 0 };
            (ctx.callback)(SYS_EVENT_POWER, ac_online, ctx.user_raw as *mut c_void);
        }
        0
    }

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

                // 4. AC/Battery power-source notification (fires even when GUI is minimized/in --tray)
                let pwr_active = Arc::new(AtomicBool::new(true));
                let pwr_ctx = Box::into_raw(Box::new(PowerNotifyCtx {
                    callback,
                    user_raw,
                    active: Arc::clone(&pwr_active),
                }));
                let mut pwr_sub = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
                    Callback: Some(power_setting_cb),
                    Context: pwr_ctx as *mut c_void,
                };
                let mut pwr_raw_handle: *mut c_void = std::ptr::null_mut();
                let pwr_registered = unsafe {
                    PowerSettingRegisterNotification(
                        &GUID_ACDC_POWER_SOURCE,
                        DEVICE_NOTIFY_CALLBACK,
                        HANDLE((&mut pwr_sub as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast::<c_void>()),
                        &mut pwr_raw_handle,
                    )
                } == WIN32_ERROR(0);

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

                pwr_active.store(false, Ordering::Release);
                if pwr_registered && !pwr_raw_handle.is_null() {
                    let _ = unsafe { PowerSettingUnregisterNotification(HPOWERNOTIFY(pwr_raw_handle as isize)) };
                }
                unsafe { drop(Box::from_raw(pwr_ctx)) };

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
    use super::{
        SysEventCallback, SYS_EVENT_BLUETOOTH, SYS_EVENT_CAMERA, SYS_EVENT_POWER,
        SYS_EVENT_POWER_RESUME, SYS_EVENT_TOUCHPAD,
    };
    use std::ffi::c_void;
    use std::fs::OpenOptions;
    use std::io::Read;
    use std::os::unix::io::AsRawFd;
    use std::process::{Child, Command, Stdio};
    use std::thread::{self, JoinHandle};

    const POLLIN: i16 = 0x0001;
    const POLLHUP: i16 = 0x0010;
    const POLLERR: i16 = 0x0008;
    const RFKILL_TYPE_BLUETOOTH: u8 = 2;
    const AF_NETLINK: i32 = 16;
    const SOCK_RAW: i32 = 3;
    const SOCK_NONBLOCK: i32 = 0o4000;
    const NETLINK_KOBJECT_UEVENT: i32 = 15;
    const F_GETFL: i32 = 3;
    const F_SETFL: i32 = 4;
    const O_NONBLOCK: i32 = 0o4000;

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    #[repr(C)]
    struct SockAddrNl {
        nl_family: u16,
        nl_pad: u16,
        nl_pid: u32,
        nl_groups: u32,
    }

    extern "C" {
        fn pipe(fds: *mut i32) -> i32;
        fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
        fn read(fd: i32, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: i32, buf: *const c_void, count: usize) -> isize;
        fn close(fd: i32) -> i32;
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
        fn socket(domain: i32, ty: i32, protocol: i32) -> i32;
        fn bind(sockfd: i32, addr: *const SockAddrNl, addrlen: u32) -> i32;
        fn recv(sockfd: i32, buf: *mut c_void, len: usize, flags: i32) -> isize;
    }

    pub struct SysWatcher {
        stop_write_fd: i32,
        thread: Option<JoinHandle<()>>,
    }

    struct LinePipe {
        child: Child,
        fd: i32,
        buf: Vec<u8>,
    }

    impl LinePipe {
        fn spawn(prog: &str, args: &[&str]) -> Option<Self> {
            let child = Command::new(prog)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let fd = child.stdout.as_ref()?.as_raw_fd();
            unsafe {
                let flags = fcntl(fd, F_GETFL);
                if flags >= 0 {
                    fcntl(fd, F_SETFL, flags | O_NONBLOCK);
                }
            }
            Some(Self {
                child,
                fd,
                buf: Vec::with_capacity(512),
            })
        }

        /// Drain available bytes and invoke `on_line` for each completed line.
        /// Returns `false` if the child exited (EOF/error).
        fn drain_lines<F: FnMut(&str)>(&mut self, mut on_line: F) -> bool {
            let mut chunk = [0u8; 1024];
            loop {
                let n = unsafe { read(self.fd, chunk.as_mut_ptr().cast::<c_void>(), chunk.len()) };
                if n > 0 {
                    self.buf.extend_from_slice(&chunk[..n as usize]);
                    while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
                        let line_bytes: Vec<u8> = self.buf.drain(..=pos).collect();
                        let line = String::from_utf8_lossy(&line_bytes);
                        on_line(line.trim());
                    }
                    if self.buf.len() > 8192 {
                        self.buf.clear();
                    }
                } else if n == 0 {
                    return false;
                } else {
                    // EAGAIN / EWOULDBLOCK
                    return true;
                }
            }
        }

        fn terminate(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn open_uevent_fd() -> Option<i32> {
        let fd = unsafe { socket(AF_NETLINK, SOCK_RAW | SOCK_NONBLOCK, NETLINK_KOBJECT_UEVENT) };
        if fd < 0 {
            return None;
        }
        let addr = SockAddrNl {
            nl_family: AF_NETLINK as u16,
            nl_pad: 0,
            nl_pid: 0,
            nl_groups: 1,
        };
        let ok = unsafe {
            bind(
                fd,
                &addr as *const SockAddrNl,
                std::mem::size_of::<SockAddrNl>() as u32,
            )
        };
        if ok != 0 {
            unsafe { close(fd) };
            return None;
        }
        Some(fd)
    }

    fn bytes_contain(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    pub fn start(callback: SysEventCallback, user_data: *mut c_void) -> Option<Box<SysWatcher>> {
        let mut rfkill = OpenOptions::new().read(true).open("/dev/rfkill").ok();
        let uevent_fd = open_uevent_fd();
        let mut bt_mon = LinePipe::spawn("gdbus", &["monitor", "--system", "--dest", "org.bluez"]);
        let mut tp_mon = LinePipe::spawn(
            "gsettings",
            &[
                "monitor",
                "org.gnome.desktop.peripherals.touchpad",
                "send-events",
            ],
        );
        let mut sleep_mon = LinePipe::spawn(
            "gdbus",
            &[
                "monitor",
                "--system",
                "--dest",
                "org.freedesktop.login1",
                "--object-path",
                "/org/freedesktop/login1",
            ],
        );

        if rfkill.is_none()
            && uevent_fd.is_none()
            && bt_mon.is_none()
            && tp_mon.is_none()
            && sleep_mon.is_none()
        {
            return None;
        }
        let mut pipe_fds = [0i32; 2];
        if unsafe { pipe(pipe_fds.as_mut_ptr()) } != 0 {
            if let Some(fd) = uevent_fd {
                unsafe { close(fd) };
            }
            if let Some(ref mut p) = bt_mon {
                p.terminate();
            }
            if let Some(ref mut p) = tp_mon {
                p.terminate();
            }
            if let Some(ref mut p) = sleep_mon {
                p.terminate();
            }
            return None;
        }
        let stop_read_fd = pipe_fds[0];
        let stop_write_fd = pipe_fds[1];
        let user_raw = user_data as usize;

        let thread = thread::Builder::new()
            .name("xptera-syswatch".into())
            .spawn(move || {
                let mut fds = vec![PollFd {
                    fd: stop_read_fd,
                    events: POLLIN,
                    revents: 0,
                }];
                let rf_slot = rfkill.as_ref().map(|f| {
                    let idx = fds.len();
                    fds.push(PollFd {
                        fd: f.as_raw_fd(),
                        events: POLLIN,
                        revents: 0,
                    });
                    idx
                });
                let uev_slot = uevent_fd.map(|fd| {
                    let idx = fds.len();
                    fds.push(PollFd {
                        fd,
                        events: POLLIN,
                        revents: 0,
                    });
                    idx
                });
                let bt_slot = bt_mon.as_ref().map(|p| {
                    let idx = fds.len();
                    fds.push(PollFd {
                        fd: p.fd,
                        events: POLLIN,
                        revents: 0,
                    });
                    idx
                });
                let tp_slot = tp_mon.as_ref().map(|p| {
                    let idx = fds.len();
                    fds.push(PollFd {
                        fd: p.fd,
                        events: POLLIN,
                        revents: 0,
                    });
                    idx
                });
                let sleep_slot = sleep_mon.as_ref().map(|p| {
                    let idx = fds.len();
                    fds.push(PollFd {
                        fd: p.fd,
                        events: POLLIN,
                        revents: 0,
                    });
                    idx
                });

                let mut rf_buf = [0u8; 8];
                let mut uev_buf = [0u8; 4096];
                loop {
                    for p in &mut fds {
                        p.revents = 0;
                    }
                    let n = unsafe { poll(fds.as_mut_ptr(), fds.len(), -1) };
                    if n <= 0 || (fds[0].revents & POLLIN) != 0 {
                        break;
                    }
                    if let (Some(idx), Some(ref mut rf)) = (rf_slot, &mut rfkill) {
                        if (fds[idx].revents & POLLIN) != 0 {
                            if rf.read_exact(&mut rf_buf).is_err() {
                                fds[idx].fd = -1;
                            } else {
                                let rf_type = rf_buf[4];
                                let soft = rf_buf[6];
                                let hard = rf_buf[7];
                                if rf_type == RFKILL_TYPE_BLUETOOTH {
                                    let val = if soft == 0 && hard == 0 { 1 } else { 0 };
                                    callback(SYS_EVENT_BLUETOOTH, val, user_raw as *mut c_void);
                                }
                            }
                        }
                    }
                    if let (Some(idx), Some(fd)) = (uev_slot, uevent_fd) {
                        if (fds[idx].revents & POLLIN) != 0 {
                            loop {
                                let rd = unsafe {
                                    recv(fd, uev_buf.as_mut_ptr().cast::<c_void>(), uev_buf.len(), 0)
                                };
                                if rd <= 0 {
                                    break;
                                }
                                let pkt = &uev_buf[..rd as usize];
                                if bytes_contain(pkt, b"SUBSYSTEM=power_supply") {
                                    let val = if bytes_contain(pkt, b"POWER_SUPPLY_ONLINE=1") {
                                        1
                                    } else if bytes_contain(pkt, b"POWER_SUPPLY_ONLINE=0") {
                                        0
                                    } else {
                                        -1
                                    };
                                    callback(SYS_EVENT_POWER, val, user_raw as *mut c_void);
                                } else if bytes_contain(pkt, b"SUBSYSTEM=video4linux")
                                    && (bytes_contain(pkt, b"ACTION=add")
                                        || bytes_contain(pkt, b"ACTION=remove"))
                                {
                                    callback(SYS_EVENT_CAMERA, -1, user_raw as *mut c_void);
                                }
                            }
                        }
                    }
                    if let (Some(idx), Some(ref mut mon)) = (bt_slot, &mut bt_mon) {
                        if (fds[idx].revents & (POLLIN | POLLHUP | POLLERR)) != 0 {
                            let alive = mon.drain_lines(|line| {
                                if line.contains("org.bluez.Adapter1") {
                                    if line.contains("'Powered': <true>") {
                                        callback(SYS_EVENT_BLUETOOTH, 1, user_raw as *mut c_void);
                                    } else if line.contains("'Powered': <false>") {
                                        callback(SYS_EVENT_BLUETOOTH, 0, user_raw as *mut c_void);
                                    }
                                }
                            });
                            if !alive || (fds[idx].revents & (POLLHUP | POLLERR)) != 0 {
                                fds[idx].fd = -1;
                            }
                        }
                    }
                    if let (Some(idx), Some(ref mut mon)) = (tp_slot, &mut tp_mon) {
                        if (fds[idx].revents & (POLLIN | POLLHUP | POLLERR)) != 0 {
                            let alive = mon.drain_lines(|line| {
                                if line.contains("disabled") {
                                    callback(SYS_EVENT_TOUCHPAD, 0, user_raw as *mut c_void);
                                } else if line.contains("enabled") {
                                    callback(SYS_EVENT_TOUCHPAD, 1, user_raw as *mut c_void);
                                }
                            });
                            if !alive || (fds[idx].revents & (POLLHUP | POLLERR)) != 0 {
                                fds[idx].fd = -1;
                            }
                        }
                    }
                    if let (Some(idx), Some(ref mut mon)) = (sleep_slot, &mut sleep_mon) {
                        if (fds[idx].revents & (POLLIN | POLLHUP | POLLERR)) != 0 {
                            let alive = mon.drain_lines(|line| {
                                if line.contains("PrepareForSleep") && line.contains("(false,)") {
                                    callback(SYS_EVENT_POWER_RESUME, 0, user_raw as *mut c_void);
                                }
                            });
                            if !alive || (fds[idx].revents & (POLLHUP | POLLERR)) != 0 {
                                fds[idx].fd = -1;
                            }
                        }
                    }
                }
                if let Some(ref mut p) = bt_mon {
                    p.terminate();
                }
                if let Some(ref mut p) = tp_mon {
                    p.terminate();
                }
                if let Some(ref mut p) = sleep_mon {
                    p.terminate();
                }
                if let Some(fd) = uevent_fd {
                    unsafe { close(fd) };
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
