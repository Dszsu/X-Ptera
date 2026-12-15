use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use xptera_core::CpuTelemetry;

enum PowerSource {
    /// Microjoule cumulative energy counter (e.g. powercap `intel-rapl:0/energy_uj` or hwmon `amd_energy`/`zenergy` `energy*_input`).
    EnergyUj {
        path: PathBuf,
        max_range_uj: u64,
        prev_uj: u64,
    },
    /// Instantaneous microwatt power sensor (e.g. hwmon `power1_input`).
    PowerUw { path: PathBuf },
    None,
}

struct LinuxCpuState {
    prev_stat: Option<(u64, u64)>, // (total, idle)
    power_source: PowerSource,
    cpufreq_paths: Vec<PathBuf>,
    last_collect: Instant,
    has_sample: bool,
    last_value: CpuTelemetry,
}

fn read_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

fn read_proc_stat() -> Option<(u64, u64)> {
    let content = fs::read_to_string("/proc/stat").ok()?;
    let first = content.lines().next()?;
    let mut parts = first.split_whitespace();
    if parts.next()? != "cpu" {
        return None;
    }
    let vals: Vec<u64> = parts.filter_map(|p| p.parse::<u64>().ok()).collect();
    if vals.len() < 4 {
        return None;
    }
    let idle = vals[3].saturating_add(*vals.get(4).unwrap_or(&0));
    let total: u64 = vals.iter().take(8).copied().sum();
    Some((total, idle))
}

