//! Lightweight cross-platform NumLock state watcher (zero heavy GUI/X11 dependencies):
//! - Windows: `RegisterRawInputDevices` (`RIDEV_INPUTSINK`) on a hidden `HWND_MESSAGE` window
//!   (0% idle CPU, asynchronous, never blocks typing, cleanly unregistered via `RIDEV_REMOVE` on stop).
//! - Linux: `/sys/class/leds/*::numlock/brightness` (works on Wayland, X11, and TTY without root or libX11).

use std::ffi::c_void;

pub type NumLockCallback = extern "C" fn(enabled: bool, user_data: *mut c_void);

#[cfg(target_os = "windows")]
mod imp {
    use super::NumLockCallback;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};

    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_INPUT: u32 = 0x00FF;
    const WM_TIMER: u32 = 0x0113;
    const GWLP_USERDATA: i32 = -21;
    const HWND_MESSAGE: isize = -3;
    const RID_INPUT: u32 = 0x10000003;
    const RIDEV_REMOVE: u32 = 0x00000001;
    const RIDEV_INPUTSINK: u32 = 0x00000100;
    const RIM_TYPEKEYBOARD: u32 = 1;
    const RI_KEY_BREAK: u16 = 0x0001;
    const VK_NUMLOCK: i32 = 0x90;
    const TIMER_ID_CHECK: usize = 1;

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: isize,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: isize,
    }

    #[repr(C)]
    struct RawInputDevice {
        us_usage_page: u16,
        us_usage: u16,
        dw_flags: u32,
        hwnd_target: isize,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RawInputHeader {
        dw_type: u32,
        dw_size: u32,
        h_device: isize,
        w_param: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RawKeyboard {
        make_code: u16,
        flags: u16,
        reserved: u16,
        v_key: u16,
        message: u32,
        extra_information: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RawInputKeyboardPacket {
        header: RawInputHeader,
        keyboard: RawKeyboard,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        hwnd: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
        fn UnregisterClassW(lp_class_name: *const u16, h_instance: isize) -> i32;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: isize,
            h_menu: isize,
            h_instance: isize,
            lp_param: *mut c_void,
        ) -> isize;
        fn DestroyWindow(h_wnd: isize) -> i32;
        fn DefWindowProcW(h_wnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn SetWindowLongPtrW(h_wnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        fn GetWindowLongPtrW(h_wnd: isize, n_index: i32) -> isize;
        fn RegisterRawInputDevices(
            p_raw_input_devices: *const RawInputDevice,
            ui_num_devices: u32,
            cb_size: u32,
        ) -> i32;
        fn GetRawInputData(
            h_raw_input: isize,
            ui_command: u32,
            p_data: *mut c_void,
            pcb_size: *mut u32,
            cb_size_header: u32,
        ) -> u32;
        fn GetKeyState(n_virt_key: i32) -> i16;
        fn SetTimer(h_wnd: isize, n_id_event: usize, u_elapse: u32, lp_timer_func: isize) -> usize;
        fn KillTimer(h_wnd: isize, u_id_event: usize) -> i32;
        fn GetMessageW(lp_msg: *mut Msg, h_wnd: isize, w_msg_filter_min: u32, w_msg_filter_max: u32)
            -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> isize;
        fn PostMessageW(h_wnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn PostQuitMessage(n_exit_code: i32);
    }

    struct WatcherState {
        callback: NumLockCallback,
        user_data: usize,
        last_on: bool,
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: isize,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        match msg {
            WM_INPUT => {
                let mut pkt = RawInputKeyboardPacket::default();
                let mut size = std::mem::size_of::<RawInputKeyboardPacket>() as u32;
                let got = GetRawInputData(
                    l_param,
                    RID_INPUT,
                    (&mut pkt as *mut RawInputKeyboardPacket).cast::<c_void>(),
                    &mut size,
                    std::mem::size_of::<RawInputHeader>() as u32,
                );
                if got != u32::MAX
                    && pkt.header.dw_type == RIM_TYPEKEYBOARD
                    && pkt.keyboard.v_key == VK_NUMLOCK as u16
                    && (pkt.keyboard.flags & RI_KEY_BREAK) == 0
                {
                    let _ = SetTimer(hwnd, TIMER_ID_CHECK, 30, 0);
                }
                DefWindowProcW(hwnd, msg, w_param, l_param)
            }
            WM_TIMER if w_param == TIMER_ID_CHECK => {
                let _ = KillTimer(hwnd, TIMER_ID_CHECK);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WatcherState;
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    let now_on = (GetKeyState(VK_NUMLOCK) & 1) != 0;
                    if now_on != st.last_on {
                        st.last_on = now_on;
                        (st.callback)(now_on, st.user_data as *mut c_void);
                    }
                }
                0
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                let rid = RawInputDevice {
                    us_usage_page: 0x01,
                    us_usage: 0x06,
                    dw_flags: RIDEV_REMOVE,
                    hwnd_target: 0,
                };
                let _ = RegisterRawInputDevices(
                    &rid,
                    1,
                    std::mem::size_of::<RawInputDevice>() as u32,
                );
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w_param, l_param),
        }
    }

    pub struct XPteraNumLockWatcher {
        hwnd: AtomicIsize,
        join: Option<JoinHandle<()>>,
    }

    pub fn start(
        callback: Option<NumLockCallback>,
        user_data: *mut c_void,
    ) -> *mut XPteraNumLockWatcher {
        let Some(cb) = callback else {
            return ptr::null_mut();
        };
        let ud = user_data as usize;
        let (tx, rx) = mpsc::channel::<isize>();

        let join = thread::Builder::new()
            .name("xptera-numlock".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(ptr::null());
                let cls_name: Vec<u16> = "XPTERA_NumLockRawInputClass\0".encode_utf16().collect();
                let wc = WndClassExW {
                    cb_size: std::mem::size_of::<WndClassExW>() as u32,
                    style: 0,
                    lpfn_wnd_proc: Some(wnd_proc),
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance: hinst,
                    h_icon: 0,
                    h_cursor: 0,
                    hbr_background: 0,
                    lpsz_menu_name: ptr::null(),
                    lpsz_class_name: cls_name.as_ptr(),
                    h_icon_sm: 0,
                };
                let _ = RegisterClassExW(&wc);

                let hwnd = CreateWindowExW(
                    0,
                    cls_name.as_ptr(),
                    ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    0,
                    hinst,
                    ptr::null_mut(),
                );
                if hwnd == 0 {
                    let _ = tx.send(0);
                    return;
                }

                let mut state = Box::new(WatcherState {
                    callback: cb,
                    user_data: ud,
                    last_on: (GetKeyState(VK_NUMLOCK) & 1) != 0,
                });
                let state_ptr = (&mut *state) as *mut WatcherState;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

                let rid = RawInputDevice {
                    us_usage_page: 0x01,
                    us_usage: 0x06,
                    dw_flags: RIDEV_INPUTSINK,
                    hwnd_target: hwnd,
                };
                if RegisterRawInputDevices(
                    &rid,
                    1,
                    std::mem::size_of::<RawInputDevice>() as u32,
                ) == 0
                {
                    let _ = DestroyWindow(hwnd);
                    let _ = UnregisterClassW(cls_name.as_ptr(), hinst);
                    let _ = tx.send(0);
                    return;
                }

                let _ = tx.send(hwnd);

                let mut msg = Msg::default();
                while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = UnregisterClassW(cls_name.as_ptr(), hinst);
            })
            .ok();

        let hwnd = rx.recv().unwrap_or(0);
        if hwnd == 0 {
            if let Some(j) = join {
                let _ = j.join();
            }
            return ptr::null_mut();
        }

        Box::into_raw(Box::new(XPteraNumLockWatcher {
            hwnd: AtomicIsize::new(hwnd),
            join,
        }))
    }

    pub unsafe fn stop(handle: *mut XPteraNumLockWatcher) {
        if handle.is_null() {
            return;
        }
        let mut w = Box::from_raw(handle);
        let hwnd = w.hwnd.swap(0, Ordering::SeqCst);
        if hwnd != 0 {
            let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        if let Some(j) = w.join.take() {
            let _ = j.join();
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::NumLockCallback;
    use std::ffi::c_void;
    use std::fs;
    use std::path::PathBuf;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    fn find_numlock_led() -> Option<PathBuf> {
        let entries = fs::read_dir("/sys/class/leds").ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().ends_with("::numlock") {
                let p = entry.path().join("brightness");
                if p.exists() {
                    return Some(p);
                }
            }
        }
        None
    }

    fn read_led(path: &PathBuf) -> Option<bool> {
        let raw = fs::read_to_string(path).ok()?;
        Some(raw.trim() != "0")
    }

    pub struct XPteraNumLockWatcher {
        stop: Arc<AtomicBool>,
        join: Option<JoinHandle<()>>,
    }

    pub fn start(
        callback: Option<NumLockCallback>,
        user_data: *mut c_void,
    ) -> *mut XPteraNumLockWatcher {
        let Some(cb) = callback else {
            return ptr::null_mut();
        };
        let ud = user_data as usize;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        let join = thread::Builder::new()
            .name("xptera-numlock".into())
            .spawn(move || {
                let mut led_path = find_numlock_led();
                let mut last_state = led_path.as_ref().and_then(read_led);
                while !stop_flag.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(160));
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    if led_path.is_none() {
                        led_path = find_numlock_led();
                        last_state = led_path.as_ref().and_then(read_led);
                        continue;
                    }
                    let Some(ref p) = led_path else { continue };
                    match read_led(p) {
                        Some(now_on) => {
                            if let Some(prev) = last_state {
                                if now_on != prev {
                                    last_state = Some(now_on);
                                    cb(now_on, ud as *mut c_void);
                                }
                            } else {
                                last_state = Some(now_on);
                            }
                        }
                        None => {
                            led_path = None;
                        }
                    }
                }
            })
            .ok();

        Box::into_raw(Box::new(XPteraNumLockWatcher { stop, join }))
    }

    pub unsafe fn stop(handle: *mut XPteraNumLockWatcher) {
        if handle.is_null() {
            return;
        }
        let mut w = Box::from_raw(handle);
        w.stop.store(true, Ordering::Relaxed);
        if let Some(j) = w.join.take() {
            let _ = j.join();
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    use super::NumLockCallback;
    use std::ffi::c_void;
    use std::ptr;

    pub struct XPteraNumLockWatcher;

    pub fn start(
        _callback: Option<NumLockCallback>,
        _user_data: *mut c_void,
    ) -> *mut XPteraNumLockWatcher {
        ptr::null_mut()
    }

    pub unsafe fn stop(_handle: *mut XPteraNumLockWatcher) {}
}

pub use imp::{start, stop, XPteraNumLockWatcher};
