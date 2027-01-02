#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend_worker;
mod display;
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
    PerformanceMode, PowerLimits, SystemStatus, TelemetrySnapshot,
};

use backend_worker::{BackendCmd, BackendEvent, BackendHandle};
use widgets::{
    BrandLogo, ColorSwatch, FanCurveEditor, HairlineH, HairlineV, KeyboardPreview, RingGauge,
    SlimBar, StatusDot, TelemetryChart, rgb,
};

const APP_ID: &str = "io.xptera.control-center";
const APP_VERSION: &str = env!("XPTERA_VERSION");
const HISTORY_LEN: usize = 60;

/// Restrained, harmonious Apple/Google-inspired accent choices.
const ACCENTS: [(u32, &str); 6] = [
    (0x007aff, "系统蓝"),
    (0x0f766e, "深青"),
    (0x5856d6, "靛蓝"),
    (0x059669, "松绿"),
    (0xea580c, "暖橙"),
    (0xe11d48, "绯红"),
];

const RGB_PRESETS: [u32; 8] = [
    0x007aff, 0x0d9488, 0x5856d6, 0xec4899, 0xef4444, 0xf97316, 0xeab308, 0xffffff,
];

const APPEARANCES: [(Appearance, &str); 3] = [
    (Appearance::System, "跟随系统"),
    (Appearance::Light, "浅色"),
    (Appearance::Dark, "深色"),
];

