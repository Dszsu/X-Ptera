//! Zero-dependency Linux `/dev/hidraw*` transport for BYD N16 RGB MCU (340e:8002, Interface 1).
//! Implements the 64-byte HID report protocol used by the official YiLong 16X ControlCenter.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use xptera_core::{CoreError, CoreResult};
use xptera_proto::{
    DeviceCommand, LightFrame, LightInfo, LIGHT_FRAME_LEN, LIGHT_INTERFACE_NUMBER,
    LIGHT_PRODUCT_ID, LIGHT_VENDOR_ID,
};

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn matches_byd_lighting_hidraw(sys_hidraw_dir: &Path) -> bool {
    let device_dir = sys_hidraw_dir.join("device");
    let Some(uevent) = read_trimmed(&device_dir.join("uevent")) else {
        return false;
    };

    let vid_hex = format!("{LIGHT_VENDOR_ID:08X}");
    let pid_hex = format!("{LIGHT_PRODUCT_ID:08X}");
    let mut id_matched = false;
    for line in uevent.lines() {
        if let Some(val) = line.strip_prefix("HID_ID=") {
            let upper = val.to_ascii_uppercase();
            if upper.contains(&vid_hex) && upper.contains(&pid_hex) {
                id_matched = true;
                break;
            }
        }
    }
    if !id_matched {
        return false;
    }

    // Walk up 1..=3 parent directories to find USB interface's `bInterfaceNumber`
    let target_iface = format!("{LIGHT_INTERFACE_NUMBER:02x}");
    let mut cur = fs::canonicalize(&device_dir).unwrap_or(device_dir);
    for _ in 0..3 {
        if let Some(iface) = read_trimmed(&cur.join("bInterfaceNumber")) {
            return iface.eq_ignore_ascii_case(&target_iface);
        }
        let Some(parent) = cur.parent() else {
            break;
        };
        cur = parent.to_path_buf();
    }
    false
}

pub fn find_hidraw_path() -> Option<PathBuf> {
    let entries = fs::read_dir("/sys/class/hidraw").ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if matches_byd_lighting_hidraw(&path) {
            let name = entry.file_name();
            let dev_path = PathBuf::from("/dev").join(name);
            if dev_path.exists() {
                return Some(dev_path);
            }
        }
    }
    None
}

pub fn hid_available() -> bool {
    find_hidraw_path().is_some()
}

pub fn open_hidraw() -> CoreResult<File> {
    let dev_path = find_hidraw_path().ok_or_else(|| {
        CoreError::Hardware("BYD lighting hidraw interface (340e:8002 MI_01) not found".into())
    })?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(&dev_path)
        .map_err(|err| {
            CoreError::Hardware(format!(
                "failed to open {} ({err}); ensure udev rule 70-xptera.rules (or xptera-wmi-dkms) is installed",
                dev_path.display()
            ))
        })
}

pub fn send_frame(file: &mut File, frame: LightFrame) -> CoreResult<()> {
    let bytes = frame.encode();
    let written = file
        .write(&bytes)
        .map_err(|err| CoreError::Hardware(format!("hidraw write failed: {err}")))?;
    if written != bytes.len() {
        return Err(CoreError::Hardware(format!(
            "short hidraw write: {written}/{}",
            bytes.len()
        )));
    }
    Ok(())
}

pub fn query_light_info() -> CoreResult<LightInfo> {
    let mut file = open_hidraw()?;
    send_frame(&mut file, LightFrame::new(DeviceCommand::Info.into()))?;

    let mut pfd = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let ready = unsafe { libc::poll(&mut pfd, 1, 2000) };
    if ready < 0 {
        return Err(CoreError::Hardware("hidraw poll failed".into()));
    }
    if ready == 0 {
        return Err(CoreError::Hardware("hidraw read timed out".into()));
    }

    let mut response = [0u8; LIGHT_FRAME_LEN];
    let read = file
        .read(&mut response)
        .map_err(|err| CoreError::Hardware(format!("hidraw read failed: {err}")))?;
    if read < 6 {
        return Err(CoreError::Hardware("short hidraw response".into()));
    }
    Ok(LightInfo::parse_response(&response))
}
