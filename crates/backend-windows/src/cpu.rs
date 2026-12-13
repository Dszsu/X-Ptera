use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use xptera_core::CpuTelemetry;

type PdhHQuery = *mut c_void;
type PdhHCounter = *mut c_void;
type PdhStatus = u32;

const ERROR_SUCCESS: PdhStatus = 0;
const PDH_CSTATUS_VALID_DATA: u32 = 0x0000_0000;
const PDH_CSTATUS_NEW_DATA: u32 = 0x0000_0001;
const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_FMT_NOCAP100: u32 = 0x0000_8000;

#[repr(C)]
#[derive(Default, Copy, Clone)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn as_u64(self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

#[repr(C)]
#[derive(Default)]
struct PdhFmtCounterValue {
    c_status: u32,
    _pad: u32,
    double_value: f64,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(
        lp_idle_time: *mut FileTime,
        lp_kernel_time: *mut FileTime,
        lp_user_time: *mut FileTime,
    ) -> i32;
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(
        sz_data_source: *const u16,
        dw_user_data: usize,
        ph_query: *mut PdhHQuery,
    ) -> PdhStatus;
    fn PdhAddEnglishCounterW(
        h_query: PdhHQuery,
        sz_full_counter_path: *const u16,
        dw_user_data: usize,
        ph_counter: *mut PdhHCounter,
    ) -> PdhStatus;
    fn PdhCollectQueryData(h_query: PdhHQuery) -> PdhStatus;
    fn PdhGetFormattedCounterValue(
        h_counter: PdhHCounter,
        dw_format: u32,
        lpdw_type: *mut u32,
        p_value: *mut PdhFmtCounterValue,
    ) -> PdhStatus;
    fn PdhCloseQuery(h_query: PdhHQuery) -> PdhStatus;
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_system_times() -> Option<(u64, u64, u64)> {
    let mut idle = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    if ok != 0 {
        Some((idle.as_u64(), kernel.as_u64(), user.as_u64()))
    } else {
        None
    }
}

struct PdhState {
    query: PdhHQuery,
    power_counter: PdhHCounter,
    util_counter: PdhHCounter,
    perf_counter: PdhHCounter,
    freq_counter: PdhHCounter,
    prev_times: Option<(u64, u64, u64)>,
    last_collect: Instant,
    has_sample: bool,
    last_value: CpuTelemetry,
}

// All PDH query operations are serialized behind `Mutex<PdhState>`.
unsafe impl Send for PdhState {}

impl Drop for PdhState {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe {
                PdhCloseQuery(self.query);
            }
            self.query = ptr::null_mut();
        }
    }
}