const BASES: [(BaseColor, &str); 4] = [
    (BaseColor::Neutral, "中性"),
    (BaseColor::Slate, "冷灰"),
    (BaseColor::Zinc, "锌灰"),
    (BaseColor::Stone, "暖灰"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Tuning,
    Lighting,
    Display,
    System,
}

/// Apple HIG / Material 3 tonal surface tokens — grouping via luminance & whitespace, not borders.
#[derive(Clone, Copy)]
struct Palette {
    canvas_bg: Color,
    sidebar_bg: Color,
    card_bg: Color,
    seg_track: Color,
    seg_thumb: Color,
    hairline: Color,
    track: Color,
    accent: Color,
    secondary_chart: Color,
    fg: Color,
    secondary_fg: Color,
    tertiary_fg: Color,
    danger: Color,
    hover_wash: Color,
    is_dark: bool,
}

struct XpteraApp {
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    tray_tried: bool,
    start_in_tray: bool,
    window_visible: bool,
    last_tray_mode: Option<PerformanceMode>,
    last_tray_fn_lock: Option<bool>,
    last_tray_quick_cool: Option<bool>,

    backend: BackendHandle,
    page: Page,
    status: Option<SystemStatus>,
    latest_telemetry: Option<TelemetrySnapshot>,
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

    // Theme settings
    appearance: Appearance,
    base_color: BaseColor,
    accent_idx: usize,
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
            window_visible: !start_in_tray,
            last_tray_mode: None,
            last_tray_fn_lock: None,
            last_tray_quick_cool: None,
            backend,
            page: Page::Overview,
            status: None,
            latest_telemetry: None,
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
            draft_light_color: Color::hex(0x007aff),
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
            base_color: BaseColor::Neutral,
            accent_idx: 0,
            compact: false,
        }
    }

    fn build_themes(&self) -> (Theme, Theme) {
        let accent = Color::hex(ACCENTS[self.accent_idx].0);
        let tune = |base: Theme| {
            let t = base
                .with_base_color(self.base_color)
                .with_accent(accent)
                .with_radius(10.0);
            if self.compact { t.compact() } else { t }
        };
        (tune(Theme::light()), tune(Theme::dark()))
    }

    fn palette(&self, ui: &Ui<'_>) -> Palette {
        let t = ui.theme();
        let accent = Color::hex(ACCENTS[self.accent_idx].0);
        let is_dark = t.background.r + t.background.g + t.background.b < 1.2;

        if is_dark {
            // macOS Sequoia / M3 Dark tonal surfaces
            Palette {
                canvas_bg: Color::hex(0x16171a).mix(accent, 0.015),
                sidebar_bg: Color::hex(0x1c1e22).mix(accent, 0.02),
                card_bg: Color::hex(0x212328).mix(accent, 0.012),
                seg_track: Color::hex(0x2b2e35),
                seg_thumb: Color::hex(0x3a3e47),
                hairline: Color::hex(0xffffff).alpha(0.08),
                track: Color::hex(0xffffff).alpha(0.11),
                accent,
                secondary_chart: Color::hex(0x8e95a2),
                fg: Color::hex(0xf2f3f5),
                secondary_fg: Color::hex(0xa1a7b3),
                tertiary_fg: Color::hex(0x6d7380),
                danger: Color::hex(0xff5a5f),
                hover_wash: Color::hex(0xffffff).alpha(0.06),
                is_dark: true,
            }
        } else {
            // Apple System Grouped Background (#F2F2F7) + pure crisp cards, zero border soup
            Palette {
                canvas_bg: Color::hex(0xf3f4f6).mix(accent, 0.018),
                sidebar_bg: Color::hex(0xeaecef).mix(accent, 0.026),
                card_bg: Color::hex(0xffffff),
                seg_track: Color::hex(0x1f2937).alpha(0.055),
                seg_thumb: Color::hex(0xffffff),
                hairline: Color::hex(0x000000).alpha(0.065),
                track: Color::hex(0x000000).alpha(0.07),
                accent,
                secondary_chart: Color::hex(0x64748b),
                fg: Color::hex(0x111318),
                secondary_fg: Color::hex(0x5b6270),
                tertiary_fg: Color::hex(0x8b929e),
                danger: Color::hex(0xe5484d),
                hover_wash: Color::hex(0x000000).alpha(0.045),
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
                        st.gpu_telemetry = t.gpu_telemetry.clone();
                    }
                    self.latest_telemetry = Some(t);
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
            .item(
                TrayItem::new("quiet", "静音模式")
                    .checked(matches!(mode, PerformanceMode::Quiet | PerformanceMode::QuietBattery)),
            )
            .item(TrayItem::new("balanced", "平衡模式").checked(matches!(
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
        self.window_visible = true;
        self.backend.set_polling_enabled(true);
        self.backend.send(BackendCmd::RefreshStatus);
    }

    fn power_source_info(&self) -> (&'static str, IconName) {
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

    /// macOS System Settings-style calm sidebar with soft full-pill selection.
    fn render_sidebar(&mut self, ui: &mut Ui<'_>, p: Palette) {
        ui.column()
            .w(212)
            .h_fill()
            .bg(p.sidebar_bg)
            .border_r(1, p.hairline)
            .px(12)
            .py(18)
            .gap(2)
            .children(|ui| {
                // Clean Apple-style app identity header
                ui.row()
                    .w_fill()
                    .gap(10)
                    .px(8)
                    .py(6)
                    .items_center()
                    .children(|ui| {
                        ui.add(BrandLogo {
                            size: 30.0,
                            accent: p.accent,
                        });
                        ui.column().gap(0).children(|ui| {
                            ui.text("X-Ptera")
                                .text_size(14.5)
                                .font_weight(FontWeight(600))
                                .text_color(p.fg);
                            ui.text(format_args!("版本 {APP_VERSION}"))
                                .text_size(11)
                                .text_color(p.tertiary_fg);
                        });
                    });

                ui.row().h(16);

                let items: [(Page, IconName, &str); 5] = [
                    (Page::Overview, IconName::Home, "状态总览"),
                    (Page::Tuning, IconName::Cpu, "性能调校"),
                    (Page::Lighting, IconName::Keyboard, "键盘灯效"),
                    (Page::Display, IconName::Monitor, "显示设置"),
                    (Page::System, IconName::Settings, "设备与系统"),
                ];

                for (target, icon, label) in items {
                    let active = self.page == target;
                    let pill_bg = if active {
                        p.accent.alpha(if p.is_dark { 0.22 } else { 0.12 })
                    } else {
                        Color::hex(0x000000).alpha(0.0)
                    };
                    let icon_color = if active { p.accent } else { p.secondary_fg };
                    let text_color = if active { p.accent } else { p.fg.alpha(0.86) };

                    let (_, resp) = ui
                        .row()
                        .w_fill()
                        .h(34)
                        .px(10)
                        .gap(10)
                        .items_center()
                        .rounded(8)
                        .bg(pill_bg)
                        .hover(|s| {
                            if active {
                                s
                            } else {
                                s.bg(p.hover_wash)
                            }
                        })
                        .children_with_response(|ui| {
                            ui.icon(icon).size(16).text_color(icon_color);
                            ui.text(label)
                                .text_size(13)
                                .text_color(text_color)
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

                // Borderless quiet power readout directly in the sidebar footer
                let (pwr_txt, pwr_icon) = self.power_source_info();
                let bat_pct = self
                    .status
                    .as_ref()
                    .map(|s| s.power_state.battery_percent)
                    .unwrap_or(0);
                ui.column().w_fill().px(8).py(8).gap(7).children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.row().gap(6).items_center().children(|ui| {
                                ui.icon(pwr_icon).size(13.5).text_color(p.secondary_fg);
                                ui.text(pwr_txt).text_size(12).text_color(p.secondary_fg);
                            });
                            ui.text(format_args!("{bat_pct}%"))
                                .text_size(12)
                                .tabular_nums(true)
                                .text_color(p.fg);
                        });
                    ui.add(SlimBar {
                        fraction: bat_pct as f32 / 100.0,
                        color: p.accent,
                        track: p.track,
                        height: 4.0,
                    });
                });

                ui.row().h(4);

                // Classic Apple segmented appearance control (no heavy outer border)
                ui.row()
                    .w_fill()
                    .p(2)
                    .gap(2)
                    .rounded(8)
                    .bg(p.seg_track)
                    .children(|ui| {
                        let modes = [
                            (Appearance::System, "自动"),
                            (Appearance::Light, "浅色"),
                            (Appearance::Dark, "深色"),
                        ];
                        for (mode, lbl) in modes {
                            let active = self.appearance == mode;
                            let (_, r) = ui
                                .row()
                                .w_fill()
                                .h(25)
                                .justify_center()
                                .items_center()
                                .rounded(6)
                                .bg(if active {
                                    p.seg_thumb
                                } else {
                                    Color::hex(0x000000).alpha(0.0)
                                })
                                .when(active && !p.is_dark, |c| c.shadow_sm())
                                .children_with_response(|ui| {
                                    ui.text(lbl)
                                        .text_size(11.5)
                                        .text_color(if active { p.fg } else { p.secondary_fg })
                                        .when(active, |t| t.font_weight(FontWeight(500)));
                                });
                            if r.clicked() && !active {
                                self.appearance = mode;
                                ui.set_appearance(mode);
                            }
                        }
                    });
            });
    }

    fn render_overview(&mut self, ui: &mut Ui<'_>, p: Palette) {
        let Some(st) = self.status.clone() else {
            ui.column()
                .w_fill()
                .p(28)
                .gap(6)
                .rounded(14)
                .bg(p.card_bg)
                .when(!p.is_dark, |c| c.shadow_sm())
                .children(|ui| {
                    ui.text("正在连接硬件服务")
                        .text_size(14.5)
                        .font_weight(FontWeight(600))
                        .text_color(p.fg);
                    ui.text("正在读取 EC 与传感器数据，请稍候。")
                        .text_size(12.5)
                        .text_color(p.secondary_fg);
                    if let Some(err) = &self.error_banner {
                        ui.text(err).text_color(p.danger);
                    }
                });
            return;
        };

        let ac_full = self.can_use_ac_only();
        let cpu_temp = st.thermal_state.cpu_temperature as f32;
        let gpu_temp = st.thermal_state.gpu_temperature as f32;
        let cpu_rpm = st.fan_state.cpu_rpm;
        let gpu_rpm = st.fan_state.gpu_rpm;
        let cpu_max = st.fan_state.cpu_max_rpm.max(4500) as f32;
        let gpu_max = st.fan_state.gpu_max_rpm.max(4500) as f32;

        // Harmonious dual-tone palette (zero rainbow clash)
        let cpu_color = if cpu_temp >= 88.0 {
            p.danger
        } else {
            p.accent
        };
        let gpu_color = p.secondary_chart;

        // 1. Unified Apple/M3 Performance Mode card with clean segmented control (NO nested border boxes)
        ui.column()
            .w_fill()
            .p(18)
            .gap(14)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("性能模式")
                                .text_size(14)
                                .font_weight(FontWeight(600))
                                .text_color(p.fg);
                            let sub = if ac_full {
                                "适配器供电 · 全部模式可用"
                            } else if st.power_state.ac_online {
                                "USB供电 · 狂暴与自定义需适配器供电"
                            } else {
                                "电池供电 · 可切换静音或平衡"
                            };
                            ui.text(sub).text_size(11.5).text_color(p.secondary_fg);
                        });

                        // Clean Apple-style capsule switch for Quick Cool
                        let qc_on = st.quick_cool;
                        let (_, qc_resp) = ui
                            .row()
                            .px(12)
                            .py(6)
                            .gap(6)
                            .items_center()
                            .rounded(99)
                            .bg(if qc_on { p.accent } else { p.seg_track })
                            .hover(|s| {
                                if qc_on {
                                    s
                                } else {
                                    s.bg(p.hover_wash)
                                }
                            })
                            .children_with_response(|ui| {
                                ui.icon(IconName::Snowflake).size(13.5).text_color(if qc_on {
                                    Color::hex(0xffffff)
                                } else {
                                    p.secondary_fg
                                });
                                ui.text("一键强冷")
                                    .text_size(12)
                                    .text_color(if qc_on {
                                        Color::hex(0xffffff)
                                    } else {
                                        p.fg
                                    })
                                    .when(qc_on, |t| t.font_weight(FontWeight(500)));
                            });
                        if qc_resp.clicked() {
                            self.backend.send(BackendCmd::SetQuickCool(!qc_on));
                        }
                    });

                // Calm unified segmented control (one elevated white pill on muted track)
                let cur_slot = match st.performance_mode {
                    PerformanceMode::Quiet | PerformanceMode::QuietBattery => 0usize,
                    PerformanceMode::Balanced | PerformanceMode::BalancedBattery => 1,
                    PerformanceMode::Performance => 2,
                    PerformanceMode::Custom => 3,
                };
                let modes: [(usize, &str, IconName, bool); 4] = [
                    (0, "静音", IconName::Leaf, false),
                    (1, "平衡", IconName::Zap, false),
                    (2, "狂暴", IconName::Flame, true),
                    (3, "自定义", IconName::Settings, true),
                ];

                ui.row()
                    .w_fill()
                    .p(3)
                    .gap(3)
                    .rounded(10)
                    .bg(p.seg_track)
                    .children(|ui| {
                        for (slot, name, icon, ac_only) in modes {
                            let active = cur_slot == slot;
                            let locked = ac_only && !ac_full;
                            let text_col = if locked {
                                p.tertiary_fg
                            } else if active {
                                p.fg
                            } else {
                                p.secondary_fg
                            };
                            let icon_col = if locked {
                                p.tertiary_fg
                            } else if active {
                                p.accent
                            } else {
                                p.secondary_fg
                            };

                            let (_, resp) = ui
                                .row()
                                .w_fill()
                                .h(34)
                                .gap(6)
                                .justify_center()
                                .items_center()
                                .rounded(7.5)
                                .bg(if active {
                                    p.seg_thumb
                                } else {
                                    Color::hex(0x000000).alpha(0.0)
                                })
                                .when(active && !p.is_dark, |c| c.shadow_sm())
                                .hover(|s| {
                                    if active || locked {
                                        s
                                    } else {
                                        s.bg(p.hover_wash)
                                    }
                                })
                                .children_with_response(|ui| {
                                    ui.icon(icon).size(14.5).text_color(icon_col);
                                    ui.text(name)
                                        .text_size(12.5)
                                        .text_color(text_col)
                                        .when(active, |t| t.font_weight(FontWeight(600)));
                                });

                            if resp.clicked() && !active {
                                if locked {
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

        // 2. Clean 2-column CPU & GPU telemetry cards (open breathing layout, zero nested boxes)
        ui.grid_cols(2).w_fill().gap(14).children(|ui| {
            telemetry_card(
                ui,
                p,
                "CPU",
                cpu_temp,
                105.0,
                &format!("占用 {}%", st.cpu_telemetry.utilization_percent),
                cpu_color,
                &if st.cpu_telemetry.power_available {
                    format!("{:.1} W", st.cpu_telemetry.power_watts)
                } else {
                    "--".into()
                },
                &format!("{} MHz", st.cpu_telemetry.clock_mhz),
                cpu_rpm,
                cpu_max,
            );

            let gpu_on = st.gpu_telemetry.available;
            telemetry_card(
                ui,
                p,
                "GPU",
                gpu_temp,
                95.0,
                &if gpu_on {
                    format!("占用 {}%", st.gpu_telemetry.utilization_percent)
                } else {
                    "已休眠".into()
                },
                gpu_color,
                &if gpu_on {
                    format!("{:.1} W", st.gpu_telemetry.power_watts)
                } else {
                    "休眠".into()
                },
                &if gpu_on {
                    format!("{} MHz", st.gpu_telemetry.graphics_clock_mhz)
                } else {
                    "--".into()
                },
                gpu_rpm,
                gpu_max,
            );
        });

        // 3. Temperature Trend Chart card
        ui.column()
            .w_fill()
            .p(18)
            .gap(12)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text("温度趋势")
                            .text_size(14)
                            .font_weight(FontWeight(600))
                            .text_color(p.fg);
                        ui.row().gap(14).items_center().children(|ui| {
                            ui.row().gap(5).items_center().children(|ui| {
                                ui.add(StatusDot {
                                    color: cpu_color,
                                    size: 7.0,
                                });
                                ui.text(format_args!("CPU {cpu_temp:.0}°C"))
                                    .text_size(11.5)
                                    .tabular_nums(true)
                                    .text_color(p.secondary_fg);
                            });
                            ui.row().gap(5).items_center().children(|ui| {
                                ui.add(StatusDot {
                                    color: gpu_color,
                                    size: 7.0,
                                });
                                ui.text(format_args!("GPU {gpu_temp:.0}°C"))
                                    .text_size(11.5)
                                    .tabular_nums(true)
                                    .text_color(p.secondary_fg);
                            });
                        });
                    });
                let cpu_vec: Vec<f32> = self.cpu_temp_hist.iter().copied().collect();
                let gpu_vec: Vec<f32> = self.gpu_temp_hist.iter().copied().collect();
                ui.add(TelemetryChart {
                    cpu: &cpu_vec,
                    gpu: &gpu_vec,
                    max_samples: HISTORY_LEN,
                    max_y: 100.0,
                    unit: "°C",
                    cpu_color,
                    gpu_color,
                    grid_color: p.hairline,
                    dot_ring: p.card_bg,
                });
            });

        // 4. Unified Apple-style grouped device specification row (single card, hairline dividers)
        let cpu_name = st.machine_info.cpu_name.as_deref().unwrap_or("未知处理器");
        let ec_ver = st.machine_info.ec_version.as_deref().unwrap_or("--");
        ui.row()
            .w_fill()
            .px(18)
            .py(12)
            .gap(16)
            .items_center()
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text("处理器").text_size(11).text_color(p.tertiary_fg);
                    ui.text(cpu_name)
                        .text_size(12.5)
                        .font_weight(FontWeight(500))
                        .text_color(p.fg);
                });
                ui.add(HairlineV {
                    height: 28.0,
                    color: p.hairline,
                });
                ui.column().w(110).gap(2).children(|ui| {
                    ui.text("EC 固件").text_size(11).text_color(p.tertiary_fg);
                    ui.text(ec_ver)
                        .text_size(12.5)
                        .font_weight(FontWeight(500))
                        .tabular_nums(true)
                        .text_color(p.fg);
                });
                ui.add(HairlineV {
                    height: 28.0,
                    color: p.hairline,
                });
                ui.column().w(110).gap(2).children(|ui| {
                    ui.text("刷新率").text_size(11).text_color(p.tertiary_fg);
                    ui.text(format_args!("{} Hz", self.disp_hz))
                        .text_size(12.5)
                        .font_weight(FontWeight(500))
                        .tabular_nums(true)
                        .text_color(p.fg);
                });
            });
    }

    fn render_tuning(&mut self, ui: &mut Ui<'_>, p: Palette) {
        let Some(st) = self.status.clone() else {
            ui.column()
                .p(24)
                .rounded(14)
                .bg(p.card_bg)
                .children(|ui| {
                    ui.text("等待硬件状态加载...").text_color(p.secondary_fg);
                });
            return;
        };

        ui.column()
            .w_fill()
            .p(20)
            .gap(14)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("CPU 功耗墙")
                                .text_size(14)
                                .font_weight(FontWeight(600))
                                .text_color(p.fg);
                            ui.text("自定义模式下生效，需满足 SPL ≤ sPPT ≤ fPPT（25–200 W）")
                                .text_size(11.5)
                                .text_color(p.secondary_fg);
                        });
                        ui.row().gap(8).children(|ui| {
                            if ui.button("重置").outline().small().clicked() {
                                self.draft_limits = st.power_limits;
                            }
                            if ui.button("应用").primary().small().clicked() {
                                let mut l = self.draft_limits;
                                l.sppt = l.sppt.max(l.spl);
                                l.fppt = l.fppt.max(l.sppt);
                                self.draft_limits = l;
                                self.backend.send(BackendCmd::SetPowerLimits(l));
                            }
                        });
                    });

                slider_row(ui, p, "SPL 持续功耗", &mut self.draft_limits.spl, 25..=140, "W");
                slider_row(ui, p, "sPPT 短时功耗", &mut self.draft_limits.sppt, 25..=170, "W");
                slider_row(ui, p, "fPPT 峰值功耗", &mut self.draft_limits.fppt, 30..=200, "W");

                ui.add(HairlineH { color: p.hairline });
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
                                .text_color(p.accent);
                        }
                    });
                if self.draft_limits.tjmax_enabled {
                    slider_row(ui, p, "保护阈值", &mut self.draft_limits.tjmax, 86..=105, "°C");
                }
            });

        ui.column()
            .w_fill()
            .p(20)
            .gap(12)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text("风扇响应速度")
                            .text_size(14)
                            .font_weight(FontWeight(600))
                            .text_color(p.fg);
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
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("10 段风扇曲线")
                                .text_size(14)
                                .font_weight(FontWeight(600))
                                .text_color(p.fg);
                            ui.text("点击或拖动节点调整各温度档位转速百分比")
                                .text_size(11.5)
                                .text_color(p.secondary_fg);
                        });
                        ui.row().gap(8).items_center().children(|ui| {
                            let mut target = usize::from(self.curve_edit_gpu);
                            ui.segmented(&mut target).small().children(|g| {
                                g.item(0, "CPU");
                                g.item(1, "GPU");
                            });
                            self.curve_edit_gpu = target == 1;
                            if ui.button("应用曲线").primary().small().clicked() {
                                self.backend.send(BackendCmd::SetFanCurve(self.draft_curve));
                            }
                        });
                    });
                let color = if self.curve_edit_gpu {
                    p.secondary_chart
                } else {
                    p.accent
                };
                ui.add(FanCurveEditor {
                    curve: &mut self.draft_curve,
                    edit_gpu: self.curve_edit_gpu,
                    line_color: color,
                    grid_color: p.hairline,
                    dot_ring: p.card_bg,
                });
            });
    }

    fn render_lighting(&mut self, ui: &mut Ui<'_>, p: Palette) {
        let presets: Vec<Color> = RGB_PRESETS.iter().copied().map(Color::hex).collect();

        ui.column()
            .w_fill()
            .p(20)
            .gap(14)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text("键盘背光")
                            .text_size(14)
                            .font_weight(FontWeight(600))
                            .text_color(p.fg);
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.switch(&mut self.draft_light.enabled, "开启");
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

                ui.add(HairlineH { color: p.hairline });
                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("灯效模式").w(88).text_sm().text_color(p.secondary_fg);
                    ui.select(&mut self.draft_light.effect, &effect_opts);
                });

                slider_row(
                    ui,
                    p,
                    "背光亮度",
                    &mut self.draft_light.brightness_percent,
                    0..=100,
                    "%",
                );

                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("灯光颜色").w(88).text_sm().text_color(p.secondary_fg);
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

    fn render_display(&mut self, ui: &mut Ui<'_>, p: Palette) {
        let gpu_mode = self
            .status
            .as_ref()
            .map(|s| s.gpu_mode)
            .unwrap_or(GpuMode::Hybrid);

        ui.column()
            .w_fill()
            .p(20)
            .gap(14)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("屏幕刷新率")
                                .text_size(14)
                                .font_weight(FontWeight(600))
                                .text_color(p.fg);
                            let info = if self.disp_w > 0 {
                                format!(
                                    "{} × {} · 当前 {} Hz",
                                    self.disp_w, self.disp_h, self.disp_hz
                                )
                            } else {
                                "当前平台暂不支持直接读取刷新率".into()
                            };
                            ui.text(info).text_size(11.5).text_color(p.secondary_fg);
                        });
                        if ui
                            .button("刷新检测")
                            .icon(IconName::Refresh)
                            .outline()
                            .small()
                            .clicked()
                        {
                            let (w, h, hz, rates) = display::query_display_info();
                            self.disp_w = w;
                            self.disp_h = h;
                            self.disp_hz = hz;
                            self.disp_rates = rates;
                        }
                    });

                if !self.disp_rates.is_empty() {
                    ui.row()
                        .p(3)
                        .gap(3)
                        .rounded(10)
                        .bg(p.seg_track)
                        .children(|ui| {
                            for hz in self.disp_rates.clone() {
                                let active = hz == self.disp_hz;
                                let (_, r) = ui
                                    .row()
                                    .px(20)
                                    .h(32)
                                    .justify_center()
                                    .items_center()
                                    .rounded(7.5)
                                    .bg(if active {
                                        p.seg_thumb
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    })
                                    .when(active && !p.is_dark, |c| c.shadow_sm())
                                    .children_with_response(|ui| {
                                        ui.text(format_args!("{hz} Hz"))
                                            .text_size(12.5)
                                            .tabular_nums(true)
                                            .text_color(if active { p.fg } else { p.secondary_fg })
                                            .when(active, |t| t.font_weight(FontWeight(600)));
                                    });
                                if r.clicked() && !active {
                                    if display::set_refresh_rate(hz) {
                                        self.disp_hz = hz;
                                        self.toast_msg =
                                            Some((format!("刷新率已切换至 {hz} Hz"), false));
                                    } else {
                                        self.toast_msg =
                                            Some((format!("切换至 {hz} Hz 失败"), true));
                                    }
                                }
                            }
                        });
                }

                ui.add(HairlineH { color: p.hairline });
                ui.switch(
                    &mut self.auto_refresh,
                    "随供电状态自动切换刷新率（适配器供电高刷 / 电池供电 60Hz）",
                );
            });

        ui.column()
            .w_fill()
            .p(20)
            .gap(12)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.column().gap(2).children(|ui| {
                    ui.text("显卡输出模式")
                        .text_size(14)
                        .font_weight(FontWeight(600))
                        .text_color(p.fg);
                    ui.text("切换独显直连或核显模式后需重启系统生效。")
                        .text_size(11.5)
                        .text_color(p.secondary_fg);
                });
                let mut mode_idx = match gpu_mode {
                    GpuMode::Hybrid => 0usize,
                    GpuMode::Discrete => 1,
                    GpuMode::Integrated => 2,
                };
                let prev = mode_idx;
                ui.segmented(&mut mode_idx).w_fill().children(|g| {
                    g.item(0, "混合模式");
                    g.item(1, "独显直连");
                    g.item(2, "仅核显");
                });
                if mode_idx != prev {
                    let target = match mode_idx {
                        1 => GpuMode::Discrete,
                        2 => GpuMode::Integrated,
                        _ => GpuMode::Hybrid,
                    };
                    self.backend.send(BackendCmd::SetGpuMode(target));
                }
            });
    }

    fn render_system(&mut self, ui: &mut Ui<'_>, p: Palette) {
        if let Some(st) = self.status.clone() {
            // Apple Settings grouped inset list (hairline dividers between rows, zero nested borders)
            ui.column()
                .w_fill()
                .px(18)
                .py(8)
                .gap(0)
                .rounded(14)
                .bg(p.card_bg)
                .when(!p.is_dark, |c| c.shadow_sm())
                .children(|ui| {
                    let mut win_lock = st.light_state.win_key_locked;
                    if settings_row(ui, p, IconName::Lock, "禁用 Win 按键", "防止游戏时误触弹出开始菜单", &mut win_lock) {
                        self.backend.send(BackendCmd::SetWinLock(win_lock));
                    }
                    ui.add(HairlineH { color: p.hairline });
                    let mut fn_lock = st.light_state.fn_key_locked;
                    if settings_row(ui, p, IconName::Key, "Fn 功能键锁定", "反转 F1–F12 功能键与多媒体键默认行为", &mut fn_lock) {
                        self.backend.send(BackendCmd::SetFnLock(fn_lock));
                    }
                    ui.add(HairlineH { color: p.hairline });
                    let mut usb_chg = st.usb_charging;
                    if settings_row(ui, p, IconName::Usb, "关机 USB 充电", "关机后保持指定 USB 接口供电", &mut usb_chg) {
                        self.backend.send(BackendCmd::SetUsbCharging(usb_chg));
                    }
                    ui.add(HairlineH { color: p.hairline });
                    let mut auto_on = st.auto_power_on;
                    if settings_row(ui, p, IconName::Power, "通电自动开机", "接通适配器后自动唤醒启动", &mut auto_on) {
                        self.backend.send(BackendCmd::SetAutoPowerOn(auto_on));
                    }
                });

            ui.column()
                .w_fill()
                .p(20)
                .gap(12)
                .rounded(14)
                .bg(p.card_bg)
                .when(!p.is_dark, |c| c.shadow_sm())
                .children(|ui| {
                    ui.column().gap(2).children(|ui| {
                        ui.text("电池养护")
                            .text_size(14)
                            .font_weight(FontWeight(600))
                            .text_color(p.fg);
                        ui.text("限制充电上限可减缓长期插电时的电池老化。")
                            .text_size(11.5)
                            .text_color(p.secondary_fg);
                    });
                    let mut b_idx = match st.battery_health {
                        BatteryHealthMode::Standard => 0usize,
                        BatteryHealthMode::Balanced => 1,
                        BatteryHealthMode::LongLife => 2,
                    };
                    let prev = b_idx;
                    ui.segmented(&mut b_idx).w_fill().children(|g| {
                        g.item(0, "标准充满");
                        g.item(1, "均衡保养");
                        g.item(2, "长寿保护");
                    });
                    if b_idx != prev {
                        let target = match b_idx {
                            1 => BatteryHealthMode::Balanced,
                            2 => BatteryHealthMode::LongLife,
                            _ => BatteryHealthMode::Standard,
                        };
                        self.backend.send(BackendCmd::SetBatteryHealth(target));
                    }

                    ui.add(HairlineH { color: p.hairline });
                    let prev_sleep = self.draft_ec_sleep;
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.switch(&mut self.draft_ec_sleep.enabled, "长时间关机进入 EC 运输休眠");
                            if self.draft_ec_sleep.enabled {
                                ui.text(format_args!("{} 天", self.draft_ec_sleep.days))
                                    .text_size(12)
                                    .font_weight(FontWeight(600))
                                    .text_color(p.accent);
                            }
                        });
                    if self.draft_ec_sleep.enabled {
                        slider_row(ui, p, "触发天数", &mut self.draft_ec_sleep.days, 1..=60, "天");
                    }
                    if self.draft_ec_sleep != prev_sleep {
                        self.backend.send(BackendCmd::SetEcSleep(self.draft_ec_sleep));
                    }
                });
        }

        let mut retheme = false;
        ui.column()
            .w_fill()
            .p(20)
            .gap(12)
            .rounded(14)
            .bg(p.card_bg)
            .when(!p.is_dark, |c| c.shadow_sm())
            .children(|ui| {
                ui.text("外观与主题")
                    .text_size(14)
                    .font_weight(FontWeight(600))
                    .text_color(p.fg);
                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("外观").w(56).text_sm().text_color(p.secondary_fg);
                    if ui.select(&mut self.appearance, &APPEARANCES).changed() {
                        ui.set_appearance(self.appearance);
                    }
                });
                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("灰度").w(56).text_sm().text_color(p.secondary_fg);
                    retheme |= ui.select(&mut self.base_color, &BASES).changed();
                });
                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text("强调色").w(56).text_sm().text_color(p.secondary_fg);
                    ui.row().gap(6).children(|ui| {
                        for (i, (rgb_hex, _name)) in ACCENTS.into_iter().enumerate() {
                            if ui
                                .add(ColorSwatch {
                                    color: Color::hex(rgb_hex),
                                    selected: self.accent_idx == i,
                                })
                                .clicked()
                            {
                                self.accent_idx = i;
                                retheme = true;
                            }
                        }
                    });
                });
                retheme |= ui.switch(&mut self.compact, "紧凑布局").changed();
            });
        if retheme {
            let (light, dark) = self.build_themes();
            ui.set_themes(light, dark);
        }

        ui.column().w_fill().px(8).py(6).gap(2).children(|ui| {
            ui.text(format_args!("X-Ptera v{APP_VERSION}"))
                .text_size(12)
                .font_weight(FontWeight(500))
                .text_color(p.secondary_fg);
            ui.text("纯 Rust CPU 渲染控制中心，无 GPU 上下文常驻，后台驻留不唤醒独显。")
                .text_size(11.5)
                .text_color(p.tertiary_fg);
        });
    }
}

