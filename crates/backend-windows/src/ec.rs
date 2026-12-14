use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use xptera_core::{
    Backend, BatteryHealthMode, CapabilityReport, CoreError, CoreResult, CpuTelemetry,
    EcSleepState, FanCurve, FanCurveStep, FanSensitivity, FanState, GpuMode, GpuTelemetry,
    LightEffect, LightState, MachineInfo, PerformanceMode, PowerLimits, PowerState, SystemStatus,
    TelemetrySnapshot, ThermalState,
};
use xptera_proto::{
    AcpimethodKind, DeviceCommand, DoMethodCommand, DoMethodPacket, KeyboardCommand, LightFrame,
    LightInfo, MemIoPacket, SmiPacket, EC_PORT_INDEX, EC_PORT_MAILBOX, LIGHT_INTERFACE_NUMBER,
    LIGHT_PRODUCT_ID, LIGHT_VENDOR_ID,
};

use crate::cpu::CpuMonitor;
use crate::nvml::NvmlSession;
use crate::wmi::{AcpiMethod, FAIL};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct PersistedLightPrefs {
    red: u8,
    green: u8,
    blue: u8,
    effect: LightEffect,
    color_specify: bool,
    sleep_seconds: u16,
    fn_key_locked: bool,
}

impl Default for PersistedLightPrefs {
    fn default() -> Self {
        Self {
            red: 38,
            green: 167,
            blue: 145,
            effect: LightEffect::GradualChange,
            color_specify: false,
            sleep_seconds: 0,
            fn_key_locked: false,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemPowerStatus(lp_system_power_status: *mut SystemPowerStatus) -> i32;
}

fn fast_win32_power_state() -> Option<PowerState> {
    let mut sps = SystemPowerStatus::default();
    let ok = unsafe { GetSystemPowerStatus(&mut sps) };
    if ok != 0 && sps.ac_line_status <= 1 && sps.battery_life_percent <= 100 {
        Some(PowerState {
            ac_online: sps.ac_line_status == 1,
            battery_percent: sps.battery_life_percent,
        })
    } else {
        None
    }
}

fn read_cpu_brand_string() -> Option<String> {
    use std::arch::x86_64::__cpuid;

    let max_ext = __cpuid(0x8000_0000).eax;
    if max_ext < 0x8000_0004 {
        return None;
    }
    let mut bytes = [0u8; 48];
    for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
        let res = __cpuid(*leaf);
        let base = i * 16;
        bytes[base..base + 4].copy_from_slice(&res.eax.to_le_bytes());
        bytes[base + 4..base + 8].copy_from_slice(&res.ebx.to_le_bytes());
        bytes[base + 8..base + 12].copy_from_slice(&res.ecx.to_le_bytes());
        bytes[base + 12..base + 16].copy_from_slice(&res.edx.to_le_bytes());
    }
    let raw = String::from_utf8_lossy(&bytes);
    let cleaned = raw
        .trim_matches('\0')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!cleaned.is_empty()).then_some(cleaned)
}

struct SendHidApi(hidapi::HidApi);

// All calls are strictly serialized by `cached_hid: Mutex<_>`, and Windows HID `open_path`
// delegates directly to `CreateFileW` without thread-local state.
unsafe impl Send for SendHidApi {}

pub struct WindowsBackend {
    inner: Mutex<AcpiMethod>,
    cpu: CpuMonitor,
    nvml: NvmlSession,
    cached_cpu_max_rpm: AtomicU16,
    cached_gpu_max_rpm: AtomicU16,
    cached_static_info: Mutex<
        Option<(
            Option<String>,
            Option<String>,
            Option<u8>,
            Option<String>,
            Option<u16>,
        )>,
    >,
    cached_preset_curves: Mutex<[Option<FanCurve>; 6]>,
    cached_hid: Mutex<Option<(SendHidApi, CString)>>,
    ec_mailbox_dirty: AtomicBool,
}

impl WindowsBackend {
    pub fn open() -> CoreResult<Self> {
        let method = AcpiMethod::open().map_err(|error| CoreError::Hardware(error.to_string()))?;
        let _ = Self::do_method_locked(&method, DoMethodCommand::EnableModeEvent);
        Ok(Self {
            inner: Mutex::new(method),
            cpu: CpuMonitor::new(),
            nvml: NvmlSession::new(),
            cached_cpu_max_rpm: AtomicU16::new(0),
            cached_gpu_max_rpm: AtomicU16::new(0),
            cached_static_info: Mutex::new(None),
            cached_preset_curves: Mutex::new([None; 6]),
            cached_hid: Mutex::new(None),
            ec_mailbox_dirty: AtomicBool::new(true),
        })
    }

