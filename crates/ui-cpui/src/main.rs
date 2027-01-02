#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend_worker;
mod display;
mod sysctrl;
mod syswatch;
mod tray_icon;
mod widgets;

use std::collections::VecDeque;

use cpui::{
    App, AppControl, Appearance, BaseColor, Color, FontWeight, IconName, Options, Theme, Tone, Ui,
    Window,
};
use cpui_desktop::{Acquired, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu};
use xptera_core::{
    BatteryHealthMode, EcSleepState, FanCurve, FanSensitivity, GpuMode, LightEffect, LightState,
    PerformanceMode, PowerLimits, SystemStatus,
};

use backend_worker::{BackendCmd, BackendEvent, BackendHandle, DeviceToggles};
use widgets::{
    BrandMark, FanCurveEditor, HairlineH, KeyboardPreview, RingGauge, SlimBar, StatusDot,
    TelemetryChart, WinBtnGlyph, WinBtnKind, rgb,
};

const APP_ID: &str = "io.xptera.control-center";
const APP_VERSION: &str = env!("XPTERA_VERSION");
const HISTORY_LEN: usize = 30;

const RGB_PRESETS: [u32; 8] = [
    0x007aff, 0x0d9488, 0x5856d6, 0xec4899, 0xef4444, 0xf97316, 0xeab308, 0xffffff,
];

