//! Persistent zero-dependency dynamic NVML session for Windows (`nvml.dll`).
//! Keeps the DLL & device handle warm across telemetry polls (~2ms per poll instead of ~220ms).

use std::ffi::{c_char, c_uint, c_void, CStr};
use std::sync::Mutex;
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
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
    module: HMODULE,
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
            let _ = FreeLibrary(self.module);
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
            // Handle went stale (e.g. dGPU slept/woke in Hybrid mode) -> re-open on next poll
            *guard = None;
            return GpuTelemetry::default();
        }
        t
    }

    fn try_open() -> Option<NvmlInner> {
        unsafe {
            let candidates: [PCWSTR; 3] = [
                w!("C:\\Windows\\System32\\nvml.dll"),
                w!("C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll"),
                w!("nvml.dll"),
            ];
            let mut module = None;
            for path in candidates {
                if let Ok(m) = LoadLibraryW(path) {
                    module = Some(m);
                    break;
                }
            }
            let module = module?;
            let fn_init: FnInit = std::mem::transmute(
                GetProcAddress(module, s!("nvmlInit_v2"))
                    .or_else(|| GetProcAddress(module, s!("nvmlInit")))?,
            );
            let fn_shutdown: FnShutdown =
                std::mem::transmute(GetProcAddress(module, s!("nvmlShutdown"))?);
            let fn_handle: FnGetHandle = std::mem::transmute(
                GetProcAddress(module, s!("nvmlDeviceGetHandleByIndex_v2"))
                    .or_else(|| GetProcAddress(module, s!("nvmlDeviceGetHandleByIndex")))?,
            );
            if fn_init() != NVML_SUCCESS {
                let _ = FreeLibrary(module);
                return None;
            }
            let mut device: *mut c_void = std::ptr::null_mut();
            if fn_handle(0, &mut device) != NVML_SUCCESS || device.is_null() {
                let _ = fn_shutdown();
                let _ = FreeLibrary(module);
                return None;
            }

            let mut name = String::new();
            if let Some(proc) = GetProcAddress(module, s!("nvmlDeviceGetName")) {
                let fn_name: FnGetName = std::mem::transmute(proc);
                let mut buf = [0u8; 96];
                if fn_name(device, buf.as_mut_ptr().cast(), buf.len() as c_uint) == NVML_SUCCESS {
                    if let Ok(text) = CStr::from_ptr(buf.as_ptr().cast()).to_str() {
                        name = text.trim().to_string();
                    }
                }
            }

            let fn_get_temp =
                GetProcAddress(module, s!("nvmlDeviceGetTemperature")).map(|p| std::mem::transmute(p));
            let fn_get_power =
                GetProcAddress(module, s!("nvmlDeviceGetPowerUsage")).map(|p| std::mem::transmute(p));
            let fn_get_enforced_limit = GetProcAddress(module, s!("nvmlDeviceGetEnforcedPowerLimit"))
                .map(|p| std::mem::transmute(p));
            let fn_get_default_limit =
                GetProcAddress(module, s!("nvmlDeviceGetPowerManagementDefaultLimit"))
                    .map(|p| std::mem::transmute(p));
            let fn_get_clock =
                GetProcAddress(module, s!("nvmlDeviceGetClockInfo")).map(|p| std::mem::transmute(p));
            let fn_get_util = GetProcAddress(module, s!("nvmlDeviceGetUtilizationRates"))
                .map(|p| std::mem::transmute(p));

            Some(NvmlInner {
                module,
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