    fn lock_wmi(&self) -> CoreResult<MutexGuard<'_, AcpiMethod>> {
        self.inner
            .lock()
            .map_err(|_| CoreError::Hardware("WMI mutex poisoned".into()))
    }

    fn check(value: u32) -> CoreResult<u32> {
        if value == FAIL || value == u32::MAX {
            Err(CoreError::Hardware("ACPIMethod returned failure".into()))
        } else {
            Ok(value)
        }
    }

    fn do_method_locked(method: &AcpiMethod, command: DoMethodCommand) -> CoreResult<u32> {
        let packet = DoMethodPacket::from_command(command).encode();
        Self::check(method.call(AcpimethodKind::DoMethod.method_name(), &packet))
    }

    fn io_locked(method: &AcpiMethod, packet: MemIoPacket) -> CoreResult<u32> {
        Self::check(method.call(AcpimethodKind::MemIo.method_name(), &packet.encode()))
    }

    fn smi_locked(method: &AcpiMethod, packet: SmiPacket) -> CoreResult<u32> {
        Self::check(method.call(AcpimethodKind::Smi.method_name(), &packet.encode()))
    }

    /// EC 01.09 (`BANK0:0xEC34`) supports multi-byte burst reads (`BRAM[146] = len <= 32`)
    /// into `BRAM[160..160+len]` in a single mailbox transaction, avoiding 6 extra WMI RPCs per byte.
    fn ec_trigger_read_burst(&self, method: &AcpiMethod, start_address: u8, len: u8) -> CoreResult<()> {
        if self.ec_mailbox_dirty.load(Ordering::Relaxed) {
            if let Ok(131) = Self::io_locked(method, MemIoPacket::port_read(EC_PORT_MAILBOX, 148)) {
                let _ = Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 148, 128));
            }
        }
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 148, 0))?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 146, len))?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 144, 0))?;
        Self::io_locked(
            method,
            MemIoPacket::port_write(EC_PORT_MAILBOX, 145, start_address),
        )?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 147, 160))?;
        let mut ready = false;
        for attempt in 0..25 {
            if let Ok(0) = Self::io_locked(method, MemIoPacket::port_read(EC_PORT_MAILBOX, 147)) {
                ready = true;
                break;
            }
            if attempt < 3 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        self.ec_mailbox_dirty.store(!ready, Ordering::Relaxed);
        Ok(())
    }

    fn ec_read_burst_byte(method: &AcpiMethod, offset: u8) -> CoreResult<u8> {
        let value = Self::io_locked(
            method,
            MemIoPacket::port_read(EC_PORT_MAILBOX, 160u8.wrapping_add(offset)),
        )?;
        u8::try_from(value).map_err(|_| CoreError::Hardware("EC read out of range".into()))
    }

    fn ec_read_with_dirty(&self, method: &AcpiMethod, address: u8) -> CoreResult<u8> {
        self.ec_trigger_read_burst(method, address, 1)?;
        Self::ec_read_burst_byte(method, 0)
    }

    fn static_machine_info_locked(
        &self,
        method: &AcpiMethod,
    ) -> CoreResult<(
        Option<String>,
        Option<String>,
        Option<u8>,
        Option<String>,
        Option<u16>,
    )> {
        let mut guard = self
            .cached_static_info
            .lock()
            .map_err(|_| CoreError::Hardware("static info mutex poisoned".into()))?;
        if let Some(cached) = guard.clone() {
            return Ok(cached);
        }
        let cpu_name = read_cpu_brand_string();
        // Burst-read EC[0..6] (version 0..4 + sku at 5) and EC[50..52] (phase) in 2 transactions instead of 7
        self.ec_trigger_read_burst(method, 0, 6)?;
        let version = [
            Self::ec_read_burst_byte(method, 0)?,
            Self::ec_read_burst_byte(method, 1)?,
            Self::ec_read_burst_byte(method, 2)?,
            Self::ec_read_burst_byte(method, 3)?,
        ];
        let sku = Self::ec_read_burst_byte(method, 5)?;
        self.ec_trigger_read_burst(method, 50, 2)?;
        let phase_low = Self::ec_read_burst_byte(method, 0)?;
        let phase_high = Self::ec_read_burst_byte(method, 1)?;
        let ssid_raw = Self::do_method_locked(method, DoMethodCommand::GetSsid)?;
        let tuple = (
            cpu_name,
            Some(format!(
                "{}{}.{}{}",
                version[0] as char, version[1] as char, version[2] as char, version[3] as char
            )),
            Some(sku),
            Some(format!("{}.{}", phase_high, phase_low)),
            u16::try_from(ssid_raw).ok(),
        );
        *guard = Some(tuple.clone());
        Ok(tuple)
    }

    /// Wait until EC clears `BRAM[18]` (`0x2212`) after a `0x9B`/`0x9C` fan-table command.
    fn wait_index_cmd_done_locked(method: &AcpiMethod) {
        for attempt in 0..25 {
            if let Ok(0) = Self::index_read_locked(method, 18) {
                return;
            }
            if attempt < 3 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Read immutable SKU hardware fan RPM ceiling from Performance ROM table (`mode = 2`, step 9).
    /// Note: `EC[6]`/`EC[7]` (`0x0858`/`0x0868`) hold the active mode's `step[8]` speed and shift
    /// whenever the mode or Custom `step[8]` changes, so they cannot be used as a fixed ceiling.
    fn probe_hardware_max_rpm_locked(method: &AcpiMethod) -> Option<(u16, u16)> {
        Self::index_write_locked(method, 19, PerformanceMode::Performance.code()).ok()?;
        Self::index_write_locked(method, 20, 9).ok()?;
        Self::index_write_locked(method, 18, 155).ok()?;
        Self::wait_index_cmd_done_locked(method);
        let cpu = Self::index_read_locked(method, 48).ok()?;
        let gpu = Self::index_read_locked(method, 49).ok()?;
        let _ = Self::index_write_locked(method, 25, 0);
        if cpu >= 20 && gpu >= 20 {
            Some((u16::from(cpu) * 100, u16::from(gpu) * 100))
        } else {
            None
        }
    }

    fn fan_state_locked(&self, method: &AcpiMethod) -> CoreResult<FanState> {
        // DSDT DoMethod(8)/(9) return exact 16-bit RPM from BRAM[0x62..0x65] in 1 WMI RPC each.
        let cpu_rpm = match Self::do_method_locked(method, DoMethodCommand::GetCpuFanRpm) {
            Ok(v) if v <= 20_000 => v as u16,
            _ => u16::from(self.ec_read_with_dirty(method, 8)?) * 100,
        };
        let gpu_rpm = match Self::do_method_locked(method, DoMethodCommand::GetGpuFanRpm) {
            Ok(v) if v <= 20_000 => v as u16,
            _ => u16::from(self.ec_read_with_dirty(method, 9)?) * 100,
        };

        let mut cpu_max_rpm = self.cached_cpu_max_rpm.load(Ordering::Relaxed);
        let mut gpu_max_rpm = self.cached_gpu_max_rpm.load(Ordering::Relaxed);
        if cpu_max_rpm == 0 || gpu_max_rpm == 0 {
            if let Some((rom_cpu, rom_gpu)) = Self::probe_hardware_max_rpm_locked(method) {
                cpu_max_rpm = rom_cpu;
                gpu_max_rpm = rom_gpu;
            } else {
                cpu_max_rpm = u16::from(self.ec_read_with_dirty(method, 6)?) * 100;
                gpu_max_rpm = u16::from(self.ec_read_with_dirty(method, 7)?) * 100;
            }
            if cpu_max_rpm > 0 {
                self.cached_cpu_max_rpm.store(cpu_max_rpm, Ordering::Relaxed);
            }
            if gpu_max_rpm > 0 {
                self.cached_gpu_max_rpm.store(gpu_max_rpm, Ordering::Relaxed);
            }
        }
        Ok(FanState {
            cpu_rpm,
            gpu_rpm,
            cpu_max_rpm,
            gpu_max_rpm,
        })
    }

    fn fan_curve_locked(method: &AcpiMethod, mode: u8) -> CoreResult<FanCurve> {
        let mut steps = [FanCurveStep {
            cpu_speed: 0,
            gpu_speed: 0,
            cpu_down: 0,
            cpu_up: 0,
            gpu_down: 0,
            gpu_up: 0,
        }; 10];

        // EC populates 3 steps per group trigger (group_base = 0, 3, 6, 9) -> 4 triggers.
        // Only read the 6 active byte offsets per step (skipping unused 2, 7, 8 -> saves 30 WMI RPCs).
        for group_idx in 0..4usize {
            let group_base = (group_idx * 3) as u8;
            let count = (10 - group_idx * 3).min(3);
            let prev_cpu = if group_idx == 0 {
                0
            } else {
                steps[group_idx * 3 - 1].cpu_speed
            };
            let prev_gpu = if group_idx == 0 {
                0
            } else {
                steps[group_idx * 3 - 1].gpu_speed
            };

            let prev_cpu_up = if group_idx == 0 {
                0
            } else {
                steps[group_idx * 3 - 1].cpu_up
            };
            let prev_gpu_up = if group_idx == 0 {
                0
            } else {
                steps[group_idx * 3 - 1].gpu_up
            };

            for attempt in 0..3 {
                Self::index_write_locked(method, 19, mode)?;
                Self::index_write_locked(method, 20, group_base)?;
                Self::index_write_locked(method, 18, 155)?;
                Self::wait_index_cmd_done_locked(method);

                let mut batch = [FanCurveStep {
                    cpu_speed: 0,
                    gpu_speed: 0,
                    cpu_down: 0,
                    cpu_up: 0,
                    gpu_down: 0,
                    gpu_up: 0,
                }; 3];
                let mut monotonic = true;
                let mut last_cpu = prev_cpu;
                let mut last_gpu = prev_gpu;
                let mut last_cpu_up = prev_cpu_up;
                let mut last_gpu_up = prev_gpu_up;

                for offset in 0..count {
                    let base = 48 + (offset * 9) as u8;
                    let parsed = FanCurveStep {
                        cpu_speed: Self::index_read_locked(method, base)?,
                        gpu_speed: Self::index_read_locked(method, base + 1)?,
                        cpu_down: Self::index_read_locked(method, base + 3)?,
                        cpu_up: Self::index_read_locked(method, base + 4)?,
                        gpu_down: Self::index_read_locked(method, base + 5)?,
                        gpu_up: Self::index_read_locked(method, base + 6)?,
                    };
                    let abs_step = group_idx * 3 + offset;
                    if parsed.cpu_up < 10 || parsed.gpu_up < 10 {
                        monotonic = false;
                    }
                    if mode == 3 && abs_step < 9 && (parsed.cpu_up > 100 || parsed.gpu_up > 100) {
                        monotonic = false;
                    }
                    if abs_step > 0
                        && (parsed.cpu_speed < last_cpu
                            || parsed.gpu_speed < last_gpu
                            || parsed.cpu_up < last_cpu_up
                            || parsed.gpu_up < last_gpu_up)
                    {
                        monotonic = false;
                    }
                    last_cpu = parsed.cpu_speed;
                    last_gpu = parsed.gpu_speed;
                    last_cpu_up = parsed.cpu_up;
                    last_gpu_up = parsed.gpu_up;
                    batch[offset] = parsed;
                }
                Self::index_write_locked(method, 25, 0)?;

                for offset in 0..count {
                    steps[group_idx * 3 + offset] = batch[offset];
                }
                if monotonic || attempt == 2 {
                    break;
                }
            }
        }
        Ok(FanCurve { steps })
    }

    /// Cache immutable preset ROM fan curves (`mode != 3`), saving ~92 WMI RPCs (~370 ms)
    /// on every status refresh / preset mode switch. Custom mode (`mode == 3`) is always read live.
    fn fan_curve_cached_locked(&self, method: &AcpiMethod, mode: u8) -> CoreResult<FanCurve> {
        let is_preset = mode != PerformanceMode::Custom.code() && usize::from(mode) < 6;
        if is_preset {
            if let Ok(cache) = self.cached_preset_curves.lock() {
                if let Some(curve) = cache[usize::from(mode)] {
                    return Ok(curve);
                }
            }
        }
        let curve = Self::fan_curve_locked(method, mode)?;
        if is_preset {
            if let Ok(mut cache) = self.cached_preset_curves.lock() {
                cache[usize::from(mode)] = Some(curve);
            }
            // Performance ROM step[9] also supplies immutable SKU hardware max RPM
            if mode == PerformanceMode::Performance.code()
                && (self.cached_cpu_max_rpm.load(Ordering::Relaxed) == 0
                    || self.cached_gpu_max_rpm.load(Ordering::Relaxed) == 0)
            {
                let cpu = curve.steps[9].cpu_speed;
                let gpu = curve.steps[9].gpu_speed;
                if cpu >= 20 && gpu >= 20 {
                    self.cached_cpu_max_rpm
                        .store(u16::from(cpu) * 100, Ordering::Relaxed);
                    self.cached_gpu_max_rpm
                        .store(u16::from(gpu) * 100, Ordering::Relaxed);
                }
            }
        }
        Ok(curve)
    }

    fn ec_write_locked(method: &AcpiMethod, address: u8, data: u8) -> CoreResult<()> {
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 148, 0))?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 145, 0))?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 146, 0))?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 146, 1))?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 144, 0))?;
        Self::io_locked(
            method,
            MemIoPacket::port_write(EC_PORT_MAILBOX, 145, address),
        )?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 160, data))?;
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_MAILBOX, 147, 161))?;
        for attempt in 0..15 {
            if let Ok(0) = Self::io_locked(method, MemIoPacket::port_read(EC_PORT_MAILBOX, 147)) {
                break;
            }
            if attempt < 3 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    }

    fn index_read_locked(method: &AcpiMethod, index: u8) -> CoreResult<u8> {
        let value = Self::io_locked(method, MemIoPacket::port_read(EC_PORT_INDEX, index))?;
        u8::try_from(value).map_err(|_| CoreError::Hardware("EC index read out of range".into()))
    }

    fn index_write_locked(method: &AcpiMethod, index: u8, data: u8) -> CoreResult<()> {
        Self::io_locked(method, MemIoPacket::port_write(EC_PORT_INDEX, index, data))?;
        Ok(())
    }

    /// Mark EC eFlash NVRAM dirty (`XRAM[0x08D0] = 0x78` = `'x'`) so EC persists settings
    /// to sector `0x9400` on sleep/shutdown/mode-change. (APML commit uses `EC[199] = 183`.)
    fn notify_ec_locked(method: &AcpiMethod) -> CoreResult<()> {
        Self::ec_write_locked(method, 191, 120)
    }

    /// Match official `Wmi.SetFanFullMode`: enable `EC[65] = 1` (drives virtual 100°C curve target)
    /// AND pre-seed live PWM duty registers `EC[76]`/`EC[77]` for the current performance mode so
    /// fans jump straight to full speed instead of ramping +1 PWM step/tick from idle.
    fn set_quick_cool_locked(method: &AcpiMethod, enabled: bool) -> CoreResult<()> {
        if !enabled {
            return Self::ec_write_locked(method, 65, 0);
        }
        let code = Self::index_read_locked(method, 96)?;
        let mode = PerformanceMode::from_code(code).unwrap_or(PerformanceMode::Balanced);
        let (cpu_pwm, gpu_pwm) = match mode {
            PerformanceMode::Quiet | PerformanceMode::QuietBattery => (110, 110),
            PerformanceMode::Balanced | PerformanceMode::BalancedBattery => (132, 141),
            PerformanceMode::Performance | PerformanceMode::Custom => (156, 176),
        };
        Self::ec_write_locked(method, 65, 1)?;
        Self::ec_write_locked(method, 76, cpu_pwm)?;
        Self::ec_write_locked(method, 77, gpu_pwm)
    }

    fn prefs_path() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))?;
        Some(base.join("XPtera").join("light_prefs.json"))
    }

    fn load_light_prefs() -> PersistedLightPrefs {
        let Some(path) = Self::prefs_path() else {
            return PersistedLightPrefs::default();
        };
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save_light_prefs(prefs: &PersistedLightPrefs) {
        let Some(path) = Self::prefs_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(prefs) {
            let _ = fs::write(path, json);
        }
    }

    fn open_hid_device(&self) -> CoreResult<hidapi::HidDevice> {
        let mut guard = self
            .cached_hid
            .lock()
            .map_err(|_| CoreError::Hardware("HID cache mutex poisoned".into()))?;
        // Fast path: reuse initialized HidApi + cached device path (avoids SetupAPI USB scan)
        if let Some((ref api, ref path)) = *guard {
            if let Ok(dev) = api.0.open_path(path.as_c_str()) {
                return Ok(dev);
            }
        }

        let api = hidapi::HidApi::new()
            .map_err(|error| CoreError::Hardware(format!("HID init failed: {error}")))?;
        let path = api
            .device_list()
            .find(|info| {
                info.vendor_id() == LIGHT_VENDOR_ID
                    && info.product_id() == LIGHT_PRODUCT_ID
                    && info.interface_number() == i32::from(LIGHT_INTERFACE_NUMBER)
            })
            .map(|info| info.path().to_owned())
            .ok_or_else(|| CoreError::Hardware("BYD lighting interface not found".into()))?;
        let dev = api
            .open_path(path.as_c_str())
            .map_err(|error| CoreError::Hardware(format!("HID open failed: {error}")))?;
        *guard = Some((SendHidApi(api), path));
        Ok(dev)
    }

    fn send_hid_frame(device: &hidapi::HidDevice, frame: LightFrame) -> CoreResult<()> {
        let bytes = frame.encode();
        let written = device
            .write(&bytes)
            .map_err(|error| CoreError::Hardware(format!("HID write failed: {error}")))?;
        if written != bytes.len() {
            return Err(CoreError::Hardware("short HID write".into()));
        }
        Ok(())
    }

    fn query_light_info(&self) -> CoreResult<LightInfo> {
        let device = self.open_hid_device()?;
        Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Info.into()))?;
        let mut response = [0u8; 64];
        let read = device
            .read_timeout(&mut response, 2000)
            .map_err(|error| CoreError::Hardware(format!("HID read failed: {error}")))?;
        if read < 6 {
            return Err(CoreError::Hardware("short HID response".into()));
        }
        Ok(LightInfo::parse_response(&response))
    }
}