const APPEARANCES: [(Appearance, &str); 3] = [
    (Appearance::System, "跟随系统"),
    (Appearance::Light, "浅色"),
    (Appearance::Dark, "深色"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Tuning,
    Lighting,
    Display,
    System,
}

/// White-dominant theme with light gray neutral chrome and semantic colors only where meaningful.
#[derive(Clone, Copy)]
struct Mono {
    bg: Color,
    sidebar: Color,
    surface: Color,
    surface_low: Color,
    surface_high: Color,
    pill_bg: Color,
    border: Color,
    ink: Color,
    ink_on_ink: Color,
    fg: Color,
    fg_muted: Color,
    fg_subtle: Color,
    track: Color,
    cpu_line: Color,
    gpu_line: Color,
    cool_blue: Color,
    green: Color,
    amber: Color,
    red: Color,
    hover: Color,
    is_dark: bool,
}

struct XpteraApp {
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    tray_tried: bool,
    start_in_tray: bool,
    last_tray_mode: Option<PerformanceMode>,
    last_tray_fn_lock: Option<bool>,
    last_tray_quick_cool: Option<bool>,

    backend: BackendHandle,
    page: Page,
    status: Option<SystemStatus>,
    toggles: DeviceToggles,
    cpu_temp_hist: VecDeque<f32>,
    gpu_temp_hist: VecDeque<f32>,
    error_banner: Option<String>,
    toast_msg: Option<(String, bool)>,

    // Editable drafts
    draft_limits: PowerLimits,
    draft_curve: FanCurve,
    curve_edit_gpu: bool,
    draft_light: LightState,
    draft_light_color: Color,
    draft_ec_sleep: EcSleepState,
    draft_dirty_init: bool,

    // Display settings
    disp_w: u32,
    disp_h: u32,
    disp_hz: u32,
    disp_rates: Vec<u32>,
    auto_refresh: bool,

    // Appearance
    appearance: Appearance,
    compact: bool,
}

impl XpteraApp {
    fn new(instance: Option<SingleInstance>, start_in_tray: bool) -> Self {
        let (disp_w, disp_h, disp_hz, disp_rates) = display::query_display_info();
        let backend = BackendHandle::spawn(!start_in_tray);
        backend.send(BackendCmd::RefreshStatus);

        Self {
            instance,
            tray: None,
            tray_tried: false,
            start_in_tray,
            last_tray_mode: None,
            last_tray_fn_lock: None,
            last_tray_quick_cool: None,
            backend,
            page: Page::Home,
            status: None,
            toggles: DeviceToggles {
                bluetooth: -1,
                touchpad: -1,
                camera: -1,
                numlock: -1,
            },
            cpu_temp_hist: VecDeque::with_capacity(HISTORY_LEN),
            gpu_temp_hist: VecDeque::with_capacity(HISTORY_LEN),
            error_banner: None,
            toast_msg: None,
            draft_limits: PowerLimits {
                spl: 45,
                sppt: 65,
                fppt: 85,
                tjmax: 95,
                tjmax_enabled: false,
            },
            draft_curve: FanCurve::default(),
            curve_edit_gpu: false,
            draft_light: LightState::default(),
            draft_light_color: Color::hex(0xffffff),
            draft_ec_sleep: EcSleepState {
                enabled: false,
                days: 3,
            },
            draft_dirty_init: false,
            disp_w,
            disp_h,
            disp_hz,
            disp_rates,
            auto_refresh: true,
            appearance: Appearance::System,
            compact: false,
        }
    }

    fn build_themes(&self) -> (Theme, Theme) {
        let light = Theme::light()
            .with_base_color(BaseColor::Neutral)
            .with_accent(Color::hex(0x18181b))
            .with_radius(10.0);
        let dark = Theme::dark()
            .with_base_color(BaseColor::Neutral)
            .with_accent(Color::hex(0xf4f4f5))
            .with_radius(10.0);
        if self.compact {
            (light.compact(), dark.compact())
        } else {
            (light, dark)
        }
    }

    fn mono(&self, ui: &Ui<'_>) -> Mono {
        let t = ui.theme();
        let is_dark = t.background.r + t.background.g + t.background.b < 1.2;
        if is_dark {
            Mono {
                bg: Color::hex(0x0e0e11),
                sidebar: Color::hex(0x141418),
                surface: Color::hex(0x18181c),
                surface_low: Color::hex(0x202026),
                surface_high: Color::hex(0x2a2a31),
                pill_bg: Color::hex(0x26262c),
                border: Color::hex(0xffffff).alpha(0.085),
                ink: Color::hex(0xf4f4f5),
                ink_on_ink: Color::hex(0x09090b),
                fg: Color::hex(0xf4f4f5),
                fg_muted: Color::hex(0xa1a1aa),
                fg_subtle: Color::hex(0x71717a),
                track: Color::hex(0xffffff).alpha(0.11),
                cpu_line: Color::hex(0xfb923c),
                gpu_line: Color::hex(0x34d399),
                cool_blue: Color::hex(0x38bdf8),
                green: Color::hex(0x4ade80),
                amber: Color::hex(0xfbbf24),
                red: Color::hex(0xf87171),
                hover: Color::hex(0xffffff).alpha(0.06),
                is_dark: true,
            }
        } else {
            Mono {
                bg: Color::hex(0xfafafa),
                sidebar: Color::hex(0xffffff),
                surface: Color::hex(0xffffff),
                surface_low: Color::hex(0xf6f6f7),
                surface_high: Color::hex(0xefeff2),
                pill_bg: Color::hex(0xf3f3f5),
                border: Color::hex(0x000000).alpha(0.075),
                ink: Color::hex(0x18181b),
                ink_on_ink: Color::hex(0xffffff),
                fg: Color::hex(0x111113),
                fg_muted: Color::hex(0x63636a),
                fg_subtle: Color::hex(0x8a8a93),
                track: Color::hex(0x000000).alpha(0.065),
                cpu_line: Color::hex(0xea580c),
                gpu_line: Color::hex(0x059669),
                cool_blue: Color::hex(0x0284c7),
                green: Color::hex(0x16a34a),
                amber: Color::hex(0xd97706),
                red: Color::hex(0xdc2626),
                hover: Color::hex(0x000000).alpha(0.04),
                is_dark: false,
            }
        }
    }

    fn drain_backend_events(&mut self) {
        while let Some(ev) = self.backend.try_recv() {
            match ev {
                BackendEvent::Status(st) => {
                    self.error_banner = None;
                    if !self.draft_dirty_init {
                        self.draft_limits = st.power_limits;
                        self.draft_curve = st.fan_curve;
                        self.draft_light = st.light_state;
                        self.draft_light_color = rgb(
                            st.light_state.red,
                            st.light_state.green,
                            st.light_state.blue,
                        );
                        self.draft_ec_sleep = st.ec_sleep;
                        self.draft_dirty_init = true;
                    }
                    self.push_temp_sample(
                        st.thermal_state.cpu_temperature as f32,
                        st.thermal_state.gpu_temperature as f32,
                    );
                    self.status = Some(st);
                }
                BackendEvent::Telemetry(t) => {
                    self.push_temp_sample(
                        t.thermal_state.cpu_temperature as f32,
                        t.thermal_state.gpu_temperature as f32,
                    );
                    if let Some(st) = self.status.as_mut() {
                        st.thermal_state = t.thermal_state;
                        st.fan_state = t.fan_state;
                        st.power_state = t.power_state;
                        st.performance_mode = t.performance_mode;
                        st.quick_cool = t.quick_cool;
                        st.cpu_telemetry = t.cpu_telemetry;
                        st.gpu_telemetry = t.gpu_telemetry;
                    }
                }
                BackendEvent::DeviceToggles(t) => {
                    self.toggles = t;
                }
                BackendEvent::PowerChanged { ac_online } => {
                    if self.auto_refresh && !self.disp_rates.is_empty() {
                        let ac = ac_online.unwrap_or_else(|| {
                            self.status
                                .as_ref()
                                .is_some_and(|s| s.power_state.ac_online)
                        });
                        let target_hz = if ac {
                            *self.disp_rates.iter().max().unwrap_or(&self.disp_hz)
                        } else {
                            *self.disp_rates.iter().min().unwrap_or(&self.disp_hz)
                        };
                        if target_hz != self.disp_hz && display::set_refresh_rate(target_hz) {
                            self.disp_hz = target_hz;
                        }
                    }
                }
                BackendEvent::Toast { message, is_error } => {
                    self.toast_msg = Some((message, is_error));
                }
                BackendEvent::Error(err) => {
                    self.error_banner = Some(err);
                }
            }
        }
    }

    fn push_temp_sample(&mut self, cpu: f32, gpu: f32) {
        if self.cpu_temp_hist.len() >= HISTORY_LEN {
            self.cpu_temp_hist.pop_front();
        }
        if self.gpu_temp_hist.len() >= HISTORY_LEN {
            self.gpu_temp_hist.pop_front();
        }
        self.cpu_temp_hist.push_back(cpu);
        self.gpu_temp_hist.push_back(gpu);
    }

    fn sync_tray(&mut self) {
        let Some(tray) = self.tray.as_ref() else {
            return;
        };
        let mode = self
            .status
            .as_ref()
            .map(|s| s.performance_mode)
            .unwrap_or(PerformanceMode::Balanced);
        let quick_cool = self.status.as_ref().is_some_and(|s| s.quick_cool);
        let fn_lock = self
            .status
            .as_ref()
            .is_some_and(|s| s.light_state.fn_key_locked);

        if self.last_tray_mode == Some(mode)
            && self.last_tray_quick_cool == Some(quick_cool)
            && self.last_tray_fn_lock == Some(fn_lock)
        {
            return;
        }
        self.last_tray_mode = Some(mode);
        self.last_tray_quick_cool = Some(quick_cool);
        self.last_tray_fn_lock = Some(fn_lock);

        tray.set_icon(&tray_icon::mode_bitmap(mode));
        let mode_cn = mode_cn_name(mode);
        tray.set_tooltip(&format!("X-Ptera · {mode_cn}"));
        let menu = TrayMenu::new()
            .item(TrayItem::new("show", "显示主界面"))
            .separator()
            .item(TrayItem::new("quiet", "静音模式").checked(matches!(
                mode,
                PerformanceMode::Quiet | PerformanceMode::QuietBattery
            )))
            .item(TrayItem::new("balanced", "均衡模式").checked(matches!(
                mode,
                PerformanceMode::Balanced | PerformanceMode::BalancedBattery
            )))
            .item(
                TrayItem::new("performance", "狂暴模式")
                    .checked(matches!(mode, PerformanceMode::Performance)),
            )
            .item(
                TrayItem::new("custom", "自定义模式")
                    .checked(matches!(mode, PerformanceMode::Custom)),
            )
            .separator()
            .item(TrayItem::new("quick_cool", "一键强冷").checked(quick_cool))
            .item(TrayItem::new("fn_lock", "Fn 硬件锁").checked(fn_lock))
            .separator()
            .item(TrayItem::new("quit", "退出 X-Ptera"));
        tray.set_menu(&menu);
    }

    fn show_main_window(&mut self, app: &mut AppControl<'_>) {
        if !app.windows().contains(&Window::MAIN) {
            app.open_window(Window::MAIN, main_window_options(self.build_themes()));
        } else {
            app.focus_window(Window::MAIN);
        }
        self.backend.set_polling_enabled(true);
        self.backend.send(BackendCmd::RefreshStatus);
    }

    fn power_info(&self) -> (&'static str, IconName) {
        let Some(st) = self.status.as_ref() else {
            return ("检测中", IconName::Power);
        };
        if !st.power_state.ac_online {
            ("电池供电", IconName::Battery)
        } else if st.power_state.charge_mode {
            ("适配器供电", IconName::Plug)
        } else {
            ("USB供电", IconName::Usb)
        }
    }

    fn can_use_ac_only(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.power_state.ac_online && s.power_state.charge_mode)
    }

    /// Navigation Drawer mirroring `Main.qml` in pure black/white/gray.
    fn render_sidebar(&mut self, ui: &mut Ui<'_>, m: Mono) {
        ui.column()
            .w(216)
            .h_fill()
            .bg(m.sidebar)
            .border_r(1, m.border)
            .p(14)
            .gap(6)
            .children(|ui| {
                // Brand header (matches Main.qml) — also acts as window drag area
                ui.row()
                    .w_fill()
                    .gap(10)
                    .px(6)
                    .pt(12)
                    .pb(14)
                    .items_center()
                    .drag_window()
                    .children(|ui| {
                        ui.add(BrandMark {
                            size: 32.0,
                            bg: m.ink,
                            fg: m.ink_on_ink,
                        });
                        ui.column().gap(0).children(|ui| {
                            ui.text("X-Ptera")
                                .text_size(15.5)
                                .font_weight(FontWeight(700))
                                .text_color(m.fg);
                            ui.text("翼龙 16X 控制中心")
                                .text_size(11)
                                .text_color(m.fg_subtle);
                        });
                    });

                let items: [(Page, IconName, &str); 5] = [
                    (Page::Home, IconName::Home, "主页总览"),
                    (Page::Tuning, IconName::Cpu, "性能调校"),
                    (Page::Lighting, IconName::Lightbulb, "键盘灯效"),
                    (Page::Display, IconName::Monitor, "显示色彩"),
                    (Page::System, IconName::Settings, "设备系统"),
                ];

                for (target, icon, label) in items {
                    let active = self.page == target;
                    let pill_bg = if active {
                        m.surface_high
                    } else {
                        Color::hex(0x000000).alpha(0.0)
                    };
                    let icon_col = if active { m.fg } else { m.fg_muted };
                    let text_col = if active { m.fg } else { m.fg_muted };

                    let (_, resp) = ui
                        .row()
                        .w_fill()
                        .h(44)
                        .px(16)
                        .gap(12)
                        .items_center()
                        .rounded(22)
                        .bg(pill_bg)
                        .hover(|s| if active { s } else { s.bg(m.hover) })
                        .children_with_response(|ui| {
                            ui.icon(icon).size(18).text_color(icon_col);
                            ui.text(label)
                                .text_size(13.5)
                                .text_color(text_col)
                                .when(active, |t| t.font_weight(FontWeight(600)));
                        });

                    if resp.clicked() && !active {
                        if target == Page::Display {
                            let (w, h, hz, rates) = display::query_display_info();
                            self.disp_w = w;
                            self.disp_h = h;
                            self.disp_hz = hz;
                            self.disp_rates = rates;
                        }
                        self.page = target;
                    }
                }

                ui.spacer();

                // Bottom power summary + monochrome appearance segmented bar
                let (pwr_txt, pwr_icon) = self.power_info();
                let bat_pct = self
                    .status
                    .as_ref()
                    .map(|s| s.power_state.battery_percent)
                    .unwrap_or(0);
                let bat_color = if bat_pct < 20 {
                    m.red
                } else if bat_pct < 50
                    && self
                        .status
                        .as_ref()
                        .is_some_and(|s| !s.power_state.ac_online)
                {
                    m.amber
                } else {
                    m.green
                };
                ui.column().w_fill().px(6).py(6).gap(6).children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.row().gap(6).items_center().children(|ui| {
                                ui.icon(pwr_icon).size(13.5).text_color(m.fg_muted);
                                ui.text(pwr_txt).text_size(11.5).text_color(m.fg_muted);
                            });
                            ui.text(format_args!("{bat_pct}%"))
                                .text_size(11.5)
                                .tabular_nums(true)
                                .font_weight(FontWeight(500))
                                .text_color(m.fg);
                        });
                    ui.add(SlimBar {
                        fraction: bat_pct as f32 / 100.0,
                        color: bat_color,
                        track: m.track,
                        height: 4.0,
                    });
                });

                ui.row()
                    .w_fill()
                    .p(3)
                    .gap(2)
                    .rounded(10)
                    .bg(m.surface_low)
                    .children(|ui| {
                        for (mode, lbl) in [
                            (Appearance::System, "自动"),
                            (Appearance::Light, "浅色"),
                            (Appearance::Dark, "深色"),
                        ] {
                            let active = self.appearance == mode;
                            let (_, r) = ui
                                .row()
                                .w_fill()
                                .h(26)
                                .justify_center()
                                .items_center()
                                .rounded(7)
                                .bg(if active {
                                    m.surface
                                } else {
                                    Color::hex(0x000000).alpha(0.0)
                                })
                                .when(active && !m.is_dark, |c| c.shadow_sm())
                                .children_with_response(|ui| {
                                    ui.text(lbl)
                                        .text_size(11.5)
                                        .text_color(if active { m.fg } else { m.fg_muted })
                                        .when(active, |t| t.font_weight(FontWeight(600)));
                                });
                            if r.clicked() && !active {
                                self.appearance = mode;
                                ui.set_appearance(mode);
                            }
                        }
                    });
            });
    }

    /// Mirrors Qt `HomePage.qml` 1:1 in pure black / white / gray:
    /// Hero Card (4 mode tiles) + 4 Ring Gauge Cards + Bottom 60/40 (Curve + Quick Toggles).
    /// Frameless top drag strip with custom self-drawn Minimize / Maximize / Close buttons.
    fn render_title_bar(&mut self, ui: &mut Ui<'_>, m: Mono) {
        let is_max = ui.window_maximized();
        let close_to_tray = self.tray.is_some();

        ui.row()
            .w_fill()
            .h(38)
            .pl(22)
            .pr(8)
            .items_center()
            .justify_between()
            .children(|ui| {
                // Draggable left region showing subtle current page name on sub-pages
                let page_label = match self.page {
                    Page::Home => "",
                    Page::Tuning => "性能调校",
                    Page::Lighting => "键盘灯效",
                    Page::Display => "显示色彩",
                    Page::System => "设备系统",
                };
                ui.row()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .drag_window()
                    .children(|ui| {
                        if !page_label.is_empty() {
                            ui.text(page_label)
                                .text_size(12.5)
                                .font_weight(FontWeight(600))
                                .text_color(m.fg_muted);
                        }
                    });

                // Custom top-right caption buttons (rounded minimal pills matching white aesthetic)
                ui.row().gap(2).items_center().children(|ui| {
                    // Minimize
                    let (_, min_r) = ui
                        .row()
                        .size(34, 28)
                        .center()
                        .rounded(7)
                        .hover(|s| s.bg(m.hover))
                        .children_with_response(|ui| {
                            ui.add(WinBtnGlyph {
                                kind: WinBtnKind::Minimize,
                                color: m.fg_muted,
                            });
                        });
                    if min_r.clicked() {
                        ui.minimize_window();
                    }

                    // Maximize / Restore
                    let (_, max_r) = ui
                        .row()
                        .size(34, 28)
                        .center()
                        .rounded(7)
                        .hover(|s| s.bg(m.hover))
                        .children_with_response(|ui| {
                            ui.add(WinBtnGlyph {
                                kind: if is_max {
                                    WinBtnKind::Restore
                                } else {
                                    WinBtnKind::Maximize
                                },
                                color: m.fg_muted,
                            });
                        });
                    if max_r.clicked() {
                        ui.set_window_maximized(!is_max);
                    }

                    // Close (soft red hover wash; hides to tray when tray icon is active)
                    let close_hover = Color::hex(0xef4444).alpha(0.14);
                    let (_, cls_r) = ui
                        .row()
                        .size(34, 28)
                        .center()
                        .rounded(7)
                        .hover(move |s| s.bg(close_hover))
                        .children_with_response(|ui| {
                            ui.add(WinBtnGlyph {
                                kind: WinBtnKind::Close,
                                color: m.fg_muted,
                            });
                        });
                    if cls_r.clicked() {
                        if close_to_tray {
                            self.backend.set_polling_enabled(false);
                            ui.hide_window();
                        } else {
                            ui.close_window();
                        }
                    }
                });
            });
    }

    fn render_home(&mut self, ui: &mut Ui<'_>, m: Mono) {
        let Some(st) = self.status.clone() else {
            ui.column()
                .w_fill()
                .p(28)
                .gap(6)
                .rounded(24)
                .bg(m.surface)
                .border(1, m.border)
                .children(|ui| {
                    ui.text("正在连接硬件后端...")
                        .text_size(15)
                        .font_weight(FontWeight(600))
                        .text_color(m.fg);
                    ui.text("正在读取 EC 与传感器状态，请稍候。")
                        .text_size(12.5)
                        .text_color(m.fg_muted);
                    if let Some(err) = &self.error_banner {
                        ui.text(err).text_color(m.fg);
                    }
                });
            return;
        };

        let ac_full = self.can_use_ac_only();
        let cpu_temp = st.thermal_state.cpu_temperature as f32;
        let gpu_temp = st.thermal_state.gpu_temperature as f32;
        let cpu_rpm = st.fan_state.cpu_rpm;
        let gpu_rpm = st.fan_state.gpu_rpm;
        let cpu_max = st.fan_state.cpu_max_rpm.max(1000) as f32;
        let gpu_max = st.fan_state.gpu_max_rpm.max(1000) as f32;
        let (pwr_txt, pwr_icon) = self.power_info();

        // === 1. Hero Card: Machine title + Power/MUX pills + Quick Cool + 4 Mode Tiles ===
        ui.column()
            .w_fill()
            .p(20)
            .gap(16)
            .rounded(24)
            .bg(m.surface)
            .border(1, m.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .gap(12)
                    .children(|ui| {
                        ui.column().gap(6).children(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text("机械革命 · 翼龙 16X")
                                    .text_size(20)
                                    .font_weight(FontWeight(700))
                                    .text_color(m.fg);

                                // Power source pill (neutral light-gray pill with subtle semantic icon only)
                                let pwr_color = if !st.power_state.ac_online {
                                    m.amber
                                } else if st.power_state.charge_mode {
                                    m.green
                                } else {
                                    m.cool_blue
                                };
                                ui.row()
                                    .px(9)
                                    .py(4)
                                    .gap(5)
                                    .items_center()
                                    .rounded(12)
                                    .bg(m.pill_bg)
                                    .children(|ui| {
                                        ui.icon(pwr_icon).size(13).text_color(pwr_color);
                                        ui.text(format_args!(
                                            "{pwr_txt} · {}%",
                                            st.power_state.battery_percent
                                        ))
                                        .text_size(11)
                                        .font_weight(FontWeight(600))
                                        .text_color(m.fg);
                                    });

                                // GPU MUX pill
                                ui.row()
                                    .px(9)
                                    .py(4)
                                    .gap(5)
                                    .items_center()
                                    .rounded(12)
                                    .bg(m.pill_bg)
                                    .children(|ui| {
                                        ui.icon(IconName::Monitor).size(13).text_color(m.fg_muted);
                                        ui.text(gpu_mode_cn(st.gpu_mode))
                                            .text_size(11)
                                            .font_weight(FontWeight(600))
                                            .text_color(m.fg);
                                    });
                            });

                            let cpu_name = st.machine_info.cpu_name.as_deref().unwrap_or("");
                            let gpu_part = if st.gpu_telemetry.available
                                && !st.gpu_telemetry.name.is_empty()
                            {
                                st.gpu_telemetry.name.as_str()
                            } else if st.machine_info.dgpu_online {
                                "独立显卡在线"
                            } else {
                                "独显休眠"
                            };
                            let ec_ver = st.machine_info.ec_version.as_deref().unwrap_or("--");
                            let sub = if cpu_name.is_empty() {
                                format!("{gpu_part}  ·  EC {ec_ver}")
                            } else {
                                format!("{cpu_name}  ·  {gpu_part}  ·  EC {ec_ver}")
                            };
                            ui.text(sub).text_size(11.5).text_color(m.fg_muted);
                        });

                        // Quick Cool button (neutral light gray at rest; icy blue only when active)
                        let qc_on = st.quick_cool;
                        let (_, qc_resp) = ui
                            .row()
                            .px(14)
                            .py(8)
                            .gap(6)
                            .items_center()
                            .rounded(20)
                            .bg(if qc_on { m.cool_blue } else { m.pill_bg })
                            .hover(|s| if qc_on { s } else { s.bg(m.surface_high) })
                            .children_with_response(|ui| {
                                ui.icon(IconName::Snowflake).size(15).text_color(if qc_on {
                                    Color::hex(0xffffff)
                                } else {
                                    m.fg_muted
                                });
                                ui.text(if qc_on {
                                    "强冷运行中"
                                } else {
                                    "一键强冷"
                                })
                                .text_size(12.5)
                                .font_weight(FontWeight(600))
                                .text_color(if qc_on {
                                    Color::hex(0xffffff)
                                } else {
                                    m.fg
                                });
                            });
                        if qc_resp.clicked() {
                            self.backend.send(BackendCmd::SetQuickCool(!qc_on));
                        }
                    });

                // 4 Performance Mode Tiles: calm neutral gray at rest, understated color only on active
                let cur_slot = match st.performance_mode {
                    PerformanceMode::Quiet | PerformanceMode::QuietBattery => 0usize,
                    PerformanceMode::Balanced | PerformanceMode::BalancedBattery => 1,
                    PerformanceMode::Performance => 2,
                    PerformanceMode::Custom => 3,
                };
                let modes: [(usize, &str, &str, IconName, Color, bool); 4] = [
                    (
                        0,
                        "静音",
                        "低噪长续航",
                        IconName::Leaf,
                        Color::hex(0x16a34a),
                        false,
                    ),
                    (
                        1,
                        "均衡",
                        "日常全能",
                        IconName::Zap,
                        Color::hex(0x0d9488),
                        false,
                    ),
                    (
                        2,
                        "狂暴",
                        "满血游戏",
                        IconName::Flame,
                        Color::hex(0xd97706),
                        true,
                    ),
                    (
                        3,
                        "自定义",
                        "功耗与曲线",
                        IconName::Settings,
                        Color::hex(0x6366f1),
                        true,
                    ),
                ];

                ui.grid_cols(4).w_fill().gap(10).children(|ui| {
                    for (slot, title, sub, icon, accent_col, needs_ac) in modes {
                        let selected = cur_slot == slot;
                        let disabled = needs_ac && !ac_full;
                        let tile_bg = if selected {
                            m.surface_high
                        } else {
                            m.surface_low
                        };
                        let tile_border = if selected {
                            accent_col.alpha(0.55)
                        } else {
                            m.border
                        };
                        let icon_bg = if selected { accent_col } else { m.surface };
                        let icon_fg = if selected {
                            Color::hex(0xffffff)
                        } else if disabled {
                            m.fg_subtle
                        } else {
                            m.fg_muted
                        };
                        let text_fg = if disabled { m.fg_subtle } else { m.fg };

                        let (_, resp) = ui
                            .row()
                            .w_fill()
                            .h(74)
                            .px(13)
                            .py(12)
                            .gap(11)
                            .items_center()
                            .rounded(18)
                            .bg(tile_bg)
                            .border(if selected { 1.5 } else { 1.0 }, tile_border)
                            .hover(|s| {
                                if disabled || selected {
                                    s
                                } else {
                                    s.bg(m.surface_high)
                                }
                            })
                            .children_with_response(|ui| {
                                ui.row()
                                    .size(40, 40)
                                    .center()
                                    .rounded(12)
                                    .bg(icon_bg)
                                    .children(|ui| {
                                        ui.icon(icon).size(19).text_color(icon_fg);
                                    });
                                ui.column().gap(2).children(|ui| {
                                    ui.text(title)
                                        .text_size(14)
                                        .font_weight(FontWeight(700))
                                        .text_color(text_fg);
                                    ui.text(if disabled { "需适配器供电" } else { sub })
                                        .text_size(11)
                                        .text_color(m.fg_muted);
                                });
                            });

                        if resp.clicked() && !selected {
                            if disabled {
                                self.toast_msg =
                                    Some(("狂暴与自定义模式需适配器供电".into(), true));
                            } else {
                                let target = match slot {
                                    0 => {
                                        if st.power_state.ac_online {
                                            PerformanceMode::Quiet
                                        } else {
                                            PerformanceMode::QuietBattery
                                        }
                                    }
                                    1 => {
                                        if st.power_state.ac_online {
                                            PerformanceMode::Balanced
                                        } else {
                                            PerformanceMode::BalancedBattery
                                        }
                                    }
                                    2 => PerformanceMode::Performance,
                                    _ => PerformanceMode::Custom,
                                };
                                self.backend.send(BackendCmd::SetMode(target));
                            }
                        }
                    }
                });
            });

        // === 2. 4 Real-Time Monochrome Telemetry Gauge Cards (exact HomePage.qml 4-up row) ===
        ui.grid_cols(4).w_fill().gap(12).children(|ui| {
            // Card 1: CPU Temp
            let cpu_sub = if st.cpu_telemetry.power_available {
                if st.power_limits.spl > 0 {
                    format!(
                        "{:.1} / {} W",
                        st.cpu_telemetry.power_watts, st.power_limits.spl
                    )
                } else {
                    format!("{:.1} W", st.cpu_telemetry.power_watts)
                }
            } else {
                "TjMax 默认".into()
            };
            let cpu_pill = if st.cpu_telemetry.clock_mhz > 0 {
                format!("{} MHz", st.cpu_telemetry.clock_mhz)
            } else {
                "硬件预设功耗".into()
            };
            let cpu_ring = if cpu_temp >= 85.0 { m.red } else { m.cpu_line };
            gauge_card(
                ui,
                m,
                IconName::Cpu,
                "CPU 温度",
                Some(&format!("{}%", st.cpu_telemetry.utilization_percent)),
                cpu_temp,
                105.0,
                &format!("{cpu_temp:.0}"),
                "°C",
                &cpu_sub,
                &cpu_pill,
                cpu_ring,
            );

            // Card 2: GPU Temp
            let gpu_on = st.gpu_telemetry.available;
            let gpu_right = if gpu_on {
                format!("{}%", st.gpu_telemetry.utilization_percent)
            } else if st.machine_info.dgpu_online {
                "在线".into()
            } else {
                "休眠".into()
            };
            let gpu_sub = if gpu_on {
                if st.gpu_telemetry.power_limit_watts > 0.0 {
                    format!(
                        "{:.1} / {:.0} W",
                        st.gpu_telemetry.power_watts, st.gpu_telemetry.power_limit_watts
                    )
                } else {
                    format!("{:.1} W", st.gpu_telemetry.power_watts)
                }
            } else if st.machine_info.dgpu_online {
                "独显在线".into()
            } else {
                "独显休眠".into()
            };
            let gpu_pill = if gpu_on {
                format!(
                    "{} / {} MHz",
                    st.gpu_telemetry.graphics_clock_mhz, st.gpu_telemetry.memory_clock_mhz
                )
            } else {
                "等待独显唤醒".into()
            };
            let gpu_ring = if gpu_temp >= 82.0 { m.red } else { m.gpu_line };
            gauge_card(
                ui,
                m,
                IconName::Zap,
                "GPU 温度",
                Some(&gpu_right),
                gpu_temp,
                95.0,
                &format!("{gpu_temp:.0}"),
                "°C",
                &gpu_sub,
                &gpu_pill,
                gpu_ring,
            );

            // Card 3: CPU Fan
            let f1_pct = ((cpu_rpm as f32 / cpu_max) * 100.0).round() as u32;
            let f1_pill = if cpu_rpm == 0 {
                "低温静默停转".into()
            } else {
                format!("上限 {} RPM", st.fan_state.cpu_max_rpm)
            };
            gauge_card(
                ui,
                m,
                IconName::Refresh,
                "CPU 风扇",
                None,
                cpu_rpm as f32,
                cpu_max,
                &format!("{cpu_rpm}"),
                "RPM",
                &format!("{f1_pct}%"),
                &f1_pill,
                m.cpu_line,
            );

            // Card 4: GPU Fan
            let f2_pct = ((gpu_rpm as f32 / gpu_max) * 100.0).round() as u32;
            let f2_pill = if gpu_rpm == 0 {
                "低温静默停转".into()
            } else {
                format!("上限 {} RPM", st.fan_state.gpu_max_rpm)
            };
            gauge_card(
                ui,
                m,
                IconName::Refresh,
                "GPU 风扇",
                None,
                gpu_rpm as f32,
                gpu_max,
                &format!("{gpu_rpm}"),
                "RPM",
                &format!("{f2_pct}%"),
                &f2_pill,
                m.gpu_line,
            );
        });

        // === 3. Bottom Row (58 / 42 split matching HomePage.qml) ===
        ui.row().w_fill().gap(14).children(|ui| {
            // Left: Live temperature sparkline
            ui.column()
                .w(cpui::Sizing::Grow(58.0))
                .h(222)
                .p(18)
                .gap(10)
                .rounded(20)
                .bg(m.surface)
                .border(1, m.border)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text("实时温度曲线")
                                .text_size(14.5)
                                .font_weight(FontWeight(700))
                                .text_color(m.fg);
                            ui.row().gap(12).items_center().children(|ui| {
                                ui.row().gap(5).items_center().children(|ui| {
                                    ui.add(StatusDot {
                                        color: m.cpu_line,
                                        size: 8.0,
                                    });
                                    ui.text(format_args!("CPU {cpu_temp:.0}°C"))
                                        .text_size(11.5)
                                        .font_weight(FontWeight(600))
                                        .tabular_nums(true)
                                        .text_color(m.fg);
                                });
                                ui.row().gap(5).items_center().children(|ui| {
                                    ui.add(StatusDot {
                                        color: m.gpu_line,
                                        size: 8.0,
                                    });
                                    ui.text(format_args!("GPU {gpu_temp:.0}°C"))
                                        .text_size(11.5)
                                        .font_weight(FontWeight(600))
                                        .tabular_nums(true)
                                        .text_color(m.fg_muted);
                                });
                            });
                        });
                    let cpu_vec: Vec<f32> = self.cpu_temp_hist.iter().copied().collect();
                    let gpu_vec: Vec<f32> = self.gpu_temp_hist.iter().copied().collect();
                    ui.add(TelemetryChart {
                        cpu: &cpu_vec,
                        gpu: &gpu_vec,
                        max_samples: HISTORY_LEN,
                        cpu_color: m.cpu_line,
                        gpu_color: m.gpu_line,
                        grid_color: m.border,
                        dot_ring: m.surface,
                    });
                });

            // Right: Quick Controls (matches HomePage.qml exact 3 toggles + battery health pill)
            ui.column()
                .w(cpui::Sizing::Grow(42.0))
                .h(222)
                .p(18)
                .gap(12)
                .justify_between()
                .rounded(20)
                .bg(m.surface)
                .border(1, m.border)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text("快捷控制")
                                .text_size(14.5)
                                .font_weight(FontWeight(700))
                                .text_color(m.fg);
                            ui.row()
                                .px(8)
                                .py(3)
                                .rounded(10)
                                .bg(m.pill_bg)
                                .children(|ui| {
                                    ui.text(battery_health_cn(st.battery_health))
                                        .text_size(11)
                                        .font_weight(FontWeight(600))
                                        .text_color(m.fg);
                                });
                        });

                    let mut light_on = st.light_state.enabled;
                    let light_sub = if light_on {
                        format!("已开启 · 亮度 {}%", st.light_state.brightness_percent)
                    } else {
                        "已关闭".into()
                    };
                    if quick_toggle_row(ui, m, "键盘 RGB 背光", &light_sub, &mut light_on) {
                        let mut next = st.light_state;
                        next.enabled = light_on;
                        if next.enabled && next.brightness_percent == 0 {
                            next.brightness_percent = 80;
                        }
                        self.backend.send(BackendCmd::SetLight(next));
                    }

                    ui.add(HairlineH { color: m.border });

                    let mut win_lock = st.light_state.win_key_locked;
                    if quick_toggle_row(
                        ui,
                        m,
                        "Win 键硬件锁",
                        "防止游戏中误触 Windows 键",
                        &mut win_lock,
                    ) {
                        self.backend.send(BackendCmd::SetWinLock(win_lock));
                    }

                    ui.add(HairlineH { color: m.border });

                    let mut fn_lock = st.light_state.fn_key_locked;
                    if quick_toggle_row(
                        ui,
                        m,
                        "Fn 键硬件锁",
                        "锁定顶部 F1–F12 功能键模式",
                        &mut fn_lock,
                    ) {
                        self.backend.send(BackendCmd::SetFnLock(fn_lock));
                    }
                });
        });
    }

    fn render_tuning(&mut self, ui: &mut Ui<'_>, m: Mono) {
        let Some(st) = self.status.clone() else {
            ui.column()
                .w_fill()
                .p(20)
                .rounded(22)
                .bg(m.surface)
                .border(1, m.border)
                .children(|ui| {
                    ui.text("等待硬件状态加载...").text_color(m.fg_muted);
                });
            return;
        };

        if st.performance_mode != PerformanceMode::Custom {
            ui.row()
                .w_fill()
                .px(16)
                .py(12)
                .gap(10)
                .items_center()
                .rounded(16)
                .bg(m.pill_bg)
                .children(|ui| {
                    ui.icon(IconName::Info).size(16).text_color(m.fg);
                    ui.text("当前处于非自定义模式，功耗墙与风扇曲线仅在切换至「自定义」后生效。")
                        .text_size(12)
                        .text_color(m.fg_muted);
                });
        }

        ui.column()
            .w_fill()
            .p(20)
            .gap(14)
            .rounded(22)
            .bg(m.surface)
            .border(1, m.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("CPU 功耗墙")
                                .text_size(15.5)
                                .font_weight(FontWeight(700))
                                .text_color(m.fg);
                            ui.text("需满足 SPL ≤ sPPT ≤ fPPT（25–200 W）")
                                .text_size(11.5)
                                .text_color(m.fg_muted);
                        });
                        ui.row().gap(8).children(|ui| {
                            if ui.button("重置").outline().small().clicked() {
                                self.draft_limits = st.power_limits;
                            }
                            if ui.button("应用功耗墙").primary().small().clicked() {
                                let mut l = self.draft_limits;
                                l.sppt = l.sppt.max(l.spl);
                                l.fppt = l.fppt.max(l.sppt);
                                self.draft_limits = l;
                                self.backend.send(BackendCmd::SetPowerLimits(l));
                            }
                        });
                    });

                slider_row(
                    ui,
                    m,
                    "SPL 持续功耗",
                    &mut self.draft_limits.spl,
                    25..=140,
                    "W",
                );
                slider_row(
                    ui,
                    m,
                    "sPPT 短时功耗",
                    &mut self.draft_limits.sppt,
                    25..=170,
                    "W",
                );
                slider_row(
                    ui,
                    m,
                    "fPPT 峰值功耗",
                    &mut self.draft_limits.fppt,
                    30..=200,
                    "W",
                );

                ui.add(HairlineH { color: m.border });
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.switch(
                            &mut self.draft_limits.tjmax_enabled,
                            "启用过热保护关机阈值 (EC TjMax)",
                        );
                        if self.draft_limits.tjmax_enabled {
                            ui.text(format_args!("{} °C", self.draft_limits.tjmax))
                                .text_size(12.5)
                                .font_weight(FontWeight(600))
                                .tabular_nums(true)
                                .text_color(m.fg);
                        }
                    });
                if self.draft_limits.tjmax_enabled {
                    slider_row(
                        ui,
                        m,
                        "保护阈值",
                        &mut self.draft_limits.tjmax,
                        86..=105,
                        "°C",
                    );
                }
            });

        ui.column()
            .w_fill()
            .p(20)
            .gap(12)
            .rounded(22)
            .bg(m.surface)
            .border(1, m.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text("风扇响应速度")
                            .text_size(15.5)
                            .font_weight(FontWeight(700))
                            .text_color(m.fg);
                        let mut qc = st.quick_cool;
                        if ui.switch(&mut qc, "一键强冷").changed() {
                            self.backend.send(BackendCmd::SetQuickCool(qc));
                        }
                    });
                let mut sens = match st.fan_sensitivity {
                    FanSensitivity::Slow => 0usize,
                    FanSensitivity::Default => 1,
                    FanSensitivity::Fast => 2,
                };
                let prev = sens;
                ui.segmented(&mut sens).w_fill().children(|g| {
                    g.item(0, "平缓");
                    g.item(1, "默认");
                    g.item(2, "激进");
                });
                if sens != prev {
                    let target = match sens {
                        0 => FanSensitivity::Slow,
                        2 => FanSensitivity::Fast,
                        _ => FanSensitivity::Default,
                    };
                    self.backend.send(BackendCmd::SetFanSensitivity(target));
                }
            });

        ui.column()
            .w_fill()
            .p(20)
            .gap(12)
            .rounded(22)
            .bg(m.surface)
            .border(1, m.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("10 段风扇曲线")
                                .text_size(15.5)
                                .font_weight(FontWeight(700))
                                .text_color(m.fg);
                            ui.text("点击或拖动节点调整各档位转速百分比")
                                .text_size(11.5)
                                .text_color(m.fg_muted);
                        });
                        ui.row().gap(8).items_center().children(|ui| {
                            let mut target = usize::from(self.curve_edit_gpu);
                            ui.segmented(&mut target).small().children(|g| {
                                g.item(0, "CPU 风扇");
                                g.item(1, "GPU 风扇");
                            });
                            self.curve_edit_gpu = target == 1;
                            if ui.button("应用曲线").primary().small().clicked() {
                                self.backend.send(BackendCmd::SetFanCurve(self.draft_curve));
                            }
                        });
                    });
                ui.add(FanCurveEditor {
                    curve: &mut self.draft_curve,
                    edit_gpu: self.curve_edit_gpu,
                    line_color: if self.curve_edit_gpu {
                        m.gpu_line
                    } else {
                        m.cpu_line
                    },
                    grid_color: m.border,
                    dot_ring: m.surface,
                });
            });
    }

    fn render_lighting(&mut self, ui: &mut Ui<'_>, m: Mono) {
        let presets: Vec<Color> = RGB_PRESETS.iter().copied().map(Color::hex).collect();

        ui.column()
            .w_fill()
            .p(20)
            .gap(14)
            .rounded(22)
            .bg(m.surface)
            .border(1, m.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text("键盘背光控制")
                            .text_size(15.5)
                            .font_weight(FontWeight(700))
                            .text_color(m.fg);
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.switch(&mut self.draft_light.enabled, "背光开关");
                            if ui.button("恢复默认").outline().small().clicked() {
                                self.backend.send(BackendCmd::ResetLight);
                                self.draft_dirty_init = false;
                            }
                        });
                    });

                ui.add(KeyboardPreview {
                    state: self.draft_light,
                });

                let effect_opts: Vec<(LightEffect, &'static str)> = vec![
                    (LightEffect::Always, "常亮"),
                    (LightEffect::Breath, "呼吸"),
                    (LightEffect::GradualChange, "渐变"),
                    (LightEffect::Flow, "流光"),
                    (LightEffect::Wave, "波浪"),
                    (LightEffect::StarLight, "星光"),
                    (LightEffect::Ripples, "涟漪"),
                    (LightEffect::Snake, "蛇形"),
                    (LightEffect::Mark, "踏雪"),
                    (LightEffect::Radar, "雷达"),
                    (LightEffect::Music, "律动"),
                ];

                ui.add(HairlineH { color: m.border });
                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("灯效模式").w(88).text_sm().text_color(m.fg_muted);
                    ui.select(&mut self.draft_light.effect, &effect_opts);
                });

                slider_row(
                    ui,
                    m,
                    "背光亮度",
                    &mut self.draft_light.brightness_percent,
                    0..=100,
                    "%",
                );

                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("灯光颜色").w(88).text_sm().text_color(m.fg_muted);
                    if ui
                        .color_picker(&mut self.draft_light_color)
                        .presets(&presets)
                        .changed()
                    {
                        let c = self.draft_light_color;
                        self.draft_light.red = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
                        self.draft_light.green = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
                        self.draft_light.blue = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
                        self.draft_light.color_specify = true;
                    }
                });

                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button("应用灯效").primary().clicked() {
                        self.backend.send(BackendCmd::SetLight(self.draft_light));
                    }
                });
            });
    }

    fn render_display(&mut self, ui: &mut Ui<'_>, m: Mono) {
        ui.column()
            .w_fill()
            .p(20)
            .gap(14)
            .rounded(22)
            .bg(m.surface)
            .border(1, m.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("屏幕刷新率")
                                .text_size(15.5)
                                .font_weight(FontWeight(700))
                                .text_color(m.fg);
                            let info = if self.disp_w > 0 {
                                format!(
                                    "当前 {} × {} · {} Hz",
                                    self.disp_w, self.disp_h, self.disp_hz
                                )
                            } else {
                                "动态读取当前屏幕支持的刷新率档位".into()
                            };
                            ui.text(info).text_size(11.5).text_color(m.fg_muted);
                        });
                        ui.row()
                            .px(10)
                            .py(4)
                            .rounded(12)
                            .bg(m.pill_bg)
                            .children(|ui| {
                                ui.text(format_args!("{} Hz", self.disp_hz))
                                    .text_size(12)
                                    .font_weight(FontWeight(700))
                                    .tabular_nums(true)
                                    .text_color(m.fg);
                            });
                    });

                if !self.disp_rates.is_empty() {
                    ui.flow().gap(8).children(|ui| {
                        for hz in self.disp_rates.clone() {
                            let active = hz == self.disp_hz;
                            let (_, r) = ui
                                .row()
                                .px(18)
                                .py(8)
                                .gap(6)
                                .items_center()
                                .rounded(10)
                                .bg(if active { m.ink } else { m.surface_low })
                                .border(1, if active { m.ink } else { m.border })
                                .hover(|s| if active { s } else { s.bg(m.surface_high) })
                                .children_with_response(|ui| {
                                    ui.text(format_args!("{hz} Hz"))
                                        .text_size(12.5)
                                        .font_weight(FontWeight(600))
                                        .tabular_nums(true)
                                        .text_color(if active { m.ink_on_ink } else { m.fg });
                                });
                            if r.clicked() && !active {
                                if display::set_refresh_rate(hz) {
                                    self.disp_hz = hz;
                                    self.toast_msg =
                                        Some((format!("刷新率已切换至 {hz} Hz"), false));
                                } else {
                                    self.toast_msg = Some((format!("切换至 {hz} Hz 失败"), true));
                                }
                            }
                        }
                    });
                }

                ui.add(HairlineH { color: m.border });
                ui.switch(
                    &mut self.auto_refresh,
                    "刷新率自动切换（适配器/USB供电高刷，电池供电 60Hz）",
                );
            });
    }

    /// Mirrors Qt `SystemPage.qml`: GPU MUX 3-card + Battery Health 3-card + Device switches.
    fn render_system(&mut self, ui: &mut Ui<'_>, m: Mono) {
        if let Some(st) = self.status.clone() {
            // Card 1: GPU MUX Output Mode (3 monochrome tiles)
            ui.column()
                .w_fill()
                .p(20)
                .gap(14)
                .rounded(22)
                .bg(m.surface)
                .border(1, m.border)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.column().gap(2).children(|ui| {
                                ui.text("显卡输出模式（硬件 MUX）")
                                    .text_size(15.5)
                                    .font_weight(FontWeight(700))
                                    .text_color(m.fg);
                                ui.text("写入 EC RAM 0xC0 寄存器，切换后需重启生效")
                                    .text_size(11.5)
                                    .text_color(m.fg_muted);
                            });
                            ui.row()
                                .px(10)
                                .py(4)
                                .rounded(12)
                                .bg(m.pill_bg)
                                .children(|ui| {
                                    ui.text(if st.machine_info.dgpu_online {
                                        "独立显卡在线"
                                    } else {
                                        "独显休眠 / 仅核显"
                                    })
                                    .text_size(11)
                                    .font_weight(FontWeight(600))
                                    .text_color(m.fg);
                                });
                        });

                    ui.grid_cols(3).w_fill().gap(12).children(|ui| {
                        for (mode, title, desc, icon) in [
                            (
                                GpuMode::Hybrid,
                                "混合输出",
                                "日常核显显示，游戏自动调用独显，兼顾性能与续航",
                                IconName::Layers,
                            ),
                            (
                                GpuMode::Discrete,
                                "独显直连",
                                "独显直接驱动内屏，最低延迟与满血帧率",
                                IconName::Zap,
                            ),
                            (
                                GpuMode::Integrated,
                                "仅核显模式",
                                "关闭独立显卡，最低整机功耗，移动极致续航",
                                IconName::Battery,
                            ),
                        ] {
                            let active = st.gpu_mode == mode;
                            if selector_card(ui, m, icon, title, desc, active) {
                                self.backend.send(BackendCmd::SetGpuMode(mode));
                            }
                        }
                    });
                });

            // Card 2: Battery Health & Power Management
            ui.column()
                .w_fill()
                .p(20)
                .gap(14)
                .rounded(22)
                .bg(m.surface)
                .border(1, m.border)
                .children(|ui| {
                    let (pwr_txt, _) = self.power_info();
                    ui.column().gap(2).children(|ui| {
                        ui.text("电池养护与电源管理")
                            .text_size(15.5)
                            .font_weight(FontWeight(700))
                            .text_color(m.fg);
                        ui.text(format_args!(
                            "当前电量 {}% · {pwr_txt}",
                            st.power_state.battery_percent
                        ))
                        .text_size(11.5)
                        .text_color(m.fg_muted);
                    });

                    ui.grid_cols(3).w_fill().gap(12).children(|ui| {
                        for (bm, title, desc, icon) in [
                            (
                                BatteryHealthMode::Standard,
                                "标准充满 (100%)",
                                "充满至 100%，适合经常携带外出",
                                IconName::Battery,
                            ),
                            (
                                BatteryHealthMode::Balanced,
                                "均衡养护",
                                "智能调节充放电区间，平衡续航与寿命",
                                IconName::Shield,
                            ),
                            (
                                BatteryHealthMode::LongLife,
                                "长寿命模式",
                                "长期插电办公/游戏推荐，延缓电池老化",
                                IconName::ShieldCheck,
                            ),
                        ] {
                            let active = st.battery_health == bm;
                            if selector_card(ui, m, icon, title, desc, active) {
                                self.backend.send(BackendCmd::SetBatteryHealth(bm));
                            }
                        }
                    });

                    ui.add(HairlineH { color: m.border });
                    let mut usb_chg = st.usb_charging;
                    if quick_toggle_row(
                        ui,
                        m,
                        "关机 USB 对外充电",
                        "关机后继续为外设充电",
                        &mut usb_chg,
                    ) {
                        self.backend.send(BackendCmd::SetUsbCharging(usb_chg));
                    }
                    ui.add(HairlineH { color: m.border });
                    let mut auto_on = st.auto_power_on;
                    if quick_toggle_row(
                        ui,
                        m,
                        "通电 / 开盖自动开机",
                        "接入电源适配器或掀开屏幕时自动启动系统",
                        &mut auto_on,
                    ) {
                        self.backend.send(BackendCmd::SetAutoPowerOn(auto_on));
                    }
                    ui.add(HairlineH { color: m.border });
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .gap(10)
                        .children(|ui| {
                            ui.column().gap(1).children(|ui| {
                                ui.text("关机查看电量保持")
                                    .text_size(13)
                                    .font_weight(FontWeight(500))
                                    .text_color(m.fg);
                                ui.text("超时后 EC 进入深度休眠")
                                    .text_size(11)
                                    .text_color(m.fg_muted);
                            });
                            ui.row().gap(6).items_center().children(|ui| {
                                if self.draft_ec_sleep.enabled {
                                    for days in [1u8, 3, 7, 14, 30, 60] {
                                        let active = self.draft_ec_sleep.days == days;
                                        let (_, r) = ui
                                            .row()
                                            .px(8)
                                            .py(4)
                                            .rounded(8)
                                            .bg(if active { m.ink } else { m.surface_low })
                                            .children_with_response(|ui| {
                                                ui.text(format_args!("{days}天"))
                                                    .text_size(11)
                                                    .text_color(if active {
                                                        m.ink_on_ink
                                                    } else {
                                                        m.fg_muted
                                                    });
                                            });
                                        if r.clicked() && !active {
                                            self.draft_ec_sleep.days = days;
                                            self.backend
                                                .send(BackendCmd::SetEcSleep(self.draft_ec_sleep));
                                        }
                                    }
                                }
                                if ui.switch(&mut self.draft_ec_sleep.enabled, "").changed() {
                                    self.backend
                                        .send(BackendCmd::SetEcSleep(self.draft_ec_sleep));
                                }
                            });
                        });
                });

            // Card 3: Hardware Toggles
            ui.column()
                .w_fill()
                .p(20)
                .gap(12)
                .rounded(22)
                .bg(m.surface)
                .border(1, m.border)
                .children(|ui| {
                    ui.text("键盘与外设快捷开关")
                        .text_size(15.5)
                        .font_weight(FontWeight(700))
                        .text_color(m.fg);
                    let mut win_lock = st.light_state.win_key_locked;
                    if quick_toggle_row(
                        ui,
                        m,
                        "Win 键硬件锁",
                        "禁用 Windows 键，防止游戏中误切回桌面",
                        &mut win_lock,
                    ) {
                        self.backend.send(BackendCmd::SetWinLock(win_lock));
                    }
                    ui.add(HairlineH { color: m.border });
                    let mut fn_lock = st.light_state.fn_key_locked;
                    if quick_toggle_row(
                        ui,
                        m,
                        "Fn 键硬件锁",
                        "锁定顶部 F1–F12 功能键模式",
                        &mut fn_lock,
                    ) {
                        self.backend.send(BackendCmd::SetFnLock(fn_lock));
                    }
                    ui.add(HairlineH { color: m.border });
                    let mut numlock = self.toggles.numlock == 1;
                    if quick_toggle_row(
                        ui,
                        m,
                        "数字键盘锁定（NumLock）",
                        "快速切换右侧数字小键盘输入状态",
                        &mut numlock,
                    ) {
                        self.backend.send(BackendCmd::SetNumLock(numlock));
                    }
                    if self.toggles.touchpad >= 0 {
                        ui.add(HairlineH { color: m.border });
                        let mut tp = self.toggles.touchpad == 1;
                        if quick_toggle_row(ui, m, "触摸板开关", "启用或禁用精确式触摸板", &mut tp)
                        {
                            self.backend.send(BackendCmd::SetTouchpad(tp));
                        }
                    }
                    if self.toggles.bluetooth >= 0 {
                        ui.add(HairlineH { color: m.border });
                        let mut bt = self.toggles.bluetooth == 1;
                        if quick_toggle_row(
                            ui,
                            m,
                            "蓝牙开关",
                            "通过系统原生无线电接口开关本机蓝牙模块",
                            &mut bt,
                        ) {
                            self.backend.send(BackendCmd::SetBluetooth(bt));
                        }
                    }
                    if self.toggles.camera >= 0 {
                        ui.add(HairlineH { color: m.border });
                        let mut cam = self.toggles.camera == 1;
                        if quick_toggle_row(
                            ui,
                            m,
                            "网络摄像头",
                            "启用或禁用本机摄像头硬件",
                            &mut cam,
                        ) {
                            self.backend.send(BackendCmd::SetCamera(cam));
                        }
                    }
                });
        }

        // Card 4: Appearance (strictly monochrome — zero color swatches)
        let mut retheme = false;
        ui.column()
            .w_fill()
            .p(20)
            .gap(12)
            .rounded(22)
            .bg(m.surface)
            .border(1, m.border)
            .children(|ui| {
                ui.text("外观与关于")
                    .text_size(15.5)
                    .font_weight(FontWeight(700))
                    .text_color(m.fg);
                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("明暗模式").w(72).text_sm().text_color(m.fg_muted);
                    if ui.select(&mut self.appearance, &APPEARANCES).changed() {
                        ui.set_appearance(self.appearance);
                    }
                });
                retheme |= ui.switch(&mut self.compact, "紧凑布局").changed();
                ui.add(HairlineH { color: m.border });
                ui.text(format_args!(
                    "X-Ptera v{APP_VERSION} · 纯 Rust CPU 软渲染控制中心"
                ))
                .text_size(11.5)
                .text_color(m.fg_subtle);
            });
        if retheme {
            let (light, dark) = self.build_themes();
            ui.set_themes(light, dark);
        }
    }
}