fn discover_power_source() -> PowerSource {
    // 1. Standard Linux kernel RAPL (works on both Intel and AMD Zen+ via `intel_rapl_common`).
    const RAPL_DIRS: [&str; 2] = [
        "/sys/class/powercap/intel-rapl:0",
        "/sys/class/powercap/intel-rapl/intel-rapl:0",
    ];
    for dir in RAPL_DIRS {
        let energy_path = Path::new(dir).join("energy_uj");
        if let Some(initial_uj) = read_u64(&energy_path) {
            let max_range_uj = read_u64(&Path::new(dir).join("max_energy_range_uj")).unwrap_or(0);
            return PowerSource::EnergyUj {
                path: energy_path,
                max_range_uj,
                prev_uj: initial_uj,
            };
        }
    }

    // 2. Fallback to hwmon CPU power/energy sensors (e.g. `zenergy`, `amd_energy`, `zenpower`, `fam15h_power`, `k10temp`, `coretemp`).
    let mut apu_ppt_fallback: Option<PathBuf> = None;
    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        for entry in entries.flatten() {
            let dir = entry.path();
            let Ok(name_raw) = fs::read_to_string(dir.join("name")) else {
                continue;
            };
            let name = name_raw.trim();

            // AMD Ryzen APU (e.g. Strix Point / Phoenix / Hawk Point) exposes non-root-readable
            // socket PPT wattage via `amdgpu` hwmon (`power1_label == "PPT"`).
            if name == "amdgpu" {
                let is_ppt = fs::read_to_string(dir.join("power1_label"))
                    .map(|l| l.trim().eq_ignore_ascii_case("PPT"))
                    .unwrap_or(false);
                if is_ppt && apu_ppt_fallback.is_none() {
                    let power1 = dir.join("power1_input");
                    let power1_avg = dir.join("power1_average");
                    if read_u64(&power1).is_some() {
                        apu_ppt_fallback = Some(power1);
                    } else if read_u64(&power1_avg).is_some() {
                        apu_ppt_fallback = Some(power1_avg);
                    }
                }
                continue;
            }

            if !matches!(
                name,
                "zenergy" | "amd_energy" | "zenpower" | "fam15h_power" | "k10temp" | "coretemp"
            ) {
                continue;
            }

            let power1 = dir.join("power1_input");
            if read_u64(&power1).is_some() {
                return PowerSource::PowerUw { path: power1 };
            }
            let power1_avg = dir.join("power1_average");
            if read_u64(&power1_avg).is_some() {
                return PowerSource::PowerUw { path: power1_avg };
            }

            if let Ok(files) = fs::read_dir(&dir) {
                for file in files.flatten() {
                    let fname = file.file_name();
                    let Some(fname) = fname.to_str() else {
                        continue;
                    };
                    if let Some(prefix) = fname.strip_suffix("_label") {
                        if !prefix.starts_with("energy") {
                            continue;
                        }
                        if let Ok(label) = fs::read_to_string(file.path()) {
                            let lower = label.trim().to_ascii_lowercase();
                            if lower.contains("package") || lower.contains("socket") {
                                let input_path = dir.join(format!("{prefix}_input"));
                                if let Some(initial_uj) = read_u64(&input_path) {
                                    return PowerSource::EnergyUj {
                                        path: input_path,
                                        max_range_uj: 0,
                                        prev_uj: initial_uj,
                                    };
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(path) = apu_ppt_fallback {
        return PowerSource::PowerUw { path };
    }

    PowerSource::None
}

fn discover_cpufreq_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu/cpufreq") {
        for entry in entries.flatten() {
            let p = entry.path().join("scaling_cur_freq");
            if p.exists() {
                paths.push(p);
            }
        }
    }
    paths
}

fn read_avg_clock_mhz(cpufreq_paths: &[PathBuf]) -> u32 {
    if !cpufreq_paths.is_empty() {
        let mut sum_khz: u64 = 0;
        let mut count: u64 = 0;
        for p in cpufreq_paths {
            if let Some(khz) = read_u64(p) {
                if khz > 0 {
                    sum_khz = sum_khz.saturating_add(khz);
                    count += 1;
                }
            }
        }
        if count > 0 {
            return ((sum_khz / count) / 1000) as u32;
        }
    }

    if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
        let mut sum_mhz = 0.0f64;
        let mut count = 0u32;
        for line in cpuinfo.lines() {
            if let Some(rest) = line.strip_prefix("cpu MHz") {
                if let Some((_, val)) = rest.split_once(':') {
                    if let Ok(mhz) = val.trim().parse::<f64>() {
                        if mhz > 0.0 {
                            sum_mhz += mhz;
                            count += 1;
                        }
                    }
                }
            }
        }
        if count > 0 {
            return (sum_mhz / f64::from(count)).round() as u32;
        }
    }

    0
}

impl LinuxCpuState {
    fn new() -> Self {
        Self {
            prev_stat: read_proc_stat(),
            power_source: discover_power_source(),
            cpufreq_paths: discover_cpufreq_paths(),
            last_collect: Instant::now(),
            has_sample: false,
            last_value: CpuTelemetry::default(),
        }
    }

    fn sample(&mut self) -> CpuTelemetry {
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

        let dt_secs = self.last_collect.elapsed().as_secs_f64();
        let mut next = self.last_value;

        if let Some((total, idle)) = read_proc_stat() {
            if let Some((prev_total, prev_idle)) = self.prev_stat {
                let total_d = total.saturating_sub(prev_total);
                let idle_d = idle.saturating_sub(prev_idle);
                if total_d > 0 {
                    let busy_d = total_d.saturating_sub(idle_d);
                    let pct = ((busy_d as f64 * 100.0) / (total_d as f64)).round();
                    next.utilization_percent = pct.clamp(0.0, 100.0) as u8;
                }
            }
            self.prev_stat = Some((total, idle));
        }

        match &mut self.power_source {
            PowerSource::EnergyUj {
                path,
                max_range_uj,
                prev_uj,
            } => {
                if let Some(cur_uj) = read_u64(path) {
                    if dt_secs > 0.01 {
                        let delta_uj = if cur_uj >= *prev_uj {
                            cur_uj - *prev_uj
                        } else if *max_range_uj > *prev_uj {
                            (*max_range_uj - *prev_uj).saturating_add(cur_uj)
                        } else {
                            0
                        };
                        let watts = (delta_uj as f64) / (dt_secs * 1_000_000.0);
                        if watts.is_finite() && (0.0..500.0).contains(&watts) {
                            next.power_available = true;
                            next.power_watts = watts as f32;
                        }
                    }
                    *prev_uj = cur_uj;
                }
            }
            PowerSource::PowerUw { path } => {
                if let Some(uw) = read_u64(path) {
                    let watts = (uw as f64) / 1_000_000.0;
                    if watts.is_finite() && (0.0..500.0).contains(&watts) {
                        next.power_available = true;
                        next.power_watts = watts as f32;
                    }
                }
            }
            PowerSource::None => {
                next.power_available = false;
                next.power_watts = 0.0;
            }
        }

        let mhz = read_avg_clock_mhz(&self.cpufreq_paths);
        if mhz > 0 {
            next.clock_mhz = mhz;
        }

        self.last_collect = Instant::now();
        self.has_sample = true;
        self.last_value = next;
        next
    }
}

pub struct CpuMonitor {
    state: Mutex<LinuxCpuState>,
}

impl CpuMonitor {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(LinuxCpuState::new()),
        }
    }

    pub fn query(&self) -> CpuTelemetry {
        match self.state.lock() {
            Ok(mut guard) => guard.sample(),
            Err(_) => CpuTelemetry::default(),
        }
    }
}