impl PdhState {
    fn new() -> Self {
        let mut query: PdhHQuery = ptr::null_mut();
        let mut power_counter: PdhHCounter = ptr::null_mut();
        let mut util_counter: PdhHCounter = ptr::null_mut();
        let mut perf_counter: PdhHCounter = ptr::null_mut();
        let mut freq_counter: PdhHCounter = ptr::null_mut();

        unsafe {
            if PdhOpenQueryW(ptr::null(), 0, &mut query) == ERROR_SUCCESS && !query.is_null() {
                // Prefer standard Windows Energy Meter RAPL package counter (Intel & AMD),
                // falling back to AMD PMF / socket / CPU counters when RAPL_Package0_PKG is absent.
                const POWER_PATHS: [&str; 4] = [
                    r"\Energy Meter(RAPL_Package0_PKG)\Power",
                    r"\Energy Meter(APU Power)\Power",
                    r"\Energy Meter(Socket Power)\Power",
                    r"\Energy Meter(CPU Power)\Power",
                ];
                for path in POWER_PATHS {
                    let wide = to_wide_nul(path);
                    let mut handle: PdhHCounter = ptr::null_mut();
                    if PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut handle) == ERROR_SUCCESS
                        && !handle.is_null()
                    {
                        power_counter = handle;
                        break;
                    }
                }

                let add_opt = |path: &str| -> PdhHCounter {
                    let wide = to_wide_nul(path);
                    let mut handle: PdhHCounter = ptr::null_mut();
                    if PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut handle) == ERROR_SUCCESS {
                        handle
                    } else {
                        ptr::null_mut()
                    }
                };

                util_counter = add_opt(r"\Processor Information(_Total)\% Processor Utility");
                perf_counter = add_opt(r"\Processor Information(_Total)\% Processor Performance");
                freq_counter = add_opt(r"\Processor Information(_Total)\Processor Frequency");

                // Prime sample #0 for rate counters.
                let _ = PdhCollectQueryData(query);
            }
        }

        Self {
            query,
            power_counter,
            util_counter,
            perf_counter,
            freq_counter,
            prev_times: read_system_times(),
            last_collect: Instant::now(),
            has_sample: false,
            last_value: CpuTelemetry::default(),
        }
    }

    fn read_double(counter: PdhHCounter, format: u32) -> Option<f64> {
        if counter.is_null() {
            return None;
        }
        let mut val = PdhFmtCounterValue::default();
        let status = unsafe {
            PdhGetFormattedCounterValue(counter, format, ptr::null_mut(), &mut val)
        };
        if status == ERROR_SUCCESS
            && (val.c_status == PDH_CSTATUS_VALID_DATA || val.c_status == PDH_CSTATUS_NEW_DATA)
            && val.double_value.is_finite()
        {
            Some(val.double_value)
        } else {
            None
        }
    }

    fn sample(&mut self) -> CpuTelemetry {
        // Rate counters require a non-zero time window; wait briefly only on the very first cold read.
        const MIN_COLD_WINDOW: Duration = Duration::from_millis(85);
        const MIN_WARM_WINDOW: Duration = Duration::from_millis(120);

        let elapsed = self.last_collect.elapsed();
        if !self.has_sample {
            if elapsed < MIN_COLD_WINDOW {
                std::thread::sleep(MIN_COLD_WINDOW - elapsed);
            }
        } else if elapsed < MIN_WARM_WINDOW {
            return self.last_value;
        }

        // Always update Win32 GetSystemTimes delta as a zero-failure utilization fallback.
        let mut fallback_util: Option<u8> = None;
        if let Some(curr) = read_system_times() {
            if let Some(prev) = self.prev_times {
                let idle_d = curr.0.saturating_sub(prev.0);
                let kernel_d = curr.1.saturating_sub(prev.1);
                let user_d = curr.2.saturating_sub(prev.2);
                let total_d = kernel_d.saturating_add(user_d);
                if total_d > 0 {
                    let busy_d = total_d.saturating_sub(idle_d);
                    let pct = ((busy_d as f64 * 100.0) / (total_d as f64)).round();
                    fallback_util = Some(pct.clamp(0.0, 100.0) as u8);
                }
            }
            self.prev_times = Some(curr);
        }

        let mut next = self.last_value;

        if !self.query.is_null() {
            let collected = unsafe { PdhCollectQueryData(self.query) } == ERROR_SUCCESS;
            if collected {
                // Energy Meter reports power in milliwatts (mW).
                if let Some(mw) = Self::read_double(self.power_counter, PDH_FMT_DOUBLE) {
                    if mw >= 0.0 && mw < 500_000.0 {
                        next.power_available = true;
                        next.power_watts = (mw / 1000.0) as f32;
                    }
                }

                if let Some(util) = Self::read_double(self.util_counter, PDH_FMT_DOUBLE) {
                    next.utilization_percent = util.round().clamp(0.0, 100.0) as u8;
                } else if let Some(u) = fallback_util {
                    next.utilization_percent = u;
                }

                let base_mhz = Self::read_double(self.freq_counter, PDH_FMT_DOUBLE);
                let perf_pct =
                    Self::read_double(self.perf_counter, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100);
                match (base_mhz, perf_pct) {
                    (Some(base), Some(perf)) if base > 0.0 && perf > 0.0 => {
                        let eff = (base * perf / 100.0).round();
                        if eff > 0.0 && eff < 20_000.0 {
                            next.clock_mhz = eff as u32;
                        }
                    }
                    (Some(base), _) if base > 0.0 => {
                        next.clock_mhz = base.round() as u32;
                    }
                    _ => {}
                }
            } else if let Some(u) = fallback_util {
                next.utilization_percent = u;
            }
        } else if let Some(u) = fallback_util {
            next.utilization_percent = u;
        }

        self.last_collect = Instant::now();
        self.has_sample = true;
        self.last_value = next;
        next
    }
}

pub struct CpuMonitor {
    state: Mutex<PdhState>,
}

impl CpuMonitor {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(PdhState::new()),
        }
    }

    pub fn query(&self) -> CpuTelemetry {
        match self.state.lock() {
            Ok(mut guard) => guard.sample(),
            Err(_) => CpuTelemetry::default(),
        }
    }
}
