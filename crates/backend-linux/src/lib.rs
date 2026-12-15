#![cfg(target_os = "linux")]

mod cpu;
mod hid;
mod nvml;
mod sysfs;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use xptera_core::{
    Backend, BatteryHealthMode, CapabilityReport, CoreError, CoreResult, CpuTelemetry,
    EcSleepState, FanCurve, FanCurveStep, FanSensitivity, FanState, GpuMode, GpuTelemetry,
    LightEffect, LightState, MachineInfo, PerformanceMode, PowerLimits, PowerState, SystemStatus,
    TelemetrySnapshot, ThermalState,
};
use xptera_proto::{DeviceCommand, KeyboardCommand, LightFrame};

use crate::cpu::CpuMonitor;
use crate::nvml::NvmlSession;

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

pub struct LinuxBackend {
    wmi_dir: PathBuf,
    cpu_name: Option<String>,
    cpu: CpuMonitor,
    nvml: NvmlSession,
}

struct RawTelemetry {
    cpu_temp: u8,
    gpu_temp: u8,
    cpu_rpm: u16,
    gpu_rpm: u16,
    cpu_max_rpm: u16,
    gpu_max_rpm: u16,
    mode_code: u8,
    quick_cool: bool,
    dgpu_online: bool,
    charge_mode: Option<bool>,
}

impl LinuxBackend {
    pub fn open() -> CoreResult<Self> {
        let wmi_dir = sysfs::find_wmi_sysfs_dir()?;
        Ok(Self {
            wmi_dir,
            cpu_name: sysfs::read_cpu_brand_string(),
            cpu: CpuMonitor::new(),
            nvml: NvmlSession::new(),
        })
    }

    fn prefs_path() -> Option<PathBuf> {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("xptera").join("light_prefs.json"));
            }
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join(".config").join("xptera").join("light_prefs.json"))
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

    fn read_raw_telemetry(&self) -> CoreResult<RawTelemetry> {
        let raw = sysfs::read_attr(&self.wmi_dir, "telemetry")?;
        let parts: Vec<&str> = raw.split_whitespace().collect();
        if parts.len() < 9 {
            return Err(CoreError::Hardware(format!("unexpected telemetry format: {raw}")));
        }
        let parse_u16 = |s: &str| {
            s.parse::<u16>()
                .map_err(|_| CoreError::Hardware(format!("invalid telemetry number: {s}")))
        };
        let parse_u8 = |s: &str| {
            s.parse::<u8>()
                .map_err(|_| CoreError::Hardware(format!("invalid telemetry byte: {s}")))
        };
        Ok(RawTelemetry {
            cpu_temp: parse_u8(parts[0])?,
            gpu_temp: parse_u8(parts[1])?,
            cpu_rpm: parse_u16(parts[2])?,
            gpu_rpm: parse_u16(parts[3])?,
            cpu_max_rpm: parse_u16(parts[4])?,
            gpu_max_rpm: parse_u16(parts[5])?,
            mode_code: parse_u8(parts[6])?,
            quick_cool: parts[7] == "1",
            dgpu_online: parts[8] == "1",
            charge_mode: parts.get(9).map(|v| *v == "1"),
        })
    }

    fn resolve_power_state(&self, ec_charge_mode: Option<bool>) -> PowerState {
        let mut power = sysfs::read_linux_power_state();
        if let Some(charge_mode) = ec_charge_mode {
            power.charge_mode = charge_mode;
            if charge_mode {
                power.ac_online = true;
            }
        }
        power
    }
}

