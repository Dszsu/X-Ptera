//! Persistent zero-dependency dynamic NVML session for Linux (`libnvidia-ml.so.1`).
//! Gated behind EC `dgpu_online` so a sleeping dGPU in Hybrid mode is never woken up.

use std::ffi::{c_char, c_uint, c_void, CStr};
use std::sync::Mutex;
use xptera_core::GpuTelemetry;

const NVML_SUCCESS: u32 = 0;
const NVML_TEMPERATURE_GPU: c_uint = 0;
const NVML_CLOCK_GRAPHICS: c_uint = 0;
const NVML_CLOCK_MEM: c_uint = 2;

#[repr(C)]
#[derive(Default)]
struct NvmlUtilization {
    gpu: c_uint,
    memory: c_uint,
}

type FnInit = unsafe extern "C" fn() -> u32;
type FnShutdown = unsafe extern "C" fn() -> u32;
type FnGetHandle = unsafe extern "C" fn(c_uint, *mut *mut c_void) -> u32;
type FnGetName = unsafe extern "C" fn(*mut c_void, *mut c_char, c_uint) -> u32;
type FnGetTemp = unsafe extern "C" fn(*mut c_void, c_uint, *mut c_uint) -> u32;
type FnGetPower = unsafe extern "C" fn(*mut c_void, *mut c_uint) -> u32;
type FnGetClock = unsafe extern "C" fn(*mut c_void, c_uint, *mut c_uint) -> u32;
type FnGetUtil = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> u32;

struct NvmlInner {
    handle_lib: *mut c_void,
    device: *mut c_void,
    name: String,
    fn_shutdown: FnShutdown,
    fn_get_temp: Option<FnGetTemp>,
    fn_get_power: Option<FnGetPower>,
    fn_get_enforced_limit: Option<FnGetPower>,
    fn_get_default_limit: Option<FnGetPower>,
    fn_get_clock: Option<FnGetClock>,
    fn_get_util: Option<FnGetUtil>,
}

unsafe impl Send for NvmlInner {}

impl Drop for NvmlInner {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.fn_shutdown)();
            libc::dlclose(self.handle_lib);
        }
    }
}

pub struct NvmlSession {
    inner: Mutex<Option<NvmlInner>>,
}

impl NvmlSession {
    pub const fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    pub fn query(&self) -> GpuTelemetry {
        let Ok(mut guard) = self.inner.lock() else {
            return GpuTelemetry::default();
        };
        if guard.is_none() {
            *guard = Self::try_open();
        }
        let (t, any_ok) = {
            let Some(ctx) = guard.as_ref() else {
                return GpuTelemetry::default();
            };
            unsafe {
                let mut any_ok = false;
                let mut t = GpuTelemetry {
                    available: true,
                    name: ctx.name.clone(),
                    ..GpuTelemetry::default()
                };
                if let Some(f) = ctx.fn_get_temp {
                    let mut v: c_uint = 0;
                    if f(ctx.device, NVML_TEMPERATURE_GPU, &mut v) == NVML_SUCCESS {
                        t.temperature = v;
                        any_ok = true;
                    }
                }
                if let Some(f) = ctx.fn_get_power {
                    let mut mw: c_uint = 0;
                    if f(ctx.device, &mut mw) == NVML_SUCCESS {
                        t.power_watts = (mw as f32) / 1000.0;
                        any_ok = true;
                    }
                }
                let mut limit_mw: c_uint = 0;
                if let Some(f) = ctx.fn_get_enforced_limit {
                    if f(ctx.device, &mut limit_mw) == NVML_SUCCESS && limit_mw > 0 {
                        t.power_limit_watts = (limit_mw as f32) / 1000.0;
                    }
                }
                if t.power_limit_watts <= 0.0 {
                    if let Some(f) = ctx.fn_get_default_limit {
                        if f(ctx.device, &mut limit_mw) == NVML_SUCCESS && limit_mw > 0 {
                            t.power_limit_watts = (limit_mw as f32) / 1000.0;
                        }
                    }
                }
                if let Some(f) = ctx.fn_get_clock {
                    let mut g: c_uint = 0;
                    if f(ctx.device, NVML_CLOCK_GRAPHICS, &mut g) == NVML_SUCCESS {
                        t.graphics_clock_mhz = g;
                        any_ok = true;
                    }
                    let mut m: c_uint = 0;
                    if f(ctx.device, NVML_CLOCK_MEM, &mut m) == NVML_SUCCESS {
                        t.memory_clock_mhz = m;
                        any_ok = true;
                    }
                }
                if let Some(f) = ctx.fn_get_util {
                    let mut u = NvmlUtilization::default();
                    if f(ctx.device, &mut u) == NVML_SUCCESS {
                        t.utilization_percent = u.gpu;
                        any_ok = true;
                    }
                }
                (t, any_ok)
            }
        };
        if !any_ok {
            *guard = None;
            return GpuTelemetry::default();
        }
        t
    }

