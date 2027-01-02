use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use cpui::Waker;
use xptera_core::{
    Backend, BatteryHealthMode, EcSleepState, FanCurve, FanSensitivity, GpuMode, LightState,
    PerformanceMode, PowerLimits, SystemStatus, TelemetrySnapshot,
};

use crate::sysctrl;
use crate::syswatch::{
    self, SYS_EVENT_BLUETOOTH, SYS_EVENT_CAMERA, SYS_EVENT_POWER, SYS_EVENT_POWER_RESUME,
    SYS_EVENT_TOUCHPAD, SysWatcher,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct DeviceToggles {
    /// -1 = unsupported / unavailable, 0 = off, 1 = on
    pub bluetooth: i32,
    pub touchpad: i32,
    pub camera: i32,
    pub numlock: i32,
}

pub enum BackendCmd {
    RefreshStatus,
    RefreshDeviceToggles,
    PollTelemetry { include_gpu: bool },
    SetMode(PerformanceMode),
    SetQuickCool(bool),
    SetPowerLimits(PowerLimits),
    SetFanSensitivity(FanSensitivity),
    SetFanCurve(FanCurve),
    SetLight(LightState),
    ResetLight,
    SetWinLock(bool),
    SetFnLock(bool),
    SetUsbCharging(bool),
    SetAutoPowerOn(bool),
    SetBatteryHealth(BatteryHealthMode),
    SetGpuMode(GpuMode),
    SetEcSleep(EcSleepState),
    SetBluetooth(bool),
    SetTouchpad(bool),
    SetCamera(bool),
    SetNumLock(bool),
    Shutdown,
}

pub enum BackendEvent {
    Status(SystemStatus),
    Telemetry(TelemetrySnapshot),
    DeviceToggles(DeviceToggles),
    PowerChanged { ac_online: Option<bool> },
    Toast { message: String, is_error: bool },
    Error(String),
}

pub struct BackendHandle {
    tx: Sender<BackendCmd>,
    rx: Receiver<BackendEvent>,
    waker: Arc<Mutex<Option<Waker>>>,
    polling_enabled: Arc<AtomicBool>,
    sys_watcher: Option<Box<SysWatcher>>,
}

impl BackendHandle {
    pub fn spawn(initial_polling: bool) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<BackendCmd>();
        let (ev_tx, ev_rx) = mpsc::channel::<BackendEvent>();
        let waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let polling_enabled = Arc::new(AtomicBool::new(initial_polling));

        let worker_waker = Arc::clone(&waker);
        let worker_ev_tx = ev_tx.clone();
        thread::Builder::new()
            .name("xptera-backend".into())
            .spawn(move || run_worker(cmd_rx, worker_ev_tx, worker_waker))
            .expect("spawn backend worker thread");

        // Lightweight tick thread: sleeps cleanly and only polls hardware when window is visible.
        let tick_tx = cmd_tx.clone();
        let tick_poll = Arc::clone(&polling_enabled);
        thread::Builder::new()
            .name("xptera-telemetry-tick".into())
            .spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(2));
                    if tick_poll.load(Ordering::Relaxed)
                        && tick_tx
                            .send(BackendCmd::PollTelemetry { include_gpu: true })
                            .is_err()
                    {
                        break;
                    }
                }
            })
            .expect("spawn telemetry tick thread");

        // Event-driven OS watcher (zero polling, 0% idle CPU) for Bluetooth, TouchPad, Camera, Power.
        let watch_cmd_tx = cmd_tx.clone();
        let watch_ev_tx = ev_tx;
        let watch_waker = Arc::clone(&waker);
        let sys_watcher = syswatch::start(Arc::new(move |kind, value| match kind {
            SYS_EVENT_BLUETOOTH | SYS_EVENT_TOUCHPAD | SYS_EVENT_CAMERA => {
                let _ = watch_cmd_tx.send(BackendCmd::RefreshDeviceToggles);
            }
            SYS_EVENT_POWER => {
                let ac = if value == 1 {
                    Some(true)
                } else if value == 0 {
                    Some(false)
                } else {
                    None
                };
                emit(
                    &watch_ev_tx,
                    &watch_waker,
                    BackendEvent::PowerChanged { ac_online: ac },
                );
                let _ = watch_cmd_tx.send(BackendCmd::RefreshStatus);
            }
            SYS_EVENT_POWER_RESUME => {
                emit(
                    &watch_ev_tx,
                    &watch_waker,
                    BackendEvent::PowerChanged { ac_online: None },
                );
                let _ = watch_cmd_tx.send(BackendCmd::RefreshStatus);
            }
            _ => {}
        }));

        Self {
            tx: cmd_tx,
            rx: ev_rx,
            waker,
            polling_enabled,
            sys_watcher,
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        if let Ok(mut guard) = self.waker.lock() {
            *guard = Some(waker);
        }
    }

    pub fn set_polling_enabled(&self, enabled: bool) {
        self.polling_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn send(&self, cmd: BackendCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn try_recv(&self) -> Option<BackendEvent> {
        self.rx.try_recv().ok()
    }
}

impl Drop for BackendHandle {
    fn drop(&mut self) {
        self.polling_enabled.store(false, Ordering::Relaxed);
        if let Some(w) = self.sys_watcher.take() {
            syswatch::stop(w);
        }
        let _ = self.tx.send(BackendCmd::Shutdown);
    }
}

fn emit(tx: &Sender<BackendEvent>, waker: &Arc<Mutex<Option<Waker>>>, ev: BackendEvent) {
    let _ = tx.send(ev);
    if let Ok(guard) = waker.lock()
        && let Some(w) = guard.as_ref()
    {
        w.wake();
    }
}

fn read_device_toggles() -> DeviceToggles {
    DeviceToggles {
        bluetooth: sysctrl::get_bluetooth(),
        touchpad: sysctrl::get_touchpad(),
        camera: sysctrl::get_camera(),
        numlock: sysctrl::get_numlock(),
    }
}

fn open_backend() -> Result<Box<dyn Backend>, String> {
    #[cfg(target_os = "windows")]
    {
        xptera_backend_windows::WindowsBackend::open()
            .map(|b| Box::new(b) as Box<dyn Backend>)
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "linux")]
    {
        xptera_backend_linux::LinuxBackend::open()
            .map(|b| Box::new(b) as Box<dyn Backend>)
            .map_err(|e| e.to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("当前平台暂不支持硬件后端".into())
    }
}

fn mode_display_name(mode: PerformanceMode) -> &'static str {
    match mode {
        PerformanceMode::Quiet | PerformanceMode::QuietBattery => "静音模式",
        PerformanceMode::Balanced | PerformanceMode::BalancedBattery => "均衡模式",
        PerformanceMode::Performance => "狂暴模式",
        PerformanceMode::Custom => "自定义模式",
    }
}