impl Backend for LinuxBackend {
    fn id(&self) -> &'static str {
        "linux-xptera-wmi"
    }

    fn capabilities(&self) -> CapabilityReport {
        CapabilityReport {
            ec_wmi: true,
            fan_curve: true,
            power_limits: true,
            mux: true,
            lighting: hid::hid_available(),
            battery_health: true,
            usb_charging: true,
            events: true,
            quick_cool: true,
            win_key_lock: hid::hid_available(),
            fn_key_lock: hid::hid_available(),
            auto_power_on: true,
            fan_sensitivity: true,
            ec_sleep_days: true,
            gpu_telemetry: self.nvml.query().available,
        }
    }

    fn machine_info(&self) -> CoreResult<MachineInfo> {
        let text = sysfs::read_attr(&self.wmi_dir, "machine_info")?;
        let mut info = MachineInfo {
            cpu_name: self.cpu_name.clone(),
            ec_version: None,
            sku_id: None,
            phase: None,
            ssid: None,
            ec_online: true,
            dgpu_online: false,
        };
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "ec_version" if !v.trim().is_empty() => info.ec_version = Some(v.trim().to_string()),
                    "sku_id" => info.sku_id = v.trim().parse().ok(),
                    "phase" if !v.trim().is_empty() => info.phase = Some(v.trim().to_string()),
                    "ssid" => info.ssid = v.trim().parse().ok(),
                    "ec_online" => info.ec_online = v.trim() == "1",
                    "dgpu_online" => info.dgpu_online = v.trim() == "1",
                    _ => {}
                }
            }
        }
        Ok(info)
    }

    fn power_state(&self) -> CoreResult<PowerState> {
        let ec_charge_mode = self.read_raw_telemetry().ok().and_then(|t| t.charge_mode);
        Ok(self.resolve_power_state(ec_charge_mode))
    }

    fn thermal_state(&self) -> CoreResult<ThermalState> {
        let t = self.read_raw_telemetry()?;
        Ok(ThermalState {
            cpu_temperature: t.cpu_temp,
            gpu_temperature: t.gpu_temp,
        })
    }

    fn fan_state(&self) -> CoreResult<FanState> {
        let t = self.read_raw_telemetry()?;
        Ok(FanState {
            cpu_rpm: t.cpu_rpm,
            gpu_rpm: t.gpu_rpm,
            cpu_max_rpm: t.cpu_max_rpm,
            gpu_max_rpm: t.gpu_max_rpm,
        })
    }

    fn performance_mode(&self) -> CoreResult<PerformanceMode> {
        let code = sysfs::read_attr(&self.wmi_dir, "performance_mode")?
            .parse::<u8>()
            .map_err(|_| CoreError::Hardware("invalid performance_mode".into()))?;
        PerformanceMode::from_code(code)
            .ok_or_else(|| CoreError::Hardware(format!("unknown performance mode: {code}")))
    }

    fn set_performance_mode(&self, mode: PerformanceMode) -> CoreResult<()> {
        let charge_mode = self
            .power_state()
            .map(|p| p.charge_mode)
            .unwrap_or_else(|_| sysfs::read_linux_power_state().ac_online);
        let safe_mode = mode.safe_request(charge_mode);
        sysfs::write_attr(&self.wmi_dir, "performance_mode", &safe_mode.code().to_string())?;

        // Keep desktop power-profiles-daemon & amd-pmf synchronized on preset modes (best-effort)
        let ppd_profile = match safe_mode {
            PerformanceMode::Quiet | PerformanceMode::QuietBattery => Some("power-saver"),
            PerformanceMode::Balanced | PerformanceMode::BalancedBattery => Some("balanced"),
            PerformanceMode::Performance => Some("performance"),
            PerformanceMode::Custom => None,
        };
        if let Some(profile) = ppd_profile {
            let _ = std::process::Command::new("powerprofilesctl")
                .args(["set", profile])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        Ok(())
    }

    fn quick_cool(&self) -> CoreResult<bool> {
        Ok(sysfs::read_attr(&self.wmi_dir, "quick_cool")? == "1")
    }

    fn set_quick_cool(&self, enabled: bool) -> CoreResult<()> {
        sysfs::write_attr(&self.wmi_dir, "quick_cool", if enabled { "1" } else { "0" })
    }

    fn power_limits(&self) -> CoreResult<PowerLimits> {
        let raw = sysfs::read_attr(&self.wmi_dir, "power_limits")?;
        let parts: Vec<&str> = raw.split_whitespace().collect();
        if parts.len() < 5 {
            return Err(CoreError::Hardware(format!("invalid power_limits: {raw}")));
        }
        let parse_u8 = |s: &str| {
            s.parse::<u8>()
                .map_err(|_| CoreError::Hardware(format!("invalid power limit byte: {s}")))
        };
        Ok(PowerLimits {
            spl: parse_u8(parts[0])?,
            sppt: parse_u8(parts[1])?,
            fppt: parse_u8(parts[2])?,
            tjmax: parse_u8(parts[3])?,
            tjmax_enabled: parts[4] == "1",
        })
    }

    fn set_power_limits(&self, limits: PowerLimits) -> CoreResult<()> {
        limits.validate()?;
        let payload = format!(
            "{} {} {} {} {}",
            limits.spl,
            limits.sppt,
            limits.fppt,
            limits.tjmax,
            u8::from(limits.tjmax_enabled)
        );
        sysfs::write_attr(&self.wmi_dir, "power_limits", &payload)
    }

    fn battery_health(&self) -> CoreResult<BatteryHealthMode> {
        match sysfs::read_attr(&self.wmi_dir, "battery_health")?.as_str() {
            "balanced" => Ok(BatteryHealthMode::Balanced),
            "long-life" | "long_life" => Ok(BatteryHealthMode::LongLife),
            _ => Ok(BatteryHealthMode::Standard),
        }
    }

    fn set_battery_health(&self, mode: BatteryHealthMode) -> CoreResult<()> {
        sysfs::write_attr(&self.wmi_dir, "battery_health", mode.label())
    }

    fn light_state(&self) -> CoreResult<LightState> {
        let info = hid::query_light_info()?;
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
        let mut device = hid::open_hidraw()?;
        let mut prefs = Self::load_light_prefs();
        prefs.red = state.red;
        prefs.green = state.green;
        prefs.blue = state.blue;
        prefs.effect = state.effect;
        prefs.color_specify = state.color_specify;
        Self::save_light_prefs(&prefs);

        if !state.enabled {
            hid::send_frame(&mut device, LightFrame::new(KeyboardCommand::Off.into()))?;
            std::thread::sleep(Duration::from_millis(15));
            hid::send_frame(&mut device, LightFrame::new(DeviceCommand::Save.into()))?;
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

        hid::send_frame(
            &mut device,
            LightFrame::new(KeyboardCommand::On.into())
                .with_rgbl(state.red, state.green, state.blue, brightness, false),
        )?;
        std::thread::sleep(Duration::from_millis(20));

        let color_specify = match state.effect {
            LightEffect::Always => true,
            LightEffect::GradualChange => false,
            _ => state.color_specify,
        };
        hid::send_frame(
            &mut device,
            LightFrame::new(command.into()).with_rgbl(
                state.red,
                state.green,
                state.blue,
                brightness,
                color_specify,
            ),
        )?;
        std::thread::sleep(Duration::from_millis(20));

        hid::send_frame(&mut device, LightFrame::new(DeviceCommand::Save.into()))
    }

    fn reset_light(&self) -> CoreResult<()> {
        let mut device = hid::open_hidraw()?;
        hid::send_frame(&mut device, LightFrame::new(DeviceCommand::Reset.into()))?;
        std::thread::sleep(Duration::from_millis(20));
        hid::send_frame(&mut device, LightFrame::new(DeviceCommand::Save.into()))?;
        Self::save_light_prefs(&PersistedLightPrefs::default());
        Ok(())
    }

    fn set_light_sleep_seconds(&self, seconds: u16) -> CoreResult<()> {
        let mut device = hid::open_hidraw()?;
        hid::send_frame(&mut device, LightFrame::auto_close_timeout(seconds))?;
        std::thread::sleep(Duration::from_millis(15));
        hid::send_frame(&mut device, LightFrame::new(DeviceCommand::Save.into()))?;
        let mut prefs = Self::load_light_prefs();
        prefs.sleep_seconds = seconds;
        Self::save_light_prefs(&prefs);
        Ok(())
    }

    fn usb_charging(&self) -> CoreResult<bool> {
        Ok(sysfs::read_attr(&self.wmi_dir, "usb_charging")? == "1")
    }

    fn set_usb_charging(&self, enabled: bool) -> CoreResult<()> {
        sysfs::write_attr(&self.wmi_dir, "usb_charging", if enabled { "1" } else { "0" })
    }

    fn gpu_mode(&self) -> CoreResult<GpuMode> {
        let code = sysfs::read_attr(&self.wmi_dir, "gpu_mode")?
            .parse::<u8>()
            .map_err(|_| CoreError::Hardware("invalid gpu_mode".into()))?;
        Ok(GpuMode::from_code(code))
    }

    fn set_gpu_mode(&self, mode: GpuMode) -> CoreResult<()> {
        sysfs::write_attr(&self.wmi_dir, "gpu_mode", &mode.code().to_string())
    }

    fn set_win_key_lock(&self, enabled: bool) -> CoreResult<()> {
        let prefs = Self::load_light_prefs();
        let ec_sleep_on = self.ec_sleep().map(|s| s.enabled).unwrap_or(false);
        let mut device = hid::open_hidraw()?;
        hid::send_frame(
            &mut device,
            LightFrame::key_operation(enabled, prefs.fn_key_locked, ec_sleep_on),
        )?;
        std::thread::sleep(Duration::from_millis(15));
        hid::send_frame(&mut device, LightFrame::new(DeviceCommand::Save.into()))
    }

    fn set_fn_key_lock(&self, enabled: bool) -> CoreResult<()> {
        let win_locked = hid::query_light_info()
            .map(|info| info.win_key_locked)
            .unwrap_or(false);
        let ec_sleep_on = self.ec_sleep().map(|s| s.enabled).unwrap_or(false);
        let mut device = hid::open_hidraw()?;
        hid::send_frame(
            &mut device,
            LightFrame::key_operation(win_locked, enabled, ec_sleep_on),
        )?;
        std::thread::sleep(Duration::from_millis(15));
        hid::send_frame(&mut device, LightFrame::new(DeviceCommand::Save.into()))?;
        let mut prefs = Self::load_light_prefs();
        prefs.fn_key_locked = enabled;
        Self::save_light_prefs(&prefs);
        Ok(())
    }

    fn auto_power_on(&self) -> CoreResult<bool> {
        Ok(sysfs::read_attr(&self.wmi_dir, "auto_power_on")? == "1")
    }

    fn set_auto_power_on(&self, enabled: bool) -> CoreResult<()> {
        sysfs::write_attr(&self.wmi_dir, "auto_power_on", if enabled { "1" } else { "0" })
    }

    fn fan_curve(&self) -> CoreResult<FanCurve> {
        let raw = sysfs::read_attr(&self.wmi_dir, "fan_curve")?;
        let mut steps = [FanCurveStep {
            cpu_speed: 0,
            gpu_speed: 0,
            cpu_down: 0,
            cpu_up: 0,
            gpu_down: 0,
            gpu_up: 0,
        }; 10];
        let mut parsed = 0usize;
        for line in raw.lines() {
            if parsed >= 10 {
                break;
            }
            let nums: Vec<u8> = line
                .split_whitespace()
                .filter_map(|t| t.parse::<u8>().ok())
                .collect();
            if nums.len() >= 6 {
                steps[parsed] = FanCurveStep {
                    cpu_speed: nums[0],
                    gpu_speed: nums[1],
                    cpu_down: nums[2],
                    cpu_up: nums[3],
                    gpu_down: nums[4],
                    gpu_up: nums[5],
                };
                parsed += 1;
            }
        }
        if parsed < 10 {
            return Err(CoreError::Hardware("incomplete fan_curve sysfs output".into()));
        }
        Ok(FanCurve { steps })
    }

    fn set_fan_curve(&self, curve: FanCurve) -> CoreResult<()> {
        let mut payload = String::with_capacity(240);
        for s in curve.steps {
            payload.push_str(&format!(
                "{} {} {} {} {} {}\n",
                s.cpu_speed, s.gpu_speed, s.cpu_down, s.cpu_up, s.gpu_down, s.gpu_up
            ));
        }
        sysfs::write_attr(&self.wmi_dir, "fan_curve", &payload)
    }

    fn fan_sensitivity(&self) -> CoreResult<FanSensitivity> {
        match sysfs::read_attr(&self.wmi_dir, "fan_sensitivity")?.as_str() {
            "fast" => Ok(FanSensitivity::Fast),
            "slow" => Ok(FanSensitivity::Slow),
            _ => Ok(FanSensitivity::Default),
        }
    }

    fn set_fan_sensitivity(&self, sensitivity: FanSensitivity) -> CoreResult<()> {
        sysfs::write_attr(&self.wmi_dir, "fan_sensitivity", sensitivity.label())
    }

    fn ec_sleep(&self) -> CoreResult<EcSleepState> {
        let raw = sysfs::read_attr(&self.wmi_dir, "ec_sleep")?;
        let parts: Vec<&str> = raw.split_whitespace().collect();
        if parts.len() < 2 {
            return Err(CoreError::Hardware(format!("invalid ec_sleep: {raw}")));
        }
        let enabled = parts[0] == "1";
        let days = parts[1].parse::<u8>().unwrap_or(3);
        Ok(EcSleepState { enabled, days })
    }

    fn set_ec_sleep(&self, state: EcSleepState) -> CoreResult<()> {
        state.validate()?;
        let payload = format!("{} {}", u8::from(state.enabled), state.days);
        sysfs::write_attr(&self.wmi_dir, "ec_sleep", &payload)?;

        // Sync shutdown-battery-display bit with USB MCU like official Page3ViewModel
        if let Ok(info) = hid::query_light_info() {
            let prefs = Self::load_light_prefs();
            if let Ok(mut device) = hid::open_hidraw() {
                let _ = hid::send_frame(
                    &mut device,
                    LightFrame::key_operation(info.win_key_locked, prefs.fn_key_locked, state.enabled),
                );
            }
        }
        Ok(())
    }

    fn cpu_telemetry(&self) -> CoreResult<CpuTelemetry> {
        Ok(self.cpu.query())
    }

    fn gpu_telemetry(&self) -> CoreResult<GpuTelemetry> {
        let t = self.read_raw_telemetry()?;
        if !t.dgpu_online {
            return Ok(GpuTelemetry::default());
        }
        Ok(self.nvml.query())
    }

    fn telemetry(&self) -> CoreResult<TelemetrySnapshot> {
        self.telemetry_with_options(true)
    }

    fn telemetry_with_options(&self, include_gpu_detail: bool) -> CoreResult<TelemetrySnapshot> {
        let t = self.read_raw_telemetry()?;
        let performance_mode = PerformanceMode::from_code(t.mode_code)
            .unwrap_or(PerformanceMode::Balanced);
        let cpu_telemetry = self.cpu.query();
        let gpu_telemetry = if t.dgpu_online && include_gpu_detail {
            self.nvml.query()
        } else {
            GpuTelemetry::default()
        };
        Ok(TelemetrySnapshot {
            thermal_state: ThermalState {
                cpu_temperature: t.cpu_temp,
                gpu_temperature: t.gpu_temp,
            },
            fan_state: FanState {
                cpu_rpm: t.cpu_rpm,
                gpu_rpm: t.gpu_rpm,
                cpu_max_rpm: t.cpu_max_rpm,
                gpu_max_rpm: t.gpu_max_rpm,
            },
            power_state: self.resolve_power_state(t.charge_mode),
            performance_mode,
            quick_cool: t.quick_cool,
            cpu_telemetry,
            gpu_telemetry,
        })
    }

    fn status(&self) -> CoreResult<SystemStatus> {
        let machine_info = self.machine_info()?;
        let t = self.read_raw_telemetry()?;
        let performance_mode = PerformanceMode::from_code(t.mode_code)
            .unwrap_or(PerformanceMode::Balanced);
        let cpu_telemetry = self.cpu.query();
        let gpu_telemetry = if machine_info.dgpu_online || t.dgpu_online {
            self.nvml.query()
        } else {
            GpuTelemetry::default()
        };
        Ok(SystemStatus {
            machine_info,
            thermal_state: ThermalState {
                cpu_temperature: t.cpu_temp,
                gpu_temperature: t.gpu_temp,
            },
            fan_state: FanState {
                cpu_rpm: t.cpu_rpm,
                gpu_rpm: t.gpu_rpm,
                cpu_max_rpm: t.cpu_max_rpm,
                gpu_max_rpm: t.gpu_max_rpm,
            },
            performance_mode,
            power_limits: self.power_limits()?,
            battery_health: self.battery_health()?,
            power_state: self.resolve_power_state(t.charge_mode),
            quick_cool: t.quick_cool,
            light_state: self.light_state().unwrap_or_default(),
            usb_charging: self.usb_charging().unwrap_or(false),
            gpu_mode: self.gpu_mode()?,
            auto_power_on: self.auto_power_on().unwrap_or(false),
            fan_curve: self.fan_curve().unwrap_or_default(),
            fan_sensitivity: self.fan_sensitivity().unwrap_or(FanSensitivity::Default),
            ec_sleep: self.ec_sleep().unwrap_or(EcSleepState {
                enabled: false,
                days: 3,
            }),
            cpu_telemetry,
            gpu_telemetry,
        })
    }
}
