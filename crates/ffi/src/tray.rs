//! Lightweight cross-platform system tray:
//! - Windows: `tauri-apps/tray-icon` (native Win32 `Shell_NotifyIconW` + `muda` Unicode menu)
//! - Linux: `ksni` (pure-Rust D-Bus StatusNotifierItem on background thread, zero GTK / zero Qt6Widgets)

use std::ffi::c_void;

pub const TRAY_ACTION_TOGGLE: i32 = 0;
pub const TRAY_ACTION_SHOW: i32 = 1;
pub const TRAY_ACTION_QUIET: i32 = 2;
pub const TRAY_ACTION_BALANCED: i32 = 3;
pub const TRAY_ACTION_PERFORMANCE: i32 = 4;
pub const TRAY_ACTION_CUSTOM: i32 = 5;
pub const TRAY_ACTION_QUICK_COOL: i32 = 6;
pub const TRAY_ACTION_QUIT: i32 = 7;

pub type TrayCallback = extern "C" fn(action: i32, user_data: *mut c_void);

#[derive(Clone, Copy)]
struct SendUserData(usize);

impl SendUserData {
    fn new(ptr: *mut c_void) -> Self {
        Self(ptr as usize)
    }
    fn as_ptr(self) -> *mut c_void {
        self.0 as *mut c_void
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Yl16xTrayHandle {
        _tray: TrayIcon,
        alive: Arc<AtomicBool>,
    }

    impl Drop for Yl16xTrayHandle {
        fn drop(&mut self) {
            self.alive.store(false, Ordering::SeqCst);
            TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
            MenuEvent::set_event_handler(None::<fn(MenuEvent)>);
        }
    }

    pub unsafe fn create_tray(
        rgba_ptr: *const u8,
        width: u32,
        height: u32,
        callback: Option<TrayCallback>,
        user_data: *mut c_void,
    ) -> *mut Yl16xTrayHandle {
        let Some(cb) = callback else {
            return std::ptr::null_mut();
        };
        if rgba_ptr.is_null() || width == 0 || height == 0 {
            return std::ptr::null_mut();
        }
        let Some(byte_len) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return std::ptr::null_mut();
        };
        let rgba = std::slice::from_raw_parts(rgba_ptr, byte_len).to_vec();
        let Ok(icon) = Icon::from_rgba(rgba, width, height) else {
            return std::ptr::null_mut();
        };

        let show_item = MenuItem::with_id("show", "显示主界面", true, None);
        let quiet_item = MenuItem::with_id("quiet", "静音模式", true, None);
        let bal_item = MenuItem::with_id("balanced", "均衡模式", true, None);
        let perf_item = MenuItem::with_id("performance", "狂暴模式", true, None);
        let cust_item = MenuItem::with_id("custom", "自定义模式", true, None);
        let cool_item = MenuItem::with_id("quick_cool", "切换一键强冷", true, None);
        let quit_item = MenuItem::with_id("quit", "退出控制中心", true, None);

        let menu = Menu::new();
        let _ = menu.append_items(&[
            &show_item,
            &PredefinedMenuItem::separator(),
            &quiet_item,
            &bal_item,
            &perf_item,
            &cust_item,
            &PredefinedMenuItem::separator(),
            &cool_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ]);

        let alive = Arc::new(AtomicBool::new(true));
        let ud = SendUserData::new(user_data);

        {
            let alive_click = Arc::clone(&alive);
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if !alive_click.load(Ordering::Acquire) {
                    return;
                }
                match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => cb(TRAY_ACTION_TOGGLE, ud.as_ptr()),
                    _ => {}
                }
            }));
        }

        {
            let alive_menu = Arc::clone(&alive);
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                if !alive_menu.load(Ordering::Acquire) {
                    return;
                }
                let action = match event.id().0.as_str() {
                    "show" => TRAY_ACTION_SHOW,
                    "quiet" => TRAY_ACTION_QUIET,
                    "balanced" => TRAY_ACTION_BALANCED,
                    "performance" => TRAY_ACTION_PERFORMANCE,
                    "custom" => TRAY_ACTION_CUSTOM,
                    "quick_cool" => TRAY_ACTION_QUICK_COOL,
                    "quit" => TRAY_ACTION_QUIT,
                    _ => return,
                };
                cb(action, ud.as_ptr());
            }));
        }

        let Ok(tray) = TrayIconBuilder::new()
            .with_tooltip("翼龙 16X 控制中心")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
        else {
            alive.store(false, Ordering::SeqCst);
            return std::ptr::null_mut();
        };

        Box::into_raw(Box::new(Yl16xTrayHandle { _tray: tray, alive }))
    }

    pub unsafe fn destroy_tray(handle: *mut Yl16xTrayHandle) {
        if !handle.is_null() {
            let _ = Box::from_raw(handle);
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::TrayMethods;
    use ksni::menu::StandardItem;
    use ksni::{Icon as KsniIcon, MenuItem, ToolTip, Tray};

    struct LinuxTray {
        icon: KsniIcon,
        cb: TrayCallback,
        ud: SendUserData,
    }

    impl Tray for LinuxTray {
        fn id(&self) -> String {
            "yl16x-control-center".into()
        }

        fn title(&self) -> String {
            "翼龙 16X 控制中心".into()
        }

        fn tool_tip(&self) -> ToolTip {
            ToolTip {
                title: "翼龙 16X 控制中心".into(),
                ..Default::default()
            }
        }

        fn icon_pixmap(&self) -> Vec<KsniIcon> {
            vec![self.icon.clone()]
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            (self.cb)(TRAY_ACTION_TOGGLE, self.ud.as_ptr());
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            vec![
                StandardItem {
                    label: "显示主界面".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_SHOW, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "静音模式".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_QUIET, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "均衡模式".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_BALANCED, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "狂暴模式".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_PERFORMANCE, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "自定义模式".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_CUSTOM, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "切换一键强冷".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_QUICK_COOL, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "退出控制中心".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_QUIT, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub struct Yl16xTrayHandle {
        handle: ksni::blocking::Handle<LinuxTray>,
    }

    impl Drop for Yl16xTrayHandle {
        fn drop(&mut self) {
            self.handle.shutdown();
        }
    }

    pub unsafe fn create_tray(
        rgba_ptr: *const u8,
        width: u32,
        height: u32,
        callback: Option<TrayCallback>,
        user_data: *mut c_void,
    ) -> *mut Yl16xTrayHandle {
        let Some(cb) = callback else {
            return std::ptr::null_mut();
        };
        if rgba_ptr.is_null() || width == 0 || height == 0 {
            return std::ptr::null_mut();
        }
        let Some(byte_len) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return std::ptr::null_mut();
        };
        // SNI expects ARGB32 big-endian (network byte order)
        let rgba = std::slice::from_raw_parts(rgba_ptr, byte_len);
        let mut argb = Vec::with_capacity(byte_len);
        for px in rgba.chunks_exact(4) {
            argb.push(px[3]);
            argb.push(px[0]);
            argb.push(px[1]);
            argb.push(px[2]);
        }
        let tray = LinuxTray {
            icon: KsniIcon {
                width: width as i32,
                height: height as i32,
                data: argb,
            },
            cb,
            ud: SendUserData::new(user_data),
        };
        match tray.spawn() {
            Ok(handle) => Box::into_raw(Box::new(Yl16xTrayHandle { handle })),
            Err(_) => std::ptr::null_mut(),
        }
    }

    pub unsafe fn destroy_tray(handle: *mut Yl16xTrayHandle) {
        if !handle.is_null() {
            let _ = Box::from_raw(handle);
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    use super::*;
    pub struct Yl16xTrayHandle;
    pub unsafe fn create_tray(
        _: *const u8,
        _: u32,
        _: u32,
        _: Option<TrayCallback>,
        _: *mut c_void,
    ) -> *mut Yl16xTrayHandle {
        std::ptr::null_mut()
    }
    pub unsafe fn destroy_tray(_: *mut Yl16xTrayHandle) {}
}

pub use imp::{create_tray, destroy_tray, Yl16xTrayHandle};