impl App for XpteraApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain_backend_events();
        let m = self.mono(ui);

        ui.row().fill().gap(0).bg(m.bg).children(|ui| {
            self.render_sidebar(ui, m);

            ui.column().w_fill().h_fill().gap(0).children(|ui| {
                self.render_title_bar(ui, m);

                ui.scroll()
                    .w_fill()
                    .h_fill()
                    .px(22)
                    .pt(2)
                    .pb(18)
                    .gap(14)
                    .children(|ui| {
                        if let Some((msg, is_err)) = self.toast_msg.take() {
                            if is_err {
                                ui.toast(msg).tone(Tone::Danger);
                            } else {
                                ui.toast(msg).tone(Tone::Neutral);
                            }
                        }

                        if self.page != Page::Home {
                            let title = match self.page {
                                Page::Home => "主页总览",
                                Page::Tuning => "性能调校",
                                Page::Lighting => "键盘灯效",
                                Page::Display => "显示色彩",
                                Page::System => "设备系统",
                            };
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(title)
                                        .text_size(20)
                                        .font_weight(FontWeight(700))
                                        .text_color(m.fg);
                                    if ui
                                        .button("刷新")
                                        .icon(IconName::Refresh)
                                        .outline()
                                        .small()
                                        .clicked()
                                    {
                                        self.draft_dirty_init = false;
                                        self.backend.send(BackendCmd::RefreshStatus);
                                    }
                                });
                        }

                        if let Some(err) = self.error_banner.clone() {
                            ui.row()
                                .w_fill()
                                .px(14)
                                .py(10)
                                .gap(8)
                                .items_center()
                                .rounded(12)
                                .bg(m.pill_bg)
                                .children(|ui| {
                                    ui.icon(IconName::Alert).size(15).text_color(m.fg);
                                    ui.text(err).text_size(12).text_color(m.fg);
                                });
                        }

                        match self.page {
                            Page::Home => self.render_home(ui, m),
                            Page::Tuning => self.render_tuning(ui, m),
                            Page::Lighting => self.render_lighting(ui, m),
                            Page::Display => self.render_display(ui, m),
                            Page::System => self.render_system(ui, m),
                        }
                    });
            });
        });
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        if self.tray.is_some() {
            self.backend.set_polling_enabled(false);
        }
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        let waker = app.waker();
        self.backend.set_waker(waker.clone());
        if let Some(inst) = self.instance.as_ref() {
            inst.wake_with(waker.clone());
        }

        if let Some(inst) = self.instance.as_ref() {
            let activated = inst.activations().into_iter().next().is_some();
            if activated {
                self.show_main_window(app);
            }
        }

        if !self.tray_tried {
            self.tray_tried = true;
            match Tray::new(APP_ID, &tray_icon::app_bitmap()) {
                Ok(tray) => {
                    tray.wake_with(waker);
                    self.tray = Some(tray);
                    self.sync_tray();
                }
                Err(_) if self.start_in_tray => {
                    self.show_main_window(app);
                }
                Err(_) => {}
            }
        }

        self.drain_backend_events();
        self.sync_tray();

        let events: Vec<_> = self.tray.iter().flat_map(Tray::events).collect();
        for ev in events {
            match ev {
                TrayEvent::Clicked => self.show_main_window(app),
                TrayEvent::Menu(id) => match id.as_str() {
                    "show" => self.show_main_window(app),
                    "quiet" => {
                        let ac = self
                            .status
                            .as_ref()
                            .is_some_and(|s| s.power_state.ac_online);
                        self.backend.send(BackendCmd::SetMode(if ac {
                            PerformanceMode::Quiet
                        } else {
                            PerformanceMode::QuietBattery
                        }));
                    }
                    "balanced" => {
                        let ac = self
                            .status
                            .as_ref()
                            .is_some_and(|s| s.power_state.ac_online);
                        self.backend.send(BackendCmd::SetMode(if ac {
                            PerformanceMode::Balanced
                        } else {
                            PerformanceMode::BalancedBattery
                        }));
                    }
                    "performance" => {
                        self.backend
                            .send(BackendCmd::SetMode(PerformanceMode::Performance));
                    }
                    "custom" => {
                        self.backend
                            .send(BackendCmd::SetMode(PerformanceMode::Custom));
                    }
                    "quick_cool" => {
                        let cur = self.status.as_ref().is_some_and(|s| s.quick_cool);
                        self.backend.send(BackendCmd::SetQuickCool(!cur));
                    }
                    "fn_lock" => {
                        let cur = self
                            .status
                            .as_ref()
                            .is_some_and(|s| s.light_state.fn_key_locked);
                        self.backend.send(BackendCmd::SetFnLock(!cur));
                    }
                    "quit" => app.quit(),
                    _ => {}
                },
                _ => {}
            }
        }

        if self.tray.is_none() && !app.windows().contains(&Window::MAIN) && !self.start_in_tray {
            app.quit();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn gauge_card(
    ui: &mut Ui<'_>,
    m: Mono,
    icon: IconName,
    title: &str,
    right_text: Option<&str>,
    value: f32,
    max_value: f32,
    main_text: &str,
    unit_text: &str,
    sub_text: &str,
    pill_text: &str,
    ring_color: Color,
) {
    ui.column()
        .w_fill()
        .p(15)
        .gap(10)
        .items_center()
        .rounded(20)
        .bg(m.surface)
        .border(1, m.border)
        .children(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.row()
                            .size(26, 26)
                            .center()
                            .rounded(8)
                            .bg(m.pill_bg)
                            .children(|ui| {
                                ui.icon(icon).size(14).text_color(m.fg_muted);
                            });
                        ui.text(title)
                            .text_size(12.5)
                            .font_weight(FontWeight(600))
                            .text_color(m.fg);
                    });
                    if let Some(rt) = right_text {
                        ui.text(rt)
                            .text_size(11)
                            .font_weight(FontWeight(600))
                            .tabular_nums(true)
                            .text_color(m.fg_muted);
                    }
                });

            ui.add(RingGauge {
                size: 118.0,
                value,
                max_value,
                main_text: main_text.into(),
                unit_text: unit_text.into(),
                sub_text: sub_text.into(),
                ring_color,
                track_color: m.track,
            });

            ui.row()
                .px(10)
                .py(3)
                .rounded(10)
                .bg(m.pill_bg)
                .children(|ui| {
                    ui.text(pill_text)
                        .text_size(10.5)
                        .font_weight(FontWeight(500))
                        .tabular_nums(true)
                        .text_color(m.fg_muted);
                });
        });
}

