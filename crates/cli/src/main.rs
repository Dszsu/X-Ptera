use clap::{Parser, Subcommand, ValueEnum};
use xptera_core::{
    Backend, BatteryHealthMode, CoreError, CoreResult, EcSleepState, FanCurve, FanCurveStep,
    FanSensitivity, GpuMode, LightEffect, LightState, PerformanceMode, PowerLimits,
};

#[derive(Debug, Parser)]
#[command(name = "xptera-cli", version, about = "X-Ptera hardware control CLI for Mechrevo YiLong 16X")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Fast live telemetry snapshot (temps, fans, power, mode, NVML GPU)
    Telemetry {
        #[arg(long)]
        json: bool,
    },
    Status {
        #[arg(long)]
        json: bool,
    },
    SetMode {
        mode: ModeArg,
    },
    SetPower {
        #[arg(long)]
        spl: u8,
        #[arg(long)]
        sppt: u8,
        #[arg(long)]
        fppt: u8,
        /// Custom TjMax threshold in C (EC 01.09 effective range 86..=105 when enabled)
        #[arg(long, default_value_t = 95)]
        tjmax: u8,
        /// Enable custom TjMax thermal cutoff (EC[112] bit 4)
        #[arg(long, default_value_t = false, action = clap::ArgAction::Set)]
        tjmax_enabled: bool,
        #[arg(long)]
        allow_power_write: bool,
    },
    SetBattery {
        mode: BatteryArg,
    },
    SetLight {
        #[arg(value_enum)]
        state: OnOffArg,
        #[arg(long, default_value_t = 50)]
        brightness: u8,
        #[arg(long, default_value_t = 255)]
        red: u8,
        #[arg(long, default_value_t = 255)]
        green: u8,
        #[arg(long, default_value_t = 255)]
        blue: u8,
        #[arg(long, default_value = "always")]
        effect: String,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        color_specify: bool,
    },
    ResetLight,
    SetLightSleep {
        #[arg(long)]
        seconds: u16,
    },
    SetUsbCharge {
        #[arg(value_enum)]
        state: OnOffArg,
    },
    SetQuickCool {
        #[arg(value_enum)]
        state: OnOffArg,
    },
    SetWinKeyLock {
        #[arg(value_enum)]
        state: OnOffArg,
    },
    SetFnKeyLock {
        #[arg(value_enum)]
        state: OnOffArg,
    },
    SetAutoPowerOn {
        #[arg(value_enum)]
        state: OnOffArg,
    },
    GetFanCurve {
        #[arg(long)]
        json: bool,
    },
    SetFanCurve {
        #[arg(long)]
        values: String,
    },
    SetFanSensitivity {
        #[arg(value_enum)]
        mode: FanSensitivityArg,
    },
    SetEcSleep {
        #[arg(value_enum)]
        state: OnOffArg,
        #[arg(long, default_value_t = 3)]
        days: u8,
    },
    SetGpuMode {
        #[arg(value_enum)]
        mode: GpuModeArg,
    },
    GetLight {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ModeArg {
    Quiet,
    Balanced,
    Performance,
    Custom,
    QuietBattery,
    BalancedBattery,
}

impl From<ModeArg> for PerformanceMode {
    fn from(value: ModeArg) -> Self {
        match value {
            ModeArg::Quiet => Self::Quiet,
            ModeArg::Balanced => Self::Balanced,
            ModeArg::Performance => Self::Performance,
            ModeArg::Custom => Self::Custom,
            ModeArg::QuietBattery => Self::QuietBattery,
            ModeArg::BalancedBattery => Self::BalancedBattery,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum BatteryArg {
    Standard,
    Balanced,
    LongLife,
}

impl From<BatteryArg> for BatteryHealthMode {
    fn from(value: BatteryArg) -> Self {
        match value {
            BatteryArg::Standard => Self::Standard,
            BatteryArg::Balanced => Self::Balanced,
            BatteryArg::LongLife => Self::LongLife,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OnOffArg {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum FanSensitivityArg {
    Default,
    Fast,
    Slow,
}

impl From<FanSensitivityArg> for FanSensitivity {
    fn from(value: FanSensitivityArg) -> Self {
        match value {
            FanSensitivityArg::Default => Self::Default,
            FanSensitivityArg::Fast => Self::Fast,
            FanSensitivityArg::Slow => Self::Slow,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum GpuModeArg {
    Hybrid,
    Discrete,
    Integrated,
}

impl From<GpuModeArg> for GpuMode {
    fn from(value: GpuModeArg) -> Self {
        match value {
            GpuModeArg::Hybrid => Self::Hybrid,
            GpuModeArg::Discrete => Self::Discrete,
            GpuModeArg::Integrated => Self::Integrated,
        }
    }
}

fn parse_fan_curve(values: &str) -> CoreResult<FanCurve> {
    let raw: Vec<&str> = values.split(',').collect();
    if raw.len() != 90 {
        return Err(CoreError::InvalidArgument);
    }
    let bytes: Vec<u8> = raw
        .iter()
        .map(|v| {
            v.trim()
                .parse::<u8>()
                .map_err(|_| CoreError::InvalidArgument)
        })
        .collect::<CoreResult<Vec<u8>>>()?;
    let mut steps = [FanCurveStep {
        cpu_speed: 0,
        gpu_speed: 0,
        cpu_down: 0,
        cpu_up: 0,
        gpu_down: 0,
        gpu_up: 0,
    }; 10];
    for step in 0..10 {
        let base = step * 9;
        steps[step] = FanCurveStep {
            cpu_speed: bytes[base],
            gpu_speed: bytes[base + 1],
            cpu_down: bytes[base + 3],
            cpu_up: bytes[base + 4],
            gpu_down: bytes[base + 5],
            gpu_up: bytes[base + 6],
        };
    }
    Ok(FanCurve { steps })
}

fn open_backend() -> CoreResult<Box<dyn Backend>> {
    #[cfg(target_os = "windows")]
    {
        let backend = xptera_backend_windows::WindowsBackend::open()?;
        Ok(Box::new(backend))
    }
    #[cfg(target_os = "linux")]
    {
        let backend = xptera_backend_linux::LinuxBackend::open()?;
        Ok(Box::new(backend))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err(CoreError::UnsupportedPlatform)
    }
}

fn print_doctor(backend: &dyn Backend) {
    let capabilities = backend.capabilities();
    println!("backend: {}", backend.id());
    println!("ec/wmi: {}", yes_no(capabilities.ec_wmi));
    println!("fan curve: {}", yes_no(capabilities.fan_curve));
    println!("power limits: {}", yes_no(capabilities.power_limits));
    println!("mux: {}", yes_no(capabilities.mux));
    println!("lighting: {}", yes_no(capabilities.lighting));
    println!("battery health: {}", yes_no(capabilities.battery_health));
    println!("usb charging: {}", yes_no(capabilities.usb_charging));
    println!("win key lock: {}", yes_no(capabilities.win_key_lock));
    println!("fn key lock: {}", yes_no(capabilities.fn_key_lock));
    println!("gpu telemetry: {}", yes_no(capabilities.gpu_telemetry));
    println!("events: {}", yes_no(capabilities.events));
}

fn print_telemetry(backend: &dyn Backend, json: bool) -> CoreResult<()> {
    let snapshot = backend.telemetry()?;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "backend": backend.id(),
                "telemetry": snapshot,
            })
        );
        return Ok(());
    }
    println!("mode: {}", snapshot.performance_mode.label());
    println!(
        "temp: CPU {} C / GPU {} C",
        snapshot.thermal_state.cpu_temperature, snapshot.thermal_state.gpu_temperature
    );
    if snapshot.cpu_telemetry.power_available {
        println!(
            "cpu: {:.1}W | {} MHz | {}%",
            snapshot.cpu_telemetry.power_watts,
            snapshot.cpu_telemetry.clock_mhz,
            snapshot.cpu_telemetry.utilization_percent
        );
    } else {
        println!(
            "cpu: {} MHz | {}%",
            snapshot.cpu_telemetry.clock_mhz,
            snapshot.cpu_telemetry.utilization_percent
        );
    }
    println!(
        "fan: CPU {} RPM / GPU {} RPM",
        snapshot.fan_state.cpu_rpm, snapshot.fan_state.gpu_rpm
    );
    if snapshot.gpu_telemetry.available {
        println!(
            "dgpu: {} | {:.1}W / {:.0}W | {}/{} MHz | {}%",
            snapshot.gpu_telemetry.name,
            snapshot.gpu_telemetry.power_watts,
            snapshot.gpu_telemetry.power_limit_watts,
            snapshot.gpu_telemetry.graphics_clock_mhz,
            snapshot.gpu_telemetry.memory_clock_mhz,
            snapshot.gpu_telemetry.utilization_percent
        );
    }
    Ok(())
}

fn print_status(backend: &dyn Backend, json: bool) -> CoreResult<()> {
    let status = backend.status()?;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "backend": backend.id(),
                "status": status,
            })
        );
        return Ok(());
    }
    println!("backend: {}", backend.id());
    println!("mode: {}", status.performance_mode.label());
    println!(
        "cpu temperature: {} C ({}{}{} MHz, {}%)",
        status.thermal_state.cpu_temperature,
        if status.cpu_telemetry.power_available {
            format!("{:.1}W, ", status.cpu_telemetry.power_watts)
        } else {
            String::new()
        },
        "",
        status.cpu_telemetry.clock_mhz,
        status.cpu_telemetry.utilization_percent
    );
    println!(
        "gpu temperature: {} C",
        status.thermal_state.gpu_temperature
    );
    println!(
        "cpu fan: {} / {} RPM",
        status.fan_state.cpu_rpm, status.fan_state.cpu_max_rpm
    );
    println!(
        "gpu fan: {} / {} RPM",
        status.fan_state.gpu_rpm, status.fan_state.gpu_max_rpm
    );
    println!(
        "spl/sppt/fppt: {}/{}/{} W",
        status.power_limits.spl, status.power_limits.sppt, status.power_limits.fppt
    );
    println!(
        "tjmax: {} C (enabled: {})",
        status.power_limits.tjmax,
        yes_no(status.power_limits.tjmax_enabled)
    );
    println!("battery health: {}", status.battery_health.label());
    println!(
        "power: {} / battery {}%",
        if status.power_state.ac_online {
            if status.power_state.charge_mode {
                "AC"
            } else {
                "AC (low-power)"
            }
        } else {
            "DC"
        },
        status.power_state.battery_percent
    );
    println!("quick cool: {}", yes_no(status.quick_cool));
    println!(
        "light: {} / {}% / win_lock={} / fn_lock={}",
        yes_no(status.light_state.enabled),
        status.light_state.brightness_percent,
        yes_no(status.light_state.win_key_locked),
        yes_no(status.light_state.fn_key_locked)
    );
    println!("usb charging: {}", yes_no(status.usb_charging));
    println!("gpu mode: {}", status.gpu_mode.label());
    if status.gpu_telemetry.available {
        println!(
            "dgpu: {} ({:.1}W / {:.0}W, {}/{} MHz, {}%)",
            status.gpu_telemetry.name,
            status.gpu_telemetry.power_watts,
            status.gpu_telemetry.power_limit_watts,
            status.gpu_telemetry.graphics_clock_mhz,
            status.gpu_telemetry.memory_clock_mhz,
            status.gpu_telemetry.utilization_percent
        );
    }
    if let Some(version) = status.machine_info.ec_version {
        println!("ec version: {version}");
    }
    if let Some(ssid) = status.machine_info.ssid {
        println!("ssid: 0x{ssid:04X}");
    }
    if let Some(phase) = &status.machine_info.phase {
        println!("phase: {phase}");
    }
    Ok(())
}

const fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

fn main() {
    let cli = Cli::parse();
    if let Err(error) = run(cli.command) {
        eprintln!("xptera-cli: {error}");
        std::process::exit(1);
    }
}

fn run(command: Commands) -> CoreResult<()> {
    match command {
        Commands::Doctor { json } => {
            let backend = open_backend()?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&backend.capabilities()).map_err(|_| {
                        CoreError::Hardware("serialize capabilities failed".into())
                    })?
                );
            } else {
                print_doctor(backend.as_ref());
            }
            Ok(())
        }
        Commands::Telemetry { json } => {
            let backend = open_backend()?;
            print_telemetry(backend.as_ref(), json)
        }
        Commands::Status { json } => {
            let backend = open_backend()?;
            print_status(backend.as_ref(), json)
        }
        Commands::SetMode { mode } => {
            let backend = open_backend()?;
            backend.set_performance_mode(mode.into())
        }
        Commands::SetPower {
            spl,
            sppt,
            fppt,
            tjmax,
            tjmax_enabled,
            allow_power_write,
        } => {
            if !allow_power_write {
                return Err(CoreError::InvalidArgument);
            }
            let backend = open_backend()?;
            backend.set_power_limits(PowerLimits {
                spl,
                sppt,
                fppt,
                tjmax,
                tjmax_enabled,
            })
        }
        Commands::SetBattery { mode } => {
            let backend = open_backend()?;
            backend.set_battery_health(mode.into())
        }
        Commands::SetLight {
            state,
            brightness,
            red,
            green,
            blue,
            effect,
            color_specify,
        } => {
            let backend = open_backend()?;
            let effect = match effect.to_ascii_lowercase().as_str() {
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
                _ => return Err(CoreError::InvalidArgument),
            };
            backend.set_light_state(LightState {
                enabled: matches!(state, OnOffArg::On),
                brightness_percent: brightness.min(100),
                red,
                green,
                blue,
                effect,
                color_specify,
                sleep_seconds: 0,
                win_key_locked: false,
                fn_key_locked: false,
            })
        }
        Commands::ResetLight => {
            let backend = open_backend()?;
            backend.reset_light()
        }
        Commands::SetLightSleep { seconds } => {
            let backend = open_backend()?;
            backend.set_light_sleep_seconds(seconds)
        }
        Commands::SetUsbCharge { state } => {
            let backend = open_backend()?;
            backend.set_usb_charging(matches!(state, OnOffArg::On))
        }
        Commands::SetQuickCool { state } => {
            let backend = open_backend()?;
            backend.set_quick_cool(matches!(state, OnOffArg::On))
        }
        Commands::SetWinKeyLock { state } => {
            let backend = open_backend()?;
            backend.set_win_key_lock(matches!(state, OnOffArg::On))
        }
        Commands::SetFnKeyLock { state } => {
            let backend = open_backend()?;
            backend.set_fn_key_lock(matches!(state, OnOffArg::On))
        }
        Commands::SetAutoPowerOn { state } => {
            let backend = open_backend()?;
            backend.set_auto_power_on(matches!(state, OnOffArg::On))
        }
        Commands::GetFanCurve { json } => {
            let backend = open_backend()?;
            let curve = backend.fan_curve()?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&curve)
                        .map_err(|_| CoreError::Hardware("serialize fan curve failed".into()))?
                );
            } else {
                for step in curve.steps {
                    println!(
                        "{},{},{},{},{},{},{}",
                        step.cpu_speed,
                        step.gpu_speed,
                        step.cpu_down,
                        step.cpu_up,
                        step.gpu_down,
                        step.gpu_up,
                        0
                    );
                }
            }
            Ok(())
        }
        Commands::SetFanCurve { values } => {
            let backend = open_backend()?;
            let curve = parse_fan_curve(&values)?;
            backend.set_fan_curve(curve)
        }
        Commands::SetFanSensitivity { mode } => {
            let backend = open_backend()?;
            backend.set_fan_sensitivity(mode.into())
        }
        Commands::SetEcSleep { state, days } => {
            let backend = open_backend()?;
            backend.set_ec_sleep(EcSleepState {
                enabled: matches!(state, OnOffArg::On),
                days,
            })
        }
        Commands::SetGpuMode { mode } => {
            let backend = open_backend()?;
            backend.set_gpu_mode(mode.into())
        }
        Commands::GetLight { json } => {
            let backend = open_backend()?;
            let state = backend.light_state()?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&state)
                        .map_err(|_| CoreError::Hardware("serialize light state failed".into()))?
                );
                return Ok(());
            }
            println!("light enabled: {}", yes_no(state.enabled));
            println!("brightness: {}%", state.brightness_percent);
            println!("win key locked: {}", yes_no(state.win_key_locked));
            println!("fn key locked: {}", yes_no(state.fn_key_locked));
            Ok(())
        }
    }
}
