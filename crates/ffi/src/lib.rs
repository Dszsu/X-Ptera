//! Native C-ABI dynamic library (`xptera_ffi.dll` / `libxptera_ffi.so`)
//! for zero-process-overhead in-process hardware control from Qt 6 / C++.

mod numlock;
mod sysctrl;
mod syswatch;
mod tray;

use numlock::{NumLockCallback, XPteraNumLockWatcher};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use tray::{TrayCallback, XPteraTrayHandle};
use xptera_core::{
    Backend, BatteryHealthMode, CoreError, CoreResult, EcSleepState, FanCurve, FanCurveStep,
    FanSensitivity, GpuMode, LightEffect, LightState, PerformanceMode, PowerLimits,
};

pub struct XPteraHandle {
    backend: Box<dyn Backend>,
}

fn open_backend() -> CoreResult<Box<dyn Backend>> {
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(xptera_backend_windows::WindowsBackend::open()?))
    }
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(xptera_backend_linux::LinuxBackend::open()?))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err(CoreError::UnsupportedPlatform)
    }
}

fn alloc_cstring(text: &str) -> *mut c_char {
    CString::new(text)
        .unwrap_or_else(|_| CString::new("invalid string").unwrap())
        .into_raw()
}

unsafe fn write_err(err_out: *mut *mut c_char, message: &str) {
    if !err_out.is_null() {
        *err_out = alloc_cstring(message);
    }
}

unsafe fn clear_out(out: *mut *mut c_char) {
    if !out.is_null() {
        *out = ptr::null_mut();
    }
}

unsafe fn parse_cstr<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok()
}

