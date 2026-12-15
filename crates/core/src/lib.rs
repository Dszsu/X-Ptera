//! Platform-independent control-center model.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    UnsupportedPlatform,
    UnsupportedCapability,
    InvalidArgument,
    Hardware(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform => write!(f, "unsupported platform"),
            Self::UnsupportedCapability => write!(f, "unsupported capability"),
            Self::InvalidArgument => write!(f, "invalid argument"),
            Self::Hardware(message) => write!(f, "hardware error: {message}"),
        }
    }
}

impl std::error::Error for CoreError {}

pub type CoreResult<T> = Result<T, CoreError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PerformanceMode {
    Quiet,
    Balanced,
    Performance,
    Custom,
    QuietBattery,
    BalancedBattery,
}

impl PerformanceMode {
    pub const fn code(self) -> u8 {
        match self {
            Self::Quiet => 0,
            Self::Balanced => 1,
            Self::Performance => 2,
            Self::Custom => 3,
            Self::QuietBattery => 4,
            Self::BalancedBattery => 5,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Quiet),
            1 => Some(Self::Balanced),
            2 => Some(Self::Performance),
            3 => Some(Self::Custom),
            4 => Some(Self::QuietBattery),
            5 => Some(Self::BalancedBattery),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Quiet => "quiet",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
            Self::Custom => "custom",
            Self::QuietBattery => "quiet-battery",
            Self::BalancedBattery => "balanced-battery",
        }
    }

    pub const fn is_battery_mode(self) -> bool {
        matches!(self, Self::QuietBattery | Self::BalancedBattery)
    }

    pub const fn is_ac_only(self) -> bool {
        matches!(self, Self::Performance | Self::Custom)
    }

    pub const fn default_for_power(ac_online: bool) -> Self {
        if ac_online {
            Self::Balanced
        } else {
            Self::QuietBattery
        }
    }

    pub const fn safe_request(self, ac_online: bool) -> Self {
        if ac_online {
            match self {
                Self::QuietBattery => Self::Quiet,
                Self::BalancedBattery => Self::Balanced,
                _ => self,
            }
        } else {
            match self {
                Self::Quiet | Self::Performance | Self::Custom | Self::QuietBattery => {
                    Self::QuietBattery
                }
                Self::Balanced | Self::BalancedBattery => Self::BalancedBattery,
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BatteryHealthMode {
    Standard,
    Balanced,
    LongLife,
}

impl BatteryHealthMode {
    pub const fn code(self) -> u8 {
        match self {
            Self::Standard => 0,
            Self::Balanced => 171,
            Self::LongLife => 118,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Standard),
            171 => Some(Self::Balanced),
            118 => Some(Self::LongLife),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Balanced => "balanced",
            Self::LongLife => "long-life",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PowerLimits {
    pub spl: u8,
    pub sppt: u8,
    pub fppt: u8,
    pub tjmax: u8,
    pub tjmax_enabled: bool,
}

impl PowerLimits {
    /// Validate power limits & EC overheat cutoff against verified EC 01.09 firmware bounds:
    /// - `0x9CFB` (Custom mode AC table): SPL >= 25W, sPPT >= 25W, fPPT >= 30W (<= 200W).
    /// - `0x9C78` (`EC[198]` + `EC[112]` bit 4): EC emergency overheat hard power-off threshold,
    ///   only active when enabled and >= 86°C (`> 0x55`); boot `0x9B4E` defaults `< 81` to 120°C.
    pub fn validate(&self) -> CoreResult<()> {
        if self.spl < 25 || self.sppt < 25 || self.fppt < 30 || self.fppt > 200 {
            return Err(CoreError::InvalidArgument);
        }
        if self.spl > self.sppt || self.sppt > self.fppt {
            return Err(CoreError::InvalidArgument);
        }
        if self.tjmax_enabled {
            if self.tjmax < 86 || self.tjmax > 105 {
                return Err(CoreError::InvalidArgument);
            }
        } else if self.tjmax > 120 {
            return Err(CoreError::InvalidArgument);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct CapabilityReport {
    pub ec_wmi: bool,
    pub fan_curve: bool,
    pub power_limits: bool,
    pub mux: bool,
    pub lighting: bool,
    pub battery_health: bool,
    pub usb_charging: bool,
    pub events: bool,
    pub quick_cool: bool,
    pub win_key_lock: bool,
    pub fn_key_lock: bool,
    pub auto_power_on: bool,
    pub fan_sensitivity: bool,
    pub ec_sleep_days: bool,
    pub gpu_telemetry: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MachineInfo {
    pub cpu_name: Option<String>,
    pub ec_version: Option<String>,
    pub sku_id: Option<u8>,
    pub phase: Option<String>,
    pub ssid: Option<u16>,
    pub ec_online: bool,
    pub dgpu_online: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ThermalState {
    pub cpu_temperature: u8,
    pub gpu_temperature: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct FanState {
    pub cpu_rpm: u16,
    pub gpu_rpm: u16,
    pub cpu_max_rpm: u16,
    pub gpu_max_rpm: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct CpuTelemetry {
    pub utilization_percent: u8,
    pub power_available: bool,
    pub power_watts: f32,
    pub clock_mhz: u32,
}

impl Default for CpuTelemetry {
    fn default() -> Self {
        Self {
            utilization_percent: 0,
            power_available: false,
            power_watts: 0.0,
            clock_mhz: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct GpuTelemetry {
    pub available: bool,
    pub name: String,
    pub temperature: u32,
    pub power_watts: f32,
    pub power_limit_watts: f32,
    pub graphics_clock_mhz: u32,
    pub memory_clock_mhz: u32,
    pub utilization_percent: u32,
}

impl Default for GpuTelemetry {
    fn default() -> Self {
        Self {
            available: false,
            name: String::new(),
            temperature: 0,
            power_watts: 0.0,
            power_limit_watts: 0.0,
            graphics_clock_mhz: 0,
            memory_clock_mhz: 0,
            utilization_percent: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LightState {
    pub enabled: bool,
    pub brightness_percent: u8,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub effect: LightEffect,
    pub color_specify: bool,
    pub sleep_seconds: u16,
    pub win_key_locked: bool,
    pub fn_key_locked: bool,
}

impl Default for LightState {
    fn default() -> Self {
        Self {
            enabled: false,
            brightness_percent: 100,
            red: 38,
            green: 167,
            blue: 145,
            effect: LightEffect::Always,
            color_specify: true,
            sleep_seconds: 0,
            win_key_locked: false,
            fn_key_locked: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FanCurveStep {
    pub cpu_speed: u8,
    pub gpu_speed: u8,
    pub cpu_down: u8,
    pub cpu_up: u8,
    pub gpu_down: u8,
    pub gpu_up: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FanCurve {
    pub steps: [FanCurveStep; 10],
}

impl Default for FanCurve {
    fn default() -> Self {
        Self {
            steps: [FanCurveStep {
                cpu_speed: 0,
                gpu_speed: 0,
                cpu_down: 0,
                cpu_up: 0,
                gpu_down: 0,
                gpu_up: 0,
            }; 10],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FanSensitivity {
    Default,
    Fast,
    Slow,
}

impl FanSensitivity {
    /// EC 01.09 (`0x87E5`/`0x8A39`/`0x92F4`) adds/subtracts `EC[200]` (`0x08F0`) directly
    /// to PWM duty per control tick when `mode == 3` and `EC[112] & 0x20` is set:
    /// `1` = +1 PWM step/tick (Slow), `3` = +3 PWM steps/tick (Fast), `0` = Default (1/tick).
    pub const fn code(self) -> u8 {
        match self {
            Self::Default => 0,
            Self::Slow => 1,
            Self::Fast => 3,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Default),
            1 => Some(Self::Slow),
            3 => Some(Self::Fast),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Fast => "fast",
            Self::Slow => "slow",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EcSleepState {
    pub enabled: bool,
    pub days: u8,
}

impl EcSleepState {
    /// EC 01.09 (`0xD1C7`) accepts `1..=60` days (values `0` or `>= 61` fall back to 3 days).
    pub fn validate(&self) -> CoreResult<()> {
        if self.enabled && !(1..=60).contains(&self.days) {
            return Err(CoreError::InvalidArgument);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LightEffect {
    Always,
    Breath,
    GradualChange,
    Flow,
    Wave,
    StarLight,
    Ripples,
    Snake,
    Mark,
    Radar,
    Music,
}

impl LightEffect {
    pub const ALL: [Self; 11] = [
        Self::Always,
        Self::Breath,
        Self::GradualChange,
        Self::Flow,
        Self::Wave,
        Self::StarLight,
        Self::Ripples,
        Self::Snake,
        Self::Mark,
        Self::Radar,
        Self::Music,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::Breath => "Breath",
            Self::GradualChange => "GradualChange",
            Self::Flow => "Flow",
            Self::Wave => "Wave",
            Self::StarLight => "StarLight",
            Self::Ripples => "Ripples",
            Self::Snake => "Snake",
            Self::Mark => "Mark",
            Self::Radar => "Radar",
            Self::Music => "Music",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GpuMode {
    Hybrid,
    Discrete,
    Integrated,
}

impl GpuMode {
    pub const fn code(self) -> u8 {
        match self {
            Self::Hybrid => 0,
            Self::Discrete => 1,
            Self::Integrated => 3,
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Discrete,
            3 => Self::Integrated,
            _ => Self::Hybrid,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hybrid => "Hybrid",
            Self::Discrete => "Discrete",
            Self::Integrated => "Integrated",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct PowerState {
    pub ac_online: bool,
    pub charge_mode: bool,
    pub battery_percent: u8,
}

/// Fast-path live telemetry snapshot (safe to poll every 1.5~2s without stalling EC or resetting UI controls).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TelemetrySnapshot {
    pub thermal_state: ThermalState,
    pub fan_state: FanState,
    pub power_state: PowerState,
    pub performance_mode: PerformanceMode,
    pub quick_cool: bool,
    pub cpu_telemetry: CpuTelemetry,
    pub gpu_telemetry: GpuTelemetry,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SystemStatus {
    pub machine_info: MachineInfo,
    pub thermal_state: ThermalState,
    pub fan_state: FanState,
    pub performance_mode: PerformanceMode,
    pub power_limits: PowerLimits,
    pub battery_health: BatteryHealthMode,
    pub power_state: PowerState,
    pub quick_cool: bool,
    pub light_state: LightState,
    pub usb_charging: bool,
    pub gpu_mode: GpuMode,
    pub auto_power_on: bool,
    pub fan_curve: FanCurve,
    pub fan_sensitivity: FanSensitivity,
    pub ec_sleep: EcSleepState,
    pub cpu_telemetry: CpuTelemetry,
    pub gpu_telemetry: GpuTelemetry,
}

pub trait Backend: Send + Sync {
    fn id(&self) -> &'static str;

    fn capabilities(&self) -> CapabilityReport;

    fn machine_info(&self) -> CoreResult<MachineInfo> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn thermal_state(&self) -> CoreResult<ThermalState> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn fan_state(&self) -> CoreResult<FanState> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn performance_mode(&self) -> CoreResult<PerformanceMode> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_performance_mode(&self, _mode: PerformanceMode) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn power_limits(&self) -> CoreResult<PowerLimits> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_power_limits(&self, _limits: PowerLimits) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn power_state(&self) -> CoreResult<PowerState> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn quick_cool(&self) -> CoreResult<bool> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_quick_cool(&self, _enabled: bool) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn battery_health(&self) -> CoreResult<BatteryHealthMode> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_battery_health(&self, _mode: BatteryHealthMode) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn light_state(&self) -> CoreResult<LightState> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_light_state(&self, _state: LightState) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn reset_light(&self) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_light_sleep_seconds(&self, _seconds: u16) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn gpu_mode(&self) -> CoreResult<GpuMode> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_win_key_lock(&self, _enabled: bool) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_fn_key_lock(&self, _enabled: bool) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn auto_power_on(&self) -> CoreResult<bool> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_auto_power_on(&self, _enabled: bool) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn fan_curve(&self) -> CoreResult<FanCurve> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_fan_curve(&self, _curve: FanCurve) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn fan_sensitivity(&self) -> CoreResult<FanSensitivity> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_fan_sensitivity(&self, _sensitivity: FanSensitivity) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn ec_sleep(&self) -> CoreResult<EcSleepState> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_ec_sleep(&self, _state: EcSleepState) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_gpu_mode(&self, _mode: GpuMode) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn usb_charging(&self) -> CoreResult<bool> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn set_usb_charging(&self, _enabled: bool) -> CoreResult<()> {
        let _ = self;
        Err(CoreError::UnsupportedCapability)
    }

    fn cpu_telemetry(&self) -> CoreResult<CpuTelemetry> {
        let _ = self;
        Ok(CpuTelemetry::default())
    }

    fn gpu_telemetry(&self) -> CoreResult<GpuTelemetry> {
        let _ = self;
        Ok(GpuTelemetry::default())
    }

    fn telemetry(&self) -> CoreResult<TelemetrySnapshot> {
        Ok(TelemetrySnapshot {
            thermal_state: self.thermal_state()?,
            fan_state: self.fan_state()?,
            power_state: self.power_state()?,
            performance_mode: self.performance_mode()?,
            quick_cool: self.quick_cool().unwrap_or(false),
            cpu_telemetry: self.cpu_telemetry().unwrap_or_default(),
            gpu_telemetry: self.gpu_telemetry().unwrap_or_default(),
        })
    }

    fn telemetry_with_options(&self, include_gpu_detail: bool) -> CoreResult<TelemetrySnapshot> {
        let _ = include_gpu_detail;
        self.telemetry()
    }

    fn status(&self) -> CoreResult<SystemStatus> {
        Ok(SystemStatus {
            machine_info: self.machine_info()?,
            thermal_state: self.thermal_state()?,
            fan_state: self.fan_state()?,
            performance_mode: self.performance_mode()?,
            power_limits: self.power_limits()?,
            battery_health: self.battery_health()?,
            power_state: self.power_state()?,
            quick_cool: self.quick_cool().unwrap_or(false),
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
            cpu_telemetry: self.cpu_telemetry().unwrap_or_default(),
            gpu_telemetry: self.gpu_telemetry().unwrap_or_default(),
        })
    }
}