impl App for XpteraApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain_backend_events();
        let p = self.palette(ui);

        ui.row().fill().gap(0).bg(p.canvas_bg).children(|ui| {
            self.render_sidebar(ui, p);

            ui.scroll()
                .w_fill()
                .h_fill()
                .px(26)
                .py(18)
                .gap(13)
                .children(|ui| {
                    let (title, desc) = match self.page {
                        Page::Overview => ("状态总览", "实时温度、功耗与性能调度"),
                        Page::Tuning => ("性能调校", "功耗墙、风扇响应与自定义曲线"),
                        Page::Lighting => ("键盘灯效", "RGB 颜色、亮度与实时预览"),
                        Page::Display => ("显示设置", "刷新率切换与显卡输出模式"),
                        Page::System => ("设备与系统", "硬件开关、电池保养与外观设置"),
                    };

                    // Crisp two-line Apple/M3 page header
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.column().gap(2).children(|ui| {
                                ui.text(title)
                                    .text_size(22)
                                    .font_weight(FontWeight(600))
                                    .text_color(p.fg);
                                ui.text(desc).text_size(12.5).text_color(p.secondary_fg);
                            });
                            let (_, ref_resp) = ui
                                .row()
                                .px(11)
                                .py(6)
                                .gap(5)
                                .items_center()
                                .rounded(8)
                                .bg(p.card_bg)
                                .when(!p.is_dark, |c| c.shadow_sm())
                                .hover(|s| s.bg(p.hover_wash))
                                .children_with_response(|ui| {
                                    ui.icon(IconName::Refresh)
                                        .size(13.5)
                                        .text_color(p.secondary_fg);
                                    ui.text("刷新").text_size(12).text_color(p.fg);
                                });
                            if ref_resp.clicked() {
                                self.draft_dirty_init = false;
                                self.backend.send(BackendCmd::RefreshStatus);
                            }
                        });

                    if let Some((msg, is_err)) = self.toast_msg.take() {
                        if is_err {
                            ui.toast(msg).tone(Tone::Danger);
                        } else {
                            ui.toast(msg).tone(Tone::Success);
                        }
                    }

                    if let Some(err) = self.error_banner.clone() {
                        ui.row()
                            .w_fill()
                            .px(14)
                            .py(10)
                            .gap(8)
                            .items_center()
                            .rounded(10)
                            .bg(p.danger.alpha(0.10))
                            .children(|ui| {
                                ui.icon(IconName::Alert).size(15).text_color(p.danger);
                                ui.text(err).text_size(12).text_color(p.danger);
                            });
                    }

                    match self.page {
                        Page::Overview => self.render_overview(ui, p),
                        Page::Tuning => self.render_tuning(ui, p),
                        Page::Lighting => self.render_lighting(ui, p),
                        Page::Display => self.render_display(ui, p),
                        Page::System => self.render_system(ui, p),
                    }
                });
        });
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        if self.tray.is_some() {
            self.window_visible = false;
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
                        let ac = self.status.as_ref().is_some_and(|s| s.power_state.ac_online);
                        self.backend.send(BackendCmd::SetMode(if ac {
                            PerformanceMode::Quiet
                        } else {
                            PerformanceMode::QuietBattery
                        }));
                    }
                    "balanced" => {
                        let ac = self.status.as_ref().is_some_and(|s| s.power_state.ac_online);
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

/// Clean Apple/M3 telemetry card — open spacing, hairline dividers, zero box-soup.
#[allow(clippy::too_many_arguments)]
fn telemetry_card(
    ui: &mut Ui<'_>,
    p: Palette,
    label: &str,
    temp: f32,
    max_temp: f32,
    subtext: &str,
    color: Color,
    power_txt: &str,
    clock_txt: &str,
    fan_rpm: u16,
    fan_max: f32,
) {
    ui.column()
        .w_fill()
        .p(18)
        .gap(12)
        .rounded(14)
        .bg(p.card_bg)
        .when(!p.is_dark, |c| c.shadow_sm())
        .children(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui.add(StatusDot { color, size: 7.5 });
                        ui.text(label)
                            .text_size(13.5)
                            .font_weight(FontWeight(600))
                            .text_color(p.fg);
                    });
                    ui.text(power_txt)
                        .text_size(12.5)
                        .font_weight(FontWeight(500))
                        .tabular_nums(true)
                        .text_color(color);
                });

            ui.row().w_fill().gap(18).items_center().children(|ui| {
                ui.add(RingGauge {
                    size: 108.0,
                    value: temp,
                    max_value: max_temp,
                    label: format!("{temp:.0}"),
                    unit: "°".into(),
                    subtext: subtext.into(),
                    color,
                    track: p.track,
                });

                ui.column().w_fill().gap(10).children(|ui| {
                    metric_line(ui, p, "频率", clock_txt);
                    ui.add(HairlineH { color: p.hairline });
                    metric_line(ui, p, "风扇", &format!("{fan_rpm} RPM"));
                    ui.add(SlimBar {
                        fraction: (fan_rpm as f32 / fan_max).clamp(0.0, 1.0),
                        color,
                        track: p.track,
                        height: 4.5,
                    });
                });
            });
        });
}

