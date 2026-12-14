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

fn mode_family_index(mode_code: u8) -> Option<usize> {
    match mode_code {
        0 | 4 => Some(0), // Quiet / QuietBattery
        1 | 5 => Some(1), // Balanced / BalancedBattery
        2 => Some(2),     // Performance
        3 => Some(3),     // Custom
        _ => None,
    }
}

fn format_tooltip(mode_code: u8, quick_cool: bool) -> String {
    let mode_label = match mode_code {
        0 => Some("静音模式"),
        1 => Some("均衡模式"),
        2 => Some("狂暴模式"),
        3 => Some("自定义模式"),
        4 => Some("离电静音"),
        5 => Some("离电均衡"),
        _ => None,
    };
    match (mode_label, quick_cool) {
        (Some(m), true) => format!("X-Ptera · {m} · 一键强冷"),
        (Some(m), false) => format!("X-Ptera · {m}"),
        (None, true) => "X-Ptera · 一键强冷".into(),
        (None, false) => "X-Ptera".into(),
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct XPteraTrayHandle {
        tray: TrayIcon,
        quiet_item: CheckMenuItem,
        bal_item: CheckMenuItem,
        perf_item: CheckMenuItem,
        cust_item: CheckMenuItem,
        cool_item: CheckMenuItem,
        alive: Arc<AtomicBool>,
    }

    impl Drop for XPteraTrayHandle {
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
    ) -> *mut XPteraTrayHandle {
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
        let quiet_item = CheckMenuItem::with_id("quiet", "静音模式", true, false, None);
        let bal_item = CheckMenuItem::with_id("balanced", "均衡模式", true, false, None);
        let perf_item = CheckMenuItem::with_id("performance", "狂暴模式", true, false, None);
        let cust_item = CheckMenuItem::with_id("custom", "自定义模式", true, false, None);
        let cool_item = CheckMenuItem::with_id("quick_cool", "一键强冷", true, false, None);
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
            .with_tooltip("X-Ptera")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
        else {
            alive.store(false, Ordering::SeqCst);
            return std::ptr::null_mut();
        };

        Box::into_raw(Box::new(XPteraTrayHandle {
            tray,
            quiet_item,
            bal_item,
            perf_item,
            cust_item,
            cool_item,
            alive,
        }))
    }

    pub unsafe fn set_tray_state(
        handle: *mut XPteraTrayHandle,
        mode_code: u8,
        quick_cool: bool,
        ac_online: bool,
    ) {
        let Some(h) = handle.as_ref() else {
            return;
        };
        let fam = mode_family_index(mode_code);
        h.quiet_item.set_checked(fam == Some(0));
        h.bal_item.set_checked(fam == Some(1));
        h.perf_item.set_checked(fam == Some(2));
        h.cust_item.set_checked(fam == Some(3));
        h.perf_item.set_enabled(ac_online);
        h.cust_item.set_enabled(ac_online);
        h.cool_item.set_checked(quick_cool);
        let tip = format_tooltip(mode_code, quick_cool);
        let _ = h.tray.set_tooltip(Some(&tip));
    }

    pub unsafe fn destroy_tray(handle: *mut XPteraTrayHandle) {
        if !handle.is_null() {
            let _ = Box::from_raw(handle);
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::TrayMethods;
    use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem};
    use ksni::{Icon as KsniIcon, MenuItem, ToolTip, Tray};

    struct LinuxTray {
        icon: KsniIcon,
        cb: TrayCallback,
        ud: SendUserData,
        mode_code: u8,
        quick_cool: bool,
        ac_online: bool,
    }

    impl Tray for LinuxTray {
        fn id(&self) -> String {
            "x-ptera".into()
        }

        fn title(&self) -> String {
            "X-Ptera".into()
        }

        fn tool_tip(&self) -> ToolTip {
            ToolTip {
                title: format_tooltip(self.mode_code, self.quick_cool),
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
            let selected = mode_family_index(self.mode_code).unwrap_or(1);
            vec![
                StandardItem {
                    label: "显示主界面".into(),
                    activate: Box::new(|this: &mut Self| (this.cb)(TRAY_ACTION_SHOW, this.ud.as_ptr())),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                RadioGroup {
                    selected,
                    select: Box::new(|this: &mut Self, idx: usize| {
                        let action = match idx {
                            0 => TRAY_ACTION_QUIET,
                            1 => TRAY_ACTION_BALANCED,
                            2 => TRAY_ACTION_PERFORMANCE,
                            3 => TRAY_ACTION_CUSTOM,
                            _ => return,
                        };
                        (this.cb)(action, this.ud.as_ptr());
                    }),
                    options: vec![
                        RadioItem {
                            label: "静音模式".into(),
                            ..Default::default()
                        },
                        RadioItem {
                            label: "均衡模式".into(),
                            ..Default::default()
                        },
                        RadioItem {
                            label: "狂暴模式".into(),
                            enabled: self.ac_online,
                            ..Default::default()
                        },
                        RadioItem {
                            label: "自定义模式".into(),
                            enabled: self.ac_online,
                            ..Default::default()
                        },
                    ],
                }
                .into(),
                MenuItem::Separator,
                CheckmarkItem {
                    label: "一键强冷".into(),
                    checked: self.quick_cool,
                    activate: Box::new(|this: &mut Self| {
                        (this.cb)(TRAY_ACTION_QUICK_COOL, this.ud.as_ptr())
                    }),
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

    pub struct XPteraTrayHandle {
        handle: ksni::blocking::Handle<LinuxTray>,
    }

    impl Drop for XPteraTrayHandle {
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
    ) -> *mut XPteraTrayHandle {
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
            mode_code: 0xFF,
            quick_cool: false,
            ac_online: true,
        };
        match tray.spawn() {
            Ok(handle) => Box::into_raw(Box::new(XPteraTrayHandle { handle })),
            Err(_) => std::ptr::null_mut(),
        }
    }

    pub unsafe fn set_tray_state(
        handle: *mut XPteraTrayHandle,
        mode_code: u8,
        quick_cool: bool,
        ac_online: bool,
    ) {
        let Some(h) = handle.as_ref() else {
            return;
        };
        h.handle.update(|tray| {
            tray.mode_code = mode_code;
            tray.quick_cool = quick_cool;
            tray.ac_online = ac_online;
        });
    }

    pub unsafe fn destroy_tray(handle: *mut XPteraTrayHandle) {
        if !handle.is_null() {
            let _ = Box::from_raw(handle);
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    use super::*;
    pub struct XPteraTrayHandle;
    pub unsafe fn create_tray(
        _: *const u8,
        _: u32,
        _: u32,
        _: Option<TrayCallback>,
        _: *mut c_void,
    ) -> *mut XPteraTrayHandle {
        std::ptr::null_mut()
    }
    pub unsafe fn set_tray_state(_: *mut XPteraTrayHandle, _: u8, _: bool, _: bool) {}
    pub unsafe fn destroy_tray(_: *mut XPteraTrayHandle) {}
}

pub use imp::{create_tray, destroy_tray, set_tray_state, XPteraTrayHandle};