fn quick_toggle_row(ui: &mut Ui<'_>, m: Mono, title: &str, sub: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.row()
        .w_fill()
        .justify_between()
        .items_center()
        .gap(10)
        .children(|ui| {
            ui.column().gap(1).children(|ui| {
                ui.text(title)
                    .text_size(12.5)
                    .font_weight(FontWeight(600))
                    .text_color(m.fg);
                ui.text(sub).text_size(11).text_color(m.fg_muted);
            });
            changed = ui.switch(value, "").changed();
        });
    changed
}

fn selector_card(
    ui: &mut Ui<'_>,
    m: Mono,
    icon: IconName,
    title: &str,
    desc: &str,
    active: bool,
) -> bool {
    let (_, r) = ui
        .column()
        .w_fill()
        .p(14)
        .gap(6)
        .rounded(16)
        .bg(if active {
            m.surface_high
        } else {
            m.surface_low
        })
        .border(
            if active { 1.5 } else { 1.0 },
            if active { m.ink } else { m.border },
        )
        .hover(|s| if active { s } else { s.bg(m.surface_high) })
        .children_with_response(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui.icon(icon)
                            .size(16)
                            .text_color(if active { m.fg } else { m.fg_muted });
                        ui.text(title)
                            .text_size(13)
                            .font_weight(FontWeight(700))
                            .text_color(m.fg);
                    });
                    if active {
                        ui.text("当前")
                            .text_size(10.5)
                            .font_weight(FontWeight(700))
                            .text_color(m.fg);
                    }
                });
            ui.text(desc).text_size(11).text_color(m.fg_muted);
        });
    r.clicked() && !active
}