fn run_worker(
    rx: Receiver<BackendCmd>,
    tx: Sender<BackendEvent>,
    waker: Arc<Mutex<Option<Waker>>>,
) {
    let mut backend_opt: Option<Box<dyn Backend>> = None;

    while let Ok(cmd) = rx.recv() {
        if matches!(cmd, BackendCmd::Shutdown) {
            break;
        }

        // Pure-OS device toggle commands do not require EC/WMI backend initialization.
        match cmd {
            BackendCmd::RefreshDeviceToggles => {
                emit(
                    &tx,
                    &waker,
                    BackendEvent::DeviceToggles(read_device_toggles()),
                );
                continue;
            }
            BackendCmd::SetBluetooth(v) => {
                let rc = sysctrl::set_bluetooth(v);
                if rc != 0 {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: "切换蓝牙状态失败".into(),
                            is_error: true,
                        },
                    );
                }
                emit(
                    &tx,
                    &waker,
                    BackendEvent::DeviceToggles(read_device_toggles()),
                );
                continue;
            }
            BackendCmd::SetTouchpad(v) => {
                let rc = sysctrl::set_touchpad(v);
                if rc != 0 {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: "切换触摸板状态失败".into(),
                            is_error: true,
                        },
                    );
                }
                emit(
                    &tx,
                    &waker,
                    BackendEvent::DeviceToggles(read_device_toggles()),
                );
                continue;
            }
            BackendCmd::SetCamera(v) => {
                let rc = sysctrl::set_camera_direct(v);
                if rc != 0 {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: "切换摄像头状态失败".into(),
                            is_error: true,
                        },
                    );
                }
                emit(
                    &tx,
                    &waker,
                    BackendEvent::DeviceToggles(read_device_toggles()),
                );
                continue;
            }
            BackendCmd::SetNumLock(v) => {
                let rc = sysctrl::set_numlock(v);
                if rc != 0 {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: "切换 NumLock 状态失败".into(),
                            is_error: true,
                        },
                    );
                }
                emit(
                    &tx,
                    &waker,
                    BackendEvent::DeviceToggles(read_device_toggles()),
                );
                continue;
            }
            _ => {}
        }

        if backend_opt.is_none() {
            match open_backend() {
                Ok(b) => backend_opt = Some(b),
                Err(e) => {
                    emit(&tx, &waker, BackendEvent::Error(e));
                    continue;
                }
            }
        }
        let backend = backend_opt.as_ref().expect("backend initialized");

        let push_status = |b: &dyn Backend| -> Result<(), String> {
            b.status()
                .map(|st| emit(&tx, &waker, BackendEvent::Status(st)))
                .map_err(|e| e.to_string())
        };

        let res: Result<(), String> = match cmd {
            BackendCmd::RefreshStatus => {
                emit(
                    &tx,
                    &waker,
                    BackendEvent::DeviceToggles(read_device_toggles()),
                );
                push_status(backend.as_ref())
            }
            BackendCmd::PollTelemetry { include_gpu } => backend
                .telemetry_with_options(include_gpu)
                .map(|t| emit(&tx, &waker, BackendEvent::Telemetry(t)))
                .map_err(|e| e.to_string()),
            BackendCmd::SetMode(m) => backend
                .set_performance_mode(m)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: format!("已切换至{}", mode_display_name(m)),
                            is_error: false,
                        },
                    );
                    push_status(backend.as_ref())
                }),
            BackendCmd::SetQuickCool(v) => backend
                .set_quick_cool(v)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::SetPowerLimits(l) => backend
                .set_power_limits(l)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: format!("已应用功耗墙：{}/{} / {} W", l.spl, l.sppt, l.fppt),
                            is_error: false,
                        },
                    );
                    push_status(backend.as_ref())
                }),
            BackendCmd::SetFanSensitivity(s) => backend
                .set_fan_sensitivity(s)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::SetFanCurve(c) => backend
                .set_fan_curve(c)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: "自定义风扇曲线已应用".into(),
                            is_error: false,
                        },
                    );
                    push_status(backend.as_ref())
                }),
            BackendCmd::SetLight(l) => backend
                .set_light_state(l)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::ResetLight => {
                backend
                    .reset_light()
                    .map_err(|e| e.to_string())
                    .and_then(|_| {
                        emit(
                            &tx,
                            &waker,
                            BackendEvent::Toast {
                                message: "键盘灯效已恢复默认".into(),
                                is_error: false,
                            },
                        );
                        push_status(backend.as_ref())
                    })
            }
            BackendCmd::SetWinLock(v) => backend
                .set_win_key_lock(v)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::SetFnLock(v) => backend
                .set_fn_key_lock(v)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::SetUsbCharging(v) => backend
                .set_usb_charging(v)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::SetAutoPowerOn(v) => backend
                .set_auto_power_on(v)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::SetBatteryHealth(b) => backend
                .set_battery_health(b)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::SetGpuMode(g) => backend
                .set_gpu_mode(g)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    emit(
                        &tx,
                        &waker,
                        BackendEvent::Toast {
                            message: "显卡模式已更新，重启后生效".into(),
                            is_error: false,
                        },
                    );
                    push_status(backend.as_ref())
                }),
            BackendCmd::SetEcSleep(s) => backend
                .set_ec_sleep(s)
                .map_err(|e| e.to_string())
                .and_then(|_| push_status(backend.as_ref())),
            BackendCmd::Shutdown
            | BackendCmd::RefreshDeviceToggles
            | BackendCmd::SetBluetooth(_)
            | BackendCmd::SetTouchpad(_)
            | BackendCmd::SetCamera(_)
            | BackendCmd::SetNumLock(_) => break,
        };

        if let Err(err) = res {
            emit(&tx, &waker, BackendEvent::Error(err));
        }
    }
}