    unsafe fn sym(lib: *mut c_void, name: &[u8]) -> Option<*mut c_void> {
        let p = libc::dlsym(lib, name.as_ptr().cast::<c_char>());
        if p.is_null() {
            None
        } else {
            Some(p)
        }
    }

    fn try_open() -> Option<NvmlInner> {
        unsafe {
            let candidates: [&[u8]; 3] = [
                b"libnvidia-ml.so.1\0",
                b"/usr/lib/x86_64-linux-gnu/libnvidia-ml.so.1\0",
                b"libnvidia-ml.so\0",
            ];
            let mut handle_lib = std::ptr::null_mut();
            for path in candidates {
                let h = libc::dlopen(path.as_ptr().cast::<c_char>(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                if !h.is_null() {
                    handle_lib = h;
                    break;
                }
            }
            if handle_lib.is_null() {
                return None;
            }

            let fn_init: FnInit = std::mem::transmute(
                Self::sym(handle_lib, b"nvmlInit_v2\0")
                    .or_else(|| Self::sym(handle_lib, b"nvmlInit\0"))?,
            );
            let fn_shutdown: FnShutdown =
                std::mem::transmute(Self::sym(handle_lib, b"nvmlShutdown\0")?);
            let fn_handle: FnGetHandle = std::mem::transmute(
                Self::sym(handle_lib, b"nvmlDeviceGetHandleByIndex_v2\0")
                    .or_else(|| Self::sym(handle_lib, b"nvmlDeviceGetHandleByIndex\0"))?,
            );

            if fn_init() != NVML_SUCCESS {
                libc::dlclose(handle_lib);
                return None;
            }
            let mut device: *mut c_void = std::ptr::null_mut();
            if fn_handle(0, &mut device) != NVML_SUCCESS || device.is_null() {
                let _ = fn_shutdown();
                libc::dlclose(handle_lib);
                return None;
            }

            let mut name = String::new();
            if let Some(p) = Self::sym(handle_lib, b"nvmlDeviceGetName\0") {
                let fn_name: FnGetName = std::mem::transmute(p);
                let mut buf = [0u8; 96];
                if fn_name(device, buf.as_mut_ptr().cast(), buf.len() as c_uint) == NVML_SUCCESS {
                    if let Ok(text) = CStr::from_ptr(buf.as_ptr().cast()).to_str() {
                        name = text.trim().to_string();
                    }
                }
            }

            let fn_get_temp = Self::sym(handle_lib, b"nvmlDeviceGetTemperature\0")
                .map(|p| std::mem::transmute(p));
            let fn_get_power = Self::sym(handle_lib, b"nvmlDeviceGetPowerUsage\0")
                .map(|p| std::mem::transmute(p));
            let fn_get_enforced_limit = Self::sym(handle_lib, b"nvmlDeviceGetEnforcedPowerLimit\0")
                .map(|p| std::mem::transmute(p));
            let fn_get_default_limit =
                Self::sym(handle_lib, b"nvmlDeviceGetPowerManagementDefaultLimit\0")
                    .map(|p| std::mem::transmute(p));
            let fn_get_clock = Self::sym(handle_lib, b"nvmlDeviceGetClockInfo\0")
                .map(|p| std::mem::transmute(p));
            let fn_get_util = Self::sym(handle_lib, b"nvmlDeviceGetUtilizationRates\0")
                .map(|p| std::mem::transmute(p));

            Some(NvmlInner {
                handle_lib,
                device,
                name,
                fn_shutdown,
                fn_get_temp,
                fn_get_power,
                fn_get_enforced_limit,
                fn_get_default_limit,
                fn_get_clock,
                fn_get_util,
            })
        }
    }
}