fn slider_row(
    ui: &mut Ui<'_>,
    m: Mono,
    label: &str,
    value: &mut u8,
    range: std::ops::RangeInclusive<u8>,
    unit: &str,
) {
    ui.row().w_fill().gap(12).items_center().children(|ui| {
        ui.text(label).w(104).text_sm().text_color(m.fg_muted);
        ui.slider(value, range).w_fill();
        ui.row().w(58).justify_end().children(|ui| {
            ui.text(format_args!("{value} {unit}"))
                .text_size(12)
                .font_weight(FontWeight(600))
                .tabular_nums(true)
                .text_color(m.fg);
        });
    });
}

fn gpu_mode_cn(m: GpuMode) -> &'static str {
    match m {
        GpuMode::Hybrid => "混合输出",
        GpuMode::Discrete => "独显直连",
        GpuMode::Integrated => "仅核显",
    }
}

fn battery_health_cn(b: BatteryHealthMode) -> &'static str {
    match b {
        BatteryHealthMode::Standard => "标准充满",
        BatteryHealthMode::Balanced => "均衡养护",
        BatteryHealthMode::LongLife => "长寿命保护",
    }
}

fn mode_cn_name(mode: PerformanceMode) -> &'static str {
    match mode {
        PerformanceMode::Quiet | PerformanceMode::QuietBattery => "静音模式",
        PerformanceMode::Balanced | PerformanceMode::BalancedBattery => "均衡模式",
        PerformanceMode::Performance => "狂暴模式",
        PerformanceMode::Custom => "自定义模式",
    }
}

fn main_window_options((light, dark): (Theme, Theme)) -> Options {
    Options::new("X-Ptera")
        .app_id(APP_ID)
        .size(1140, 760)
        .min_size(940, 640)
        .decorations(false)
        .icon(tray_icon::app_bitmap())
        .themes(light, dark)
}

fn main() -> Result<(), cpui::Error> {
    let args: Vec<String> = std::env::args().collect();
    let start_in_tray = args.iter().any(|a| a == "--tray");

    let instance = match SingleInstance::acquire(APP_ID) {
        Ok(Acquired::Held(inst)) => Some(inst),
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(_) => None,
    };

    let app = XpteraApp::new(instance, start_in_tray);
    let options = main_window_options(app.build_themes());
    if start_in_tray {
        cpui::run_in_background(options, app)
    } else {
        cpui::run(options, app)
    }
}
