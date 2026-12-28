//! Sysfs bridge for `xptera_wmi` kernel module + native Linux `power_supply` and CPUID readers.

use std::fs;
use std::path::{Path, PathBuf};
use xptera_core::{CoreError, CoreResult, PowerState};

const WMI_GUID_LOWER: &str = "3161c7c3-489f-4074-82ae-538101cce1c2";

pub fn find_wmi_sysfs_dir() -> CoreResult<PathBuf> {
    if let Ok(override_dir) = std::env::var("XPTERA_SYSFS") {
        let p = PathBuf::from(override_dir);
        if p.join("telemetry").exists() {
            return Ok(p);
        }
    }

    for base in [
        "/sys/bus/wmi/drivers/xptera-wmi",
        "/sys/bus/wmi/devices",
    ] {
        let base_path = Path::new(base);
        let exact = base_path.join(WMI_GUID_LOWER);
        if exact.join("telemetry").exists() {
            return Ok(exact);
        }
        if let Ok(entries) = fs::read_dir(base_path) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy().to_ascii_lowercase();
                if name_str.starts_with(WMI_GUID_LOWER) && entry.path().join("telemetry").exists() {
                    return Ok(entry.path());
                }
            }
        }
    }

    Err(CoreError::Hardware(
        "未检测到 xptera_wmi 内核驱动 (请确认已安装 x-ptera 且已加载 xptera_wmi；开启 Secure Boot 时需完成 MOK 注册并重启)"
            .into(),
    ))
}

pub fn read_attr(base: &Path, name: &str) -> CoreResult<String> {
    let p = base.join(name);
    fs::read_to_string(&p)
        .map(|s| s.trim().to_string())
        .map_err(|err| CoreError::Hardware(format!("读取 {} 失败: {err}", p.display())))
}

pub fn write_attr(base: &Path, name: &str, value: &str) -> CoreResult<()> {
    let p = base.join(name);
    fs::write(&p, value).map_err(|err| {
        CoreError::Hardware(format!(
            "写入 {} 失败 ({err}); 请确认 udev 规则已生效",
            p.display()
        ))
    })
}

pub fn read_cpu_brand_string() -> Option<String> {
    use std::arch::x86_64::__cpuid;

    let max_ext = unsafe { __cpuid(0x8000_0000).eax };
    if max_ext < 0x8000_0004 {
        return None;
    }
    let mut bytes = [0u8; 48];
    for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
        let res = unsafe { __cpuid(*leaf) };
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

pub fn read_linux_power_state() -> PowerState {
    let mut found_ac = false;
    let mut any_ac_online = false;
    let mut battery_percent = 100u8;
    let mut found_bat = false;

    if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let dir = entry.path();
            let Ok(kind) = fs::read_to_string(dir.join("type")) else {
                continue;
            };
            match kind.trim() {
                "Mains" => {
                    if let Ok(online) = fs::read_to_string(dir.join("online")) {
                        found_ac = true;
                        if online.trim() == "1" {
                            any_ac_online = true;
                        }
                    }
                }
                "Battery" if !found_bat => {
                    if let Ok(cap) = fs::read_to_string(dir.join("capacity")) {
                        if let Ok(pct) = cap.trim().parse::<u8>() {
                            battery_percent = pct.min(100);
                            found_bat = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let ac_online = if found_ac { any_ac_online } else { true };
    PowerState {
        ac_online,
        charge_mode: ac_online,
        battery_percent,
    }
}
