#![cfg(target_os = "windows")]

pub mod cpu;
pub mod ec;
pub mod nvml;
pub mod wmi;

pub use ec::WindowsBackend;