impl Backend for WindowsBackend {
    fn id(&self) -> &'static str {
        "windows-acpimethod"
    }

    fn capabilities(&self) -> CapabilityReport {
        CapabilityReport {
            ec_wmi: true,
            fan_curve: true,
            power_limits: true,
            mux: true,
            lighting: self.open_hid_device().is_ok(),
            battery_health: true,
            usb_charging: true,
            events: true,
            quick_cool: true,
            win_key_lock: true,
            fn_key_lock: true,
            auto_power_on: true,
            fan_sensitivity: true,
            ec_sleep_days: true,
            gpu_telemetry: self.nvml.query().available,
        }
    }

    fn machine_info(&self) -> CoreResult<MachineInfo> {
        let method = self.lock_wmi()?;
        let (cpu_name, ec_version, sku_id, phase, ssid) = self.static_machine_info_locked(&method)?;
        let ec_online = Self::do_method_locked(&method, DoMethodCommand::GetEcStatus)? == 1;
        let dgpu_online = Self::do_method_locked(&method, DoMethodCommand::GetDgpuStatus)? == 1;
        Ok(MachineInfo {
            cpu_name,
            ec_version,
            sku_id,
            phase,
            ssid,
            ec_online,
            dgpu_online,
        })
    }

    fn power_state(&self) -> CoreResult<PowerState> {
        if let Some(fast) = fast_win32_power_state() {
            return Ok(fast);
        }
        let method = self.lock_wmi()?;
        self.ec_trigger_read_burst(&method, 15, 2)?;
        let flags = Self::ec_read_burst_byte(&method, 0)?;
        let battery = Self::ec_read_burst_byte(&method, 1)?;
        Ok(PowerState {
            ac_online: flags & 0x10 != 0,
            battery_percent: battery.min(100),
        })
    }

    fn thermal_state(&self) -> CoreResult<ThermalState> {
        let method = self.lock_wmi()?;
        let cpu = Self::do_method_locked(&method, DoMethodCommand::GetCpuTemperature)? as u8;
        let gpu = Self::do_method_locked(&method, DoMethodCommand::GetGpuTemperature)
            .unwrap_or(0) as u8;
        Ok(ThermalState {
            cpu_temperature: cpu,
            gpu_temperature: gpu,
        })
    }

    fn fan_state(&self) -> CoreResult<FanState> {
        let method = self.lock_wmi()?;
        self.fan_state_locked(&method)
    }

    fn performance_mode(&self) -> CoreResult<PerformanceMode> {
        let method = self.lock_wmi()?;
        let code = Self::index_read_locked(&method, 96)?;
        PerformanceMode::from_code(code)
            .ok_or_else(|| CoreError::Hardware(format!("unknown performance mode: {code}")))
    }

    fn set_performance_mode(&self, mode: PerformanceMode) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        let ac_online = match fast_win32_power_state() {
            Some(pwr) => pwr.ac_online,
            None => self.ec_read_with_dirty(&method, 15)? & 0x10 != 0,
        };
        let safe_mode = mode.safe_request(ac_online);
        // Write active performance mode directly to BRAM[96] (`0x2260`) and mark eFlash dirty.
        // (`BRAM[112]` / `0x2270` is unreferenced in EC 01.09, and Quick Cool `BRAM[102]` is
        // enforced automatically across mode switches by EC task `0x8A39`.)
        Self::index_write_locked(&method, 96, safe_mode.code())?;
        Self::notify_ec_locked(&method)?;

        // Match official `Page1VM.ModeChange`: re-seed PWM targets when switching mode under Quick Cool.
        if Self::index_read_locked(&method, 102).unwrap_or(0) == 1 {
            let _ = Self::set_quick_cool_locked(&method, true);
        }

        // Clear custom overheat-cutoff (bit 4) & fan sensitivity (bit 5) when leaving Custom mode.
        if safe_mode != PerformanceMode::Custom {
            let flags = self.ec_read_with_dirty(&method, 112)?;
            let cleaned = flags & !0x30;
            if cleaned != flags {
                Self::ec_write_locked(&method, 112, cleaned)?;
                Self::notify_ec_locked(&method)?;
            }
        }
        Ok(())
    }

    fn quick_cool(&self) -> CoreResult<bool> {
        let method = self.lock_wmi()?;
        Ok(Self::index_read_locked(&method, 102)? == 1)
    }

    fn set_quick_cool(&self, enabled: bool) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        Self::set_quick_cool_locked(&method, enabled)
    }

    fn power_limits(&self) -> CoreResult<PowerLimits> {
        let method = self.lock_wmi()?;
        let flags = self.ec_read_with_dirty(&method, 112)?;
        self.ec_trigger_read_burst(&method, 195, 4)?;
        Ok(PowerLimits {
            spl: Self::ec_read_burst_byte(&method, 0)?,
            sppt: Self::ec_read_burst_byte(&method, 1)?,
            fppt: Self::ec_read_burst_byte(&method, 2)?,
            tjmax: Self::ec_read_burst_byte(&method, 3)?,
            tjmax_enabled: flags & 0x10 != 0,
        })
    }

    fn set_power_limits(&self, limits: PowerLimits) -> CoreResult<()> {
        limits.validate()?;
        let method = self.lock_wmi()?;
        // 1) EC overheat emergency power-off enable (`EC[112]` bit 4) & threshold (`EC[198]` = `0x03FF`).
        //    Only write `EC[198]` when enabled or within valid non-reset bounds (86..=120).
        let flags = self.ec_read_with_dirty(&method, 112)?;
        let flags = if limits.tjmax_enabled {
            flags | 0x10
        } else {
            flags & !0x10
        };
        Self::ec_write_locked(&method, 112, flags)?;
        if limits.tjmax_enabled || (86..=120).contains(&limits.tjmax) {
            Self::ec_write_locked(&method, 198, limits.tjmax)?;
        }

        // 2) Custom AC SPL / sPPT / fPPT (`EC[195..197]`), commit APML (`EC[199] = 183`),
        //    and mark eFlash dirty (`EC[191] = 120`) once.
        Self::ec_write_locked(&method, 195, limits.spl)?;
        Self::ec_write_locked(&method, 196, limits.sppt)?;
        Self::ec_write_locked(&method, 197, limits.fppt)?;
        Self::ec_write_locked(&method, 199, 183)?;
        Self::notify_ec_locked(&method)
    }

    fn battery_health(&self) -> CoreResult<BatteryHealthMode> {
        let method = self.lock_wmi()?;
        self.ec_trigger_read_burst(&method, 112, 8)?;
        let flags = Self::ec_read_burst_byte(&method, 0)?;
        if flags & 0x02 == 0 {
            return Ok(BatteryHealthMode::Standard);
        }
        let code = Self::ec_read_burst_byte(&method, 7)?;
        Ok(BatteryHealthMode::from_code(code).unwrap_or(BatteryHealthMode::Standard))
    }

    fn set_battery_health(&self, mode: BatteryHealthMode) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        let flags = self.ec_read_with_dirty(&method, 112)?;
        let flags = if mode == BatteryHealthMode::Standard {
            flags & !0x02
        } else {
            flags | 0x02
        };
        Self::ec_write_locked(&method, 112, flags)?;
        Self::ec_write_locked(&method, 119, mode.code())?;
        Self::notify_ec_locked(&method)
    }

    fn light_state(&self) -> CoreResult<LightState> {
        let info = self.query_light_info()?;
        let prefs = Self::load_light_prefs();
        Ok(LightState {
            enabled: info.enabled,
            brightness_percent: info.brightness_percent,
            red: prefs.red,
            green: prefs.green,
            blue: prefs.blue,
            effect: prefs.effect,
            color_specify: prefs.color_specify,
            sleep_seconds: prefs.sleep_seconds,
            win_key_locked: info.win_key_locked,
            fn_key_locked: info.fn_key_locked || prefs.fn_key_locked,
        })
    }

    fn set_light_state(&self, state: LightState) -> CoreResult<()> {
        let device = self.open_hid_device()?;
        let mut prefs = Self::load_light_prefs();
        prefs.red = state.red;
        prefs.green = state.green;
        prefs.blue = state.blue;
        prefs.effect = state.effect;
        prefs.color_specify = state.color_specify;
        Self::save_light_prefs(&prefs);

        if !state.enabled {
            Self::send_hid_frame(&device, LightFrame::new(KeyboardCommand::Off.into()))?;
            std::thread::sleep(Duration::from_millis(15));
            Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Save.into()))?;
            return Ok(());
        }

        let brightness = ((u16::from(state.brightness_percent) * 255 + 50) / 100).min(255) as u8;
        let command = match state.effect {
            LightEffect::Always => KeyboardCommand::Always,
            LightEffect::Breath => KeyboardCommand::Breath,
            LightEffect::GradualChange => KeyboardCommand::GradualChange,
            LightEffect::Flow => KeyboardCommand::Flow,
            LightEffect::Wave => KeyboardCommand::Wave,
            LightEffect::StarLight => KeyboardCommand::StarLight,
            LightEffect::Ripples => KeyboardCommand::Ripples,
            LightEffect::Snake => KeyboardCommand::Snake,
            LightEffect::Mark => KeyboardCommand::Mark,
            LightEffect::Radar => KeyboardCommand::Radar,
            LightEffect::Music => KeyboardCommand::Music,
        };

        // Match official Page2.cs sequence:
        // 1) Power ON keyboard light first (critical when light was previously OFF)
        Self::send_hid_frame(
            &device,
            LightFrame::new(KeyboardCommand::On.into())
                .with_rgbl(state.red, state.green, state.blue, brightness, false),
        )?;
        std::thread::sleep(Duration::from_millis(20));

        // 2) Apply color/effect with proper color_specify flag
        let color_specify = match state.effect {
            LightEffect::Always => true,
            LightEffect::GradualChange => false,
            _ => state.color_specify,
        };
        Self::send_hid_frame(
            &device,
            LightFrame::new(command.into()).with_rgbl(
                state.red,
                state.green,
                state.blue,
                brightness,
                color_specify,
            ),
        )?;
        std::thread::sleep(Duration::from_millis(20));

        // 3) Save to MCU flash so it persists across reboots
        Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Save.into()))
    }

    fn reset_light(&self) -> CoreResult<()> {
        let device = self.open_hid_device()?;
        Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Reset.into()))?;
        std::thread::sleep(Duration::from_millis(20));
        Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Save.into()))?;
        Self::save_light_prefs(&PersistedLightPrefs::default());
        Ok(())
    }

    fn set_light_sleep_seconds(&self, seconds: u16) -> CoreResult<()> {
        let device = self.open_hid_device()?;
        Self::send_hid_frame(&device, LightFrame::auto_close_timeout(seconds))?;
        std::thread::sleep(Duration::from_millis(15));
        Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Save.into()))?;
        let mut prefs = Self::load_light_prefs();
        prefs.sleep_seconds = seconds;
        Self::save_light_prefs(&prefs);
        Ok(())
    }

    fn usb_charging(&self) -> CoreResult<bool> {
        let method = self.lock_wmi()?;
        let value = Self::smi_locked(&method, SmiPacket::read(3))?;
        Ok(value == 1)
    }

    fn set_usb_charging(&self, enabled: bool) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        Self::ec_write_locked(&method, 78, u8::from(enabled) * 2)?;
        Self::smi_locked(&method, SmiPacket::write(3, 0, u8::from(enabled)))?;
        Ok(())
    }

    fn gpu_mode(&self) -> CoreResult<GpuMode> {
        let method = self.lock_wmi()?;
        let mut code = self.ec_read_with_dirty(&method, 192)?;
        let mut retries = 3;
        while code > 3 && retries > 0 {
            code = self.ec_read_with_dirty(&method, 192)?;
            retries -= 1;
        }
        Ok(GpuMode::from_code(code))
    }

    fn set_gpu_mode(&self, mode: GpuMode) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        Self::ec_write_locked(&method, 192, mode.code())
    }

    fn set_win_key_lock(&self, enabled: bool) -> CoreResult<()> {
        let prefs = Self::load_light_prefs();
        let ec_sleep_on = self.ec_sleep().map(|s| s.enabled).unwrap_or(false);
        let device = self.open_hid_device()?;
        Self::send_hid_frame(
            &device,
            LightFrame::key_operation(enabled, prefs.fn_key_locked, ec_sleep_on),
        )?;
        std::thread::sleep(Duration::from_millis(15));
        Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Save.into()))
    }

    fn set_fn_key_lock(&self, enabled: bool) -> CoreResult<()> {
        let win_locked = self
            .query_light_info()
            .map(|info| info.win_key_locked)
            .unwrap_or(false);
        let ec_sleep_on = self.ec_sleep().map(|s| s.enabled).unwrap_or(false);
        let device = self.open_hid_device()?;
        Self::send_hid_frame(
            &device,
            LightFrame::key_operation(win_locked, enabled, ec_sleep_on),
        )?;
        std::thread::sleep(Duration::from_millis(15));
        Self::send_hid_frame(&device, LightFrame::new(DeviceCommand::Save.into()))?;
        let mut prefs = Self::load_light_prefs();
        prefs.fn_key_locked = enabled;
        Self::save_light_prefs(&prefs);
        Ok(())
    }

    fn auto_power_on(&self) -> CoreResult<bool> {
        let method = self.lock_wmi()?;
        Ok(self.ec_read_with_dirty(&method, 112)? & 0x04 != 0)
    }

    fn set_auto_power_on(&self, enabled: bool) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        let flags = self.ec_read_with_dirty(&method, 112)?;
        let flags = if enabled { flags | 0x04 } else { flags & !0x04 };
        Self::ec_write_locked(&method, 112, flags)?;
        Self::notify_ec_locked(&method)
    }

    fn fan_curve(&self) -> CoreResult<FanCurve> {
        let method = self.lock_wmi()?;
        let mode = Self::index_read_locked(&method, 96)?;
        self.fan_curve_cached_locked(&method, mode)
    }

    fn set_fan_curve(&self, curve: FanCurve) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        for step in 0..10 {
            let s = curve.steps[step];
            let bytes = [
                s.cpu_speed,
                s.gpu_speed,
                0,
                s.cpu_down,
                s.cpu_up,
                s.gpu_down,
                s.gpu_up,
                0,
                0,
            ];
            Self::index_write_locked(&method, 20, step as u8)?;
            for (k, byte) in bytes.iter().enumerate() {
                Self::index_write_locked(&method, 48 + k as u8, *byte)?;
            }
            Self::index_write_locked(&method, 25, 0)?;
            // `0x9C` (156) writes step to `0x941B + step*6` and marks `0x08D0 = 0x78` (eFlash dirty).
            Self::index_write_locked(&method, 18, 156)?;
            Self::wait_index_cmd_done_locked(&method);
            let _ = Self::index_read_locked(&method, 25)?;
        }
        // Trigger `0x829C` once after all 10 steps are written to reload live Custom fan RAM.
        Self::ec_write_locked(&method, 201, 121)
    }

    fn fan_sensitivity(&self) -> CoreResult<FanSensitivity> {
        let method = self.lock_wmi()?;
        let enabled = self.ec_read_with_dirty(&method, 112)? & 0x20 != 0;
        if !enabled {
            return Ok(FanSensitivity::Default);
        }
        let value = self.ec_read_with_dirty(&method, 200)?;
        Ok(FanSensitivity::from_code(value).unwrap_or(FanSensitivity::Default))
    }

    fn set_fan_sensitivity(&self, sensitivity: FanSensitivity) -> CoreResult<()> {
        let method = self.lock_wmi()?;
        let flags = self.ec_read_with_dirty(&method, 112)?;
        match sensitivity {
            FanSensitivity::Default => {
                Self::ec_write_locked(&method, 112, flags & !0x20)?;
            }
            FanSensitivity::Fast | FanSensitivity::Slow => {
                Self::ec_write_locked(&method, 112, flags | 0x20)?;
                Self::ec_write_locked(&method, 200, sensitivity.code())?;
            }
        }
        Self::notify_ec_locked(&method)
    }

    fn ec_sleep(&self) -> CoreResult<EcSleepState> {
        let method = self.lock_wmi()?;
        let enabled = self.ec_read_with_dirty(&method, 112)? & 0x08 != 0;
        let days = self.ec_read_with_dirty(&method, 202)?;
        Ok(EcSleepState { enabled, days })
    }

    fn set_ec_sleep(&self, state: EcSleepState) -> CoreResult<()> {
        state.validate()?;
        let method = self.lock_wmi()?;
        let flags = self.ec_read_with_dirty(&method, 112)?;
        let flags = if state.enabled {
            Self::ec_write_locked(&method, 202, state.days)?;
            flags | 0x08
        } else {
            flags & !0x08
        };
        Self::ec_write_locked(&method, 112, flags)?;
        Self::notify_ec_locked(&method)?;
        drop(method);

        // Also sync shutdown-battery-display bit with USB MCU like official Page3ViewModel
        if let Ok(info) = self.query_light_info() {
            let prefs = Self::load_light_prefs();
            if let Ok(device) = self.open_hid_device() {
                let _ = Self::send_hid_frame(
                    &device,
                    LightFrame::key_operation(
                        info.win_key_locked,
                        prefs.fn_key_locked,
                        state.enabled,
                    ),
                );
            }
        }
        Ok(())
    }

    fn gpu_telemetry(&self) -> CoreResult<GpuTelemetry> {
        // Gate NVML behind EC dGPU online check so we never wake a sleeping dGPU in Hybrid mode
        let dgpu_online = {
            let method = self.lock_wmi()?;
            Self::do_method_locked(&method, DoMethodCommand::GetDgpuStatus).unwrap_or(0) == 1
        };
        if !dgpu_online {
            return Ok(GpuTelemetry::default());
        }
        Ok(self.nvml.query())
    }

    fn cpu_telemetry(&self) -> CoreResult<CpuTelemetry> {
        Ok(self.cpu.query())
    }

    fn telemetry(&self) -> CoreResult<TelemetrySnapshot> {
        self.telemetry_with_options(true)
    }

    fn telemetry_with_options(&self, include_gpu_detail: bool) -> CoreResult<TelemetrySnapshot> {
        let power_state = fast_win32_power_state();
        let (thermal_state, fan_state, power_state, performance_mode, quick_cool, dgpu_online) = {
            let method = self.lock_wmi()?;
            let dgpu = Self::do_method_locked(&method, DoMethodCommand::GetDgpuStatus)
                .unwrap_or(0)
                == 1;
            let cpu = Self::do_method_locked(&method, DoMethodCommand::GetCpuTemperature)? as u8;
            let gpu = if dgpu {
                Self::do_method_locked(&method, DoMethodCommand::GetGpuTemperature).unwrap_or(0)
                    as u8
            } else {
                0
            };
            let fan = self.fan_state_locked(&method)?;
            let pwr = match power_state {
                Some(fast) => fast,
                None => {
                    self.ec_trigger_read_burst(&method, 15, 2)?;
                    let flags = Self::ec_read_burst_byte(&method, 0)?;
                    let battery = Self::ec_read_burst_byte(&method, 1)?;
                    PowerState {
                        ac_online: flags & 0x10 != 0,
                        battery_percent: battery.min(100),
                    }
                }
            };
            let mode_code = Self::index_read_locked(&method, 96)?;
            let mode = PerformanceMode::from_code(mode_code).ok_or_else(|| {
                CoreError::Hardware(format!("unknown performance mode: {mode_code}"))
            })?;
            let qcool = Self::index_read_locked(&method, 102).unwrap_or(0) == 1;
            (
                ThermalState {
                    cpu_temperature: cpu,
                    gpu_temperature: gpu,
                },
                fan,
                pwr,
                mode,
                qcool,
                dgpu,
            )
        };
        let cpu_telemetry = self.cpu.query();
        let gpu_telemetry = if dgpu_online && include_gpu_detail {
            self.nvml.query()
        } else {
            GpuTelemetry::default()
        };
        Ok(TelemetrySnapshot {
            thermal_state,
            fan_state,
            power_state,
            performance_mode,
            quick_cool,
            cpu_telemetry,
            gpu_telemetry,
        })
    }

    fn status(&self) -> CoreResult<SystemStatus> {
        let power_fast = fast_win32_power_state();
        let (
            machine_info,
            thermal_state,
            fan_state,
            performance_mode,
            power_limits,
            battery_health,
            power_state,
            quick_cool,
            usb_charging,
            gpu_mode,
            auto_power_on,
            fan_curve,
            fan_sensitivity,
            ec_sleep,
        ) = {
            let method = self.lock_wmi()?;
            let (cpu_name, ec_version, sku_id, phase, ssid) = self.static_machine_info_locked(&method)?;
            let ec_online = Self::do_method_locked(&method, DoMethodCommand::GetEcStatus)? == 1;
            let dgpu_online = Self::do_method_locked(&method, DoMethodCommand::GetDgpuStatus)? == 1;
            let machine_info = MachineInfo {
                cpu_name,
                ec_version,
                sku_id,
                phase,
                ssid,
                ec_online,
                dgpu_online,
            };

            let cpu = Self::do_method_locked(&method, DoMethodCommand::GetCpuTemperature)? as u8;
            let gpu = if dgpu_online {
                Self::do_method_locked(&method, DoMethodCommand::GetGpuTemperature).unwrap_or(0)
                    as u8
            } else {
                0
            };
            let thermal_state = ThermalState {
                cpu_temperature: cpu,
                gpu_temperature: gpu,
            };

            let mode_code = Self::index_read_locked(&method, 96)?;
            let performance_mode = PerformanceMode::from_code(mode_code).ok_or_else(|| {
                CoreError::Hardware(format!("unknown performance mode: {mode_code}"))
            })?;

            // Read fan curve before fan_state so Performance ROM step[9] primes cached_*_max_rpm
            let fan_curve = self.fan_curve_cached_locked(&method, mode_code).unwrap_or_default();
            let fan_state = self.fan_state_locked(&method)?;

            // Burst 1: EC[112..120] -> flags_112 ([0]) + battery_health ([7]) in ONE mailbox transaction
            self.ec_trigger_read_burst(&method, 112, 8)?;
            let flags_112 = Self::ec_read_burst_byte(&method, 0)?;
            let battery_health = if flags_112 & 0x02 == 0 {
                BatteryHealthMode::Standard
            } else {
                let code = Self::ec_read_burst_byte(&method, 7)?;
                BatteryHealthMode::from_code(code).unwrap_or(BatteryHealthMode::Standard)
            };

            // Burst 2: EC[192..203] -> gpu_mode ([0]), spl/sppt/fppt/tjmax ([3..7]), sensitivity ([8]), ec_sleep days ([10])
            self.ec_trigger_read_burst(&method, 192, 11)?;
            let mut gpu_code = Self::ec_read_burst_byte(&method, 0)?;
            let power_limits = PowerLimits {
                spl: Self::ec_read_burst_byte(&method, 3)?,
                sppt: Self::ec_read_burst_byte(&method, 4)?,
                fppt: Self::ec_read_burst_byte(&method, 5)?,
                tjmax: Self::ec_read_burst_byte(&method, 6)?,
                tjmax_enabled: flags_112 & 0x10 != 0,
            };
            let fan_sensitivity = if flags_112 & 0x20 == 0 {
                FanSensitivity::Default
            } else {
                Self::ec_read_burst_byte(&method, 8)
                    .ok()
                    .and_then(FanSensitivity::from_code)
                    .unwrap_or(FanSensitivity::Default)
            };
            let ec_sleep = EcSleepState {
                enabled: flags_112 & 0x08 != 0,
                days: Self::ec_read_burst_byte(&method, 10).unwrap_or(3),
            };

            let mut retries = 3;
            while gpu_code > 3 && retries > 0 {
                gpu_code = self.ec_read_with_dirty(&method, 192)?;
                retries -= 1;
            }
            let gpu_mode = GpuMode::from_code(gpu_code);

            let power_state = match power_fast {
                Some(fast) => fast,
                None => {
                    self.ec_trigger_read_burst(&method, 15, 2)?;
                    let flags = Self::ec_read_burst_byte(&method, 0)?;
                    let battery = Self::ec_read_burst_byte(&method, 1)?;
                    PowerState {
                        ac_online: flags & 0x10 != 0,
                        battery_percent: battery.min(100),
                    }
                }
            };

            let quick_cool = Self::index_read_locked(&method, 102).unwrap_or(0) == 1;
            let usb_charging = Self::smi_locked(&method, SmiPacket::read(3)).unwrap_or(0) == 1;
            let auto_power_on = flags_112 & 0x04 != 0;

            (
                machine_info,
                thermal_state,
                fan_state,
                performance_mode,
                power_limits,
                battery_health,
                power_state,
                quick_cool,
                usb_charging,
                gpu_mode,
                auto_power_on,
                fan_curve,
                fan_sensitivity,
                ec_sleep,
            )
        };

        let light_state = self.light_state().unwrap_or_default();
        let cpu_telemetry = self.cpu.query();
        let gpu_telemetry = if machine_info.dgpu_online {
            self.nvml.query()
        } else {
            GpuTelemetry::default()
        };

        Ok(SystemStatus {
            machine_info,
            thermal_state,
            fan_state,
            performance_mode,
            power_limits,
            battery_health,
            power_state,
            quick_cool,
            light_state,
            usb_charging,
            gpu_mode,
            auto_power_on,
            fan_curve,
            fan_sensitivity,
            ec_sleep,
            cpu_telemetry,
            gpu_telemetry,
        })
    }
}