unsafe fn handle_result(res: CoreResult<()>, err_out: *mut *mut c_char) -> i32 {
    clear_out(err_out);
    match res {
        Ok(()) => 0,
        Err(err) => {
            write_err(err_out, &err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = CString::from_raw(ptr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_open(err_out: *mut *mut c_char) -> *mut XPteraHandle {
    clear_out(err_out);
    match open_backend() {
        Ok(backend) => Box::into_raw(Box::new(XPteraHandle { backend })),
        Err(err) => {
            write_err(err_out, &err.to_string());
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_close(handle: *mut XPteraHandle) {
    if !handle.is_null() {
        let _ = Box::from_raw(handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_status_json(
    handle: *mut XPteraHandle,
    json_out: *mut *mut c_char,
    err_out: *mut *mut c_char,
) -> i32 {
    clear_out(json_out);
    clear_out(err_out);
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    match h.backend.status() {
        Ok(status) => {
            let payload = serde_json::json!({
                "backend": h.backend.id(),
                "status": status,
            })
            .to_string();
            if !json_out.is_null() {
                *json_out = alloc_cstring(&payload);
            }
            0
        }
        Err(err) => {
            write_err(err_out, &err.to_string());
            -1
        }
    }
}

#[repr(C)]
pub struct XPteraTelemetryRaw {
    pub performance_mode_code: u8,
    pub quick_cool: u8,
    pub cpu_temperature: u8,
    pub gpu_temperature: u8,
    pub battery_percent: u8,
    pub ac_online: u8,
    pub gpu_available: u8,
    pub gpu_utilization: u8,
    pub cpu_utilization: u8,
    pub cpu_power_available: u8,
    pub cpu_rpm: u16,
    pub gpu_rpm: u16,
    pub cpu_max_rpm: u16,
    pub gpu_max_rpm: u16,
    pub charge_mode: u8,
    pub _reserved_pad: u8,
    pub cpu_clock_mhz: u32,
    pub gpu_core_clock_mhz: u32,
    pub gpu_mem_clock_mhz: u32,
    pub cpu_power_watts: f32,
    pub gpu_power_watts: f32,
    pub gpu_power_limit_watts: f32,
    pub gpu_name: [c_char; 96],
}

#[no_mangle]
pub unsafe extern "C" fn xptera_poll_mode_fast(
    handle: *mut XPteraHandle,
    mode_code_out: *mut u8,
    quick_cool_out: *mut u8,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        return -1;
    };
    let Ok(mode) = h.backend.performance_mode() else {
        return -1;
    };
    let quick = h.backend.quick_cool().unwrap_or(false);
    if !mode_code_out.is_null() {
        *mode_code_out = mode.code();
    }
    if !quick_cool_out.is_null() {
        *quick_cool_out = u8::from(quick);
    }
    0
}

#[no_mangle]
pub unsafe extern "C" fn xptera_telemetry_raw(
    handle: *mut XPteraHandle,
    include_gpu_detail: bool,
    out: *mut XPteraTelemetryRaw,
    err_out: *mut *mut c_char,
) -> i32 {
    clear_out(err_out);
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    if out.is_null() {
        write_err(err_out, "null telemetry output");
        return -1;
    }
    match h.backend.telemetry_with_options(include_gpu_detail) {
        Ok(t) => {
            let mut raw = XPteraTelemetryRaw {
                performance_mode_code: t.performance_mode.code(),
                quick_cool: u8::from(t.quick_cool),
                cpu_temperature: t.thermal_state.cpu_temperature,
                gpu_temperature: t.thermal_state.gpu_temperature,
                battery_percent: t.power_state.battery_percent,
                ac_online: u8::from(t.power_state.ac_online),
                gpu_available: u8::from(t.gpu_telemetry.available),
                gpu_utilization: t.gpu_telemetry.utilization_percent.min(255) as u8,
                cpu_utilization: t.cpu_telemetry.utilization_percent,
                cpu_power_available: u8::from(t.cpu_telemetry.power_available),
                cpu_rpm: t.fan_state.cpu_rpm,
                gpu_rpm: t.fan_state.gpu_rpm,
                cpu_max_rpm: t.fan_state.cpu_max_rpm,
                gpu_max_rpm: t.fan_state.gpu_max_rpm,
                charge_mode: u8::from(t.power_state.charge_mode),
                _reserved_pad: 0,
                cpu_clock_mhz: t.cpu_telemetry.clock_mhz,
                gpu_core_clock_mhz: t.gpu_telemetry.graphics_clock_mhz,
                gpu_mem_clock_mhz: t.gpu_telemetry.memory_clock_mhz,
                cpu_power_watts: t.cpu_telemetry.power_watts,
                gpu_power_watts: t.gpu_telemetry.power_watts,
                gpu_power_limit_watts: t.gpu_telemetry.power_limit_watts,
                gpu_name: [0; 96],
            };
            let name_bytes = t.gpu_telemetry.name.as_bytes();
            let copy_len = name_bytes.len().min(raw.gpu_name.len() - 1);
            for i in 0..copy_len {
                raw.gpu_name[i] = name_bytes[i] as c_char;
            }
            *out = raw;
            0
        }
        Err(err) => {
            write_err(err_out, &err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_telemetry_json(
    handle: *mut XPteraHandle,
    json_out: *mut *mut c_char,
    err_out: *mut *mut c_char,
) -> i32 {
    clear_out(json_out);
    clear_out(err_out);
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    match h.backend.telemetry() {
        Ok(telemetry) => {
            let payload = serde_json::json!({
                "backend": h.backend.id(),
                "telemetry": telemetry,
            })
            .to_string();
            if !json_out.is_null() {
                *json_out = alloc_cstring(&payload);
            }
            0
        }
        Err(err) => {
            write_err(err_out, &err.to_string());
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_mode(
    handle: *mut XPteraHandle,
    mode: *const c_char,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    let parsed = match parse_cstr(mode).unwrap_or("").to_ascii_lowercase().as_str() {
        "quiet" => PerformanceMode::Quiet,
        "balanced" => PerformanceMode::Balanced,
        "performance" => PerformanceMode::Performance,
        "custom" => PerformanceMode::Custom,
        "quiet-battery" | "quietbattery" => PerformanceMode::QuietBattery,
        "balanced-battery" | "balancedbattery" => PerformanceMode::BalancedBattery,
        _ => return handle_result(Err(CoreError::InvalidArgument), err_out),
    };
    handle_result(h.backend.set_performance_mode(parsed), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_quick_cool(
    handle: *mut XPteraHandle,
    enabled: bool,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(h.backend.set_quick_cool(enabled), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_power_limits(
    handle: *mut XPteraHandle,
    spl: u8,
    sppt: u8,
    fppt: u8,
    tjmax: u8,
    tjmax_enabled: bool,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(
        h.backend.set_power_limits(PowerLimits {
            spl,
            sppt,
            fppt,
            tjmax,
            tjmax_enabled,
        }),
        err_out,
    )
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_battery_health(
    handle: *mut XPteraHandle,
    mode: *const c_char,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    let parsed = match parse_cstr(mode).unwrap_or("").to_ascii_lowercase().as_str() {
        "standard" => BatteryHealthMode::Standard,
        "balanced" => BatteryHealthMode::Balanced,
        "long-life" | "longlife" => BatteryHealthMode::LongLife,
        _ => return handle_result(Err(CoreError::InvalidArgument), err_out),
    };
    handle_result(h.backend.set_battery_health(parsed), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_light(
    handle: *mut XPteraHandle,
    enabled: bool,
    brightness: u8,
    red: u8,
    green: u8,
    blue: u8,
    effect: *const c_char,
    color_specify: bool,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    let parsed_effect = match parse_cstr(effect)
        .unwrap_or("always")
        .to_ascii_lowercase()
        .as_str()
    {
        "always" => LightEffect::Always,
        "breath" => LightEffect::Breath,
        "gradual" | "gradualchange" => LightEffect::GradualChange,
        "flow" => LightEffect::Flow,
        "wave" => LightEffect::Wave,
        "starlight" => LightEffect::StarLight,
        "ripples" => LightEffect::Ripples,
        "snake" => LightEffect::Snake,
        "mark" => LightEffect::Mark,
        "radar" => LightEffect::Radar,
        "music" => LightEffect::Music,
        _ => return handle_result(Err(CoreError::InvalidArgument), err_out),
    };
    handle_result(
        h.backend.set_light_state(LightState {
            enabled,
            brightness_percent: brightness.min(100),
            red,
            green,
            blue,
            effect: parsed_effect,
            color_specify,
            sleep_seconds: 0,
            win_key_locked: false,
            fn_key_locked: false,
        }),
        err_out,
    )
}

#[no_mangle]
pub unsafe extern "C" fn xptera_reset_light(
    handle: *mut XPteraHandle,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(h.backend.reset_light(), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_light_sleep(
    handle: *mut XPteraHandle,
    seconds: u16,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(h.backend.set_light_sleep_seconds(seconds), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_usb_charging(
    handle: *mut XPteraHandle,
    enabled: bool,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(h.backend.set_usb_charging(enabled), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_win_key_lock(
    handle: *mut XPteraHandle,
    enabled: bool,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(h.backend.set_win_key_lock(enabled), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_fn_key_lock(
    handle: *mut XPteraHandle,
    enabled: bool,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(h.backend.set_fn_key_lock(enabled), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_auto_power_on(
    handle: *mut XPteraHandle,
    enabled: bool,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(h.backend.set_auto_power_on(enabled), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_fan_curve(
    handle: *mut XPteraHandle,
    bytes90: *const u8,
    len: usize,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    if bytes90.is_null() || len != 90 {
        return handle_result(Err(CoreError::InvalidArgument), err_out);
    }
    let slice = std::slice::from_raw_parts(bytes90, 90);
    let mut steps = [FanCurveStep {
        cpu_speed: 0,
        gpu_speed: 0,
        cpu_down: 0,
        cpu_up: 0,
        gpu_down: 0,
        gpu_up: 0,
    }; 10];
    for step in 0..10 {
        let b = step * 9;
        steps[step] = FanCurveStep {
            cpu_speed: slice[b],
            gpu_speed: slice[b + 1],
            cpu_down: slice[b + 3],
            cpu_up: slice[b + 4],
            gpu_down: slice[b + 5],
            gpu_up: slice[b + 6],
        };
    }
    handle_result(h.backend.set_fan_curve(FanCurve { steps }), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_fan_sensitivity(
    handle: *mut XPteraHandle,
    mode: *const c_char,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    let parsed = match parse_cstr(mode).unwrap_or("").to_ascii_lowercase().as_str() {
        "default" => FanSensitivity::Default,
        "fast" => FanSensitivity::Fast,
        "slow" => FanSensitivity::Slow,
        _ => return handle_result(Err(CoreError::InvalidArgument), err_out),
    };
    handle_result(h.backend.set_fan_sensitivity(parsed), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_ec_sleep(
    handle: *mut XPteraHandle,
    enabled: bool,
    days: u8,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    handle_result(
        h.backend.set_ec_sleep(EcSleepState { enabled, days }),
        err_out,
    )
}

#[no_mangle]
pub unsafe extern "C" fn xptera_set_gpu_mode(
    handle: *mut XPteraHandle,
    mode: *const c_char,
    err_out: *mut *mut c_char,
) -> i32 {
    let Some(h) = handle.as_ref() else {
        write_err(err_out, "null handle");
        return -1;
    };
    let parsed = match parse_cstr(mode).unwrap_or("").to_ascii_lowercase().as_str() {
        "hybrid" => GpuMode::Hybrid,
        "discrete" => GpuMode::Discrete,
        "integrated" => GpuMode::Integrated,
        _ => return handle_result(Err(CoreError::InvalidArgument), err_out),
    };
    handle_result(h.backend.set_gpu_mode(parsed), err_out)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_tray_create(
    rgba_ptr: *const u8,
    width: u32,
    height: u32,
    callback: Option<TrayCallback>,
    user_data: *mut c_void,
) -> *mut XPteraTrayHandle {
    tray::create_tray(rgba_ptr, width, height, callback, user_data)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_tray_set_state(
    handle: *mut XPteraTrayHandle,
    mode_code: u8,
    quick_cool: bool,
    ac_online: bool,
) {
    tray::set_tray_state(handle, mode_code, quick_cool, ac_online);
}

#[no_mangle]
pub unsafe extern "C" fn xptera_tray_destroy(handle: *mut XPteraTrayHandle) {
    tray::destroy_tray(handle);
}

pub type ModeEventCallback = extern "C" fn(pmode: u32, user_data: *mut c_void);

#[cfg(target_os = "windows")]
pub struct XPteraModeWatcher {
    _watcher: xptera_backend_windows::wmi::ModeEventWatcher,
}

#[cfg(not(target_os = "windows"))]
pub struct XPteraModeWatcher;

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
struct SendUserData(usize);

#[cfg(target_os = "windows")]
impl SendUserData {
    fn as_ptr(self) -> *mut c_void {
        self.0 as *mut c_void
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_mode_watcher_start(
    callback: Option<ModeEventCallback>,
    user_data: *mut c_void,
) -> *mut XPteraModeWatcher {
    #[cfg(target_os = "windows")]
    {
        let Some(cb) = callback else {
            return ptr::null_mut();
        };
        let ud = SendUserData(user_data as usize);
        let watcher = xptera_backend_windows::wmi::ModeEventWatcher::start(move |pmode| {
            cb(pmode, ud.as_ptr());
        });
        Box::into_raw(Box::new(XPteraModeWatcher { _watcher: watcher }))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (callback, user_data);
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_mode_watcher_stop(handle: *mut XPteraModeWatcher) {
    if !handle.is_null() {
        let _ = Box::from_raw(handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn xptera_numlock_watcher_start(
    callback: Option<NumLockCallback>,
    user_data: *mut c_void,
) -> *mut XPteraNumLockWatcher {
    numlock::start(callback, user_data)
}

#[no_mangle]
pub unsafe extern "C" fn xptera_numlock_watcher_stop(handle: *mut XPteraNumLockWatcher) {
    numlock::stop(handle);
}

#[no_mangle]
pub extern "C" fn xptera_get_bluetooth() -> i32 {
    sysctrl::get_bluetooth()
}

#[no_mangle]
pub extern "C" fn xptera_set_bluetooth(enabled: bool) -> i32 {
    sysctrl::set_bluetooth(enabled)
}

#[no_mangle]
pub extern "C" fn xptera_get_touchpad() -> i32 {
    sysctrl::get_touchpad()
}

#[no_mangle]
pub extern "C" fn xptera_set_touchpad(enabled: bool) -> i32 {
    sysctrl::set_touchpad(enabled)
}

#[no_mangle]
pub extern "C" fn xptera_get_camera() -> i32 {
    sysctrl::get_camera()
}

#[no_mangle]
pub extern "C" fn xptera_set_camera(enabled: bool) -> i32 {
    sysctrl::set_camera(enabled)
}

#[no_mangle]
pub extern "C" fn xptera_set_camera_direct(enabled: bool) -> i32 {
    sysctrl::set_camera_direct(enabled)
}

#[no_mangle]
pub extern "C" fn xptera_get_numlock() -> i32 {
    sysctrl::get_numlock()
}

#[no_mangle]
pub extern "C" fn xptera_set_numlock(enabled: bool) -> i32 {
    sysctrl::set_numlock(enabled)
}

#[no_mangle]
pub extern "C" fn xptera_sys_watch_start(
    callback: syswatch::SysEventCallback,
    user_data: *mut c_void,
) -> *mut c_void {
    match syswatch::start(callback, user_data) {
        Some(watcher) => Box::into_raw(watcher).cast::<c_void>(),
        None => ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn xptera_sys_watch_stop(handle: *mut c_void) {
    if handle.is_null() {
        return;
    }
    let watcher = unsafe { Box::from_raw(handle.cast::<syswatch::SysWatcher>()) };
    syswatch::stop(watcher);
}