fn metric_line(ui: &mut Ui<'_>, p: Palette, key: &str, value: &str) {
    ui.row()
        .w_fill()
        .justify_between()
        .items_center()
        .children(|ui| {
            ui.text(key).text_size(12).text_color(p.secondary_fg);
            ui.text(value)
                .text_size(13)
                .font_weight(FontWeight(500))
                .tabular_nums(true)
                .text_color(p.fg);
        });
}

fn settings_row(
    ui: &mut Ui<'_>,
    p: Palette,
    icon: IconName,
    title: &str,
    desc: &str,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    ui.row()
        .w_fill()
        .py(12)
        .justify_between()
        .items_center()
        .children(|ui| {
            ui.row().gap(12).items_center().children(|ui| {
                ui.icon(icon).size(16).text_color(p.secondary_fg);
                ui.column().gap(1).children(|ui| {
                    ui.text(title)
                        .text_size(13)
                        .font_weight(FontWeight(500))
                        .text_color(p.fg);
                    ui.text(desc).text_size(11.5).text_color(p.tertiary_fg);
                });
            });
            changed = ui.switch(value, "").changed();
        });
    changed
}

fn slider_row(
    ui: &mut Ui<'_>,
    p: Palette,
    label: &str,
    value: &mut u8,
    range: std::ops::RangeInclusive<u8>,
    unit: &str,
) {
    ui.row().w_fill().gap(12).items_center().children(|ui| {
        ui.text(label).w(104).text_sm().text_color(p.secondary_fg);
        ui.slider(value, range).w_fill();
        ui.row().w(58).justify_end().children(|ui| {
            ui.text(format_args!("{value} {unit}"))
                .text_size(12)
                .font_weight(FontWeight(500))
                .tabular_nums(true)
                .text_color(p.fg);
        });
    });
}

fn mode_cn_name(mode: PerformanceMode) -> &'static str {
    match mode {
        PerformanceMode::Quiet | PerformanceMode::QuietBattery => "静音模式",
        PerformanceMode::Balanced | PerformanceMode::BalancedBattery => "平衡模式",
        PerformanceMode::Performance => "狂暴模式",
        PerformanceMode::Custom => "自定义模式",
    }
}

fn main_window_options((light, dark): (Theme, Theme)) -> Options {
    Options::new("X-Ptera")
        .app_id(APP_ID)
        .size(1040, 720)
        .min_size(860, 600)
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
