use std::f32::consts::PI;

use cpui::{
    Color, ColorStop, CursorIcon, FillRule, Font, GradientShape, LineCap, LineJoin, Painter, Path,
    Rect, Response, Sizing, StrokeStyle, Ui, Widget,
};
use xptera_core::{FanCurve, LightEffect, LightState};

/// Helper converting 0..=255 RGB to `cpui::Color`.
pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

/// Minimal geometric squircle app emblem (Apple HIG continuous icon feel).
pub struct BrandLogo {
    pub size: f32,
    pub accent: Color,
}

impl Widget for BrandLogo {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let s = self.size;
        ui.canvas(s, s).pointer_events_none().paint(|p| {
            let rect = Rect::new(0.0, 0.0, s, s);
            let mut bg = Path::new();
            bg.rounded_rect(rect, s * 0.25);
            let top = self.accent.mix(Color::hex(0xffffff), 0.14);
            let bot = self.accent.mix(Color::hex(0x000000), 0.16);
            p.fill_path_gradient(
                &bg,
                FillRule::NonZero,
                GradientShape::Linear(180.0),
                &[ColorStop::new(top, 0.0), ColorStop::new(bot, 1.0)],
                rect,
            );

            let stroke = StrokeStyle::new((s * 0.088).max(1.8))
                .cap(LineCap::Round)
                .join(LineJoin::Round);
            let mut wing = Path::new();
            wing.move_to(s * 0.28, s * 0.31)
                .line_to(s * 0.50, s * 0.52)
                .line_to(s * 0.72, s * 0.31);
            p.stroke_path(&wing, stroke, Color::hex(0xffffff));

            let mut lower = Path::new();
            lower
                .move_to(s * 0.33, s * 0.71)
                .line_to(s * 0.50, s * 0.54)
                .line_to(s * 0.67, s * 0.71);
            p.stroke_path(&lower, stroke, Color::hex(0xffffff).alpha(0.78));
        })
    }
}

/// Minimal circular status dot indicator.
pub struct StatusDot {
    pub color: Color,
    pub size: f32,
}

impl Widget for StatusDot {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let s = self.size;
        ui.canvas(s, s).pointer_events_none().paint(|p| {
            p.rounded(Rect::new(0.0, 0.0, s, s), s * 0.5, self.color);
        })
    }
}

/// Hairline vertical divider for unified grouped metadata bars.
pub struct HairlineV {
    pub height: f32,
    pub color: Color,
}

impl Widget for HairlineV {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.canvas(1.0, self.height)
            .pointer_events_none()
            .paint(|p| {
                p.rect(Rect::new(0.0, 0.0, 1.0, self.height), self.color);
            })
    }
}

/// Hairline horizontal divider.
pub struct HairlineH {
    pub color: Color,
}

impl Widget for HairlineH {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.canvas(Sizing::FILL, 1.0)
            .pointer_events_none()
            .paint(|p| {
                let (w, _) = p.size();
                p.rect(Rect::new(0.0, 0.0, w, 1.0), self.color);
            })
    }
}

/// Ultra-clean Apple/M3 linear progress track.
pub struct SlimBar {
    pub fraction: f32,
    pub color: Color,
    pub track: Color,
    pub height: f32,
}

impl Widget for SlimBar {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let frac = self.fraction.clamp(0.0, 1.0);
        let h = self.height;
        ui.canvas(Sizing::FILL, h).pointer_events_none().paint(|p| {
            let (w, _) = p.size();
            let r = h * 0.5;
            p.rounded(Rect::new(0.0, 0.0, w, h), r, self.track);
            if frac > 0.01 {
                let fw = (w * frac).max(h).min(w);
                p.rounded(Rect::new(0.0, 0.0, fw, h), r, self.color);
            }
        })
    }
}

/// Round color swatch button with Apple-style inset ring when selected.
pub struct ColorSwatch {
    pub color: Color,
    pub selected: bool,
}

impl Widget for ColorSwatch {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let size = 26.0;
        let response = ui.canvas(size, size).paint(|p| {
            let state = p.response();
            let inset = match (state.pressed(), state.hovered()) {
                (true, _) => 5.0,
                (false, true) => 2.8,
                (false, false) => {
                    if self.selected {
                        4.8
                    } else {
                        3.8
                    }
                }
            };
            let side = size - 2.0 * inset;
            p.rounded(Rect::new(inset, inset, side, side), side * 0.5, self.color);
            if self.selected {
                p.circle(
                    (size * 0.5, size * 0.5),
                    size * 0.5 - 1.5,
                    1.6,
                    self.color.alpha(0.85),
                );
            }
        });
        if response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        response
    }
}

/// Razor-sharp Apple Watch / M3 circular progress ring (zero muddy halo).
pub struct RingGauge {
    pub size: f32,
    pub value: f32,
    pub max_value: f32,
    pub label: String,
    pub unit: String,
    pub subtext: String,
    pub color: Color,
    pub track: Color,
}

impl Widget for RingGauge {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let size = self.size;
        let ratio = if self.max_value > 0.0 {
            (self.value / self.max_value).clamp(0.0, 1.0)
        } else {
            0.0
        };
        ui.canvas(size, size).pointer_events_none().paint(|p| {
            let (w, h) = p.size();
            let cx = w * 0.5;
            let cy = h * 0.5 + 3.0;
            let stroke = (size * 0.06).clamp(5.5, 7.5);
            let radius = size * 0.5 - stroke - 2.0;
            let start = 135.0_f32 * PI / 180.0;
            let sweep = 270.0_f32 * PI / 180.0;
            let style = StrokeStyle::new(stroke).cap(LineCap::Round);

            let mut track_path = Path::new();
            track_path.arc((cx, cy), radius, start, start + sweep);
            p.stroke_path(&track_path, style, self.track);

            if ratio > 0.008 {
                let mut active_path = Path::new();
                active_path.arc((cx, cy), radius, start, start + sweep * ratio);
                p.stroke_path(&active_path, style, self.color);
            }

            let val_font = Font::ui((size * 0.255).round()).weight(cpui::FontWeight(600)).tabular_nums();
            let unit_font = Font::ui((size * 0.11).round());
            let sub_font = Font::ui((size * 0.095).max(10.0));

            let val_w = p.measure(val_font, &self.label);
            let unit_w = p.measure(unit_font, &self.unit);
            let total_w = val_w + unit_w + 1.0;
            let tx = cx - total_w * 0.5;
            let ty = cy - size * 0.135;

            p.text(val_font, (tx, ty), &self.label, p.theme().foreground);
            p.text(
                unit_font,
                (tx + val_w + 1.0, ty + size * 0.045),
                &self.unit,
                p.theme().muted_foreground,
            );

            let sub_w = p.measure(sub_font, &self.subtext);
            p.text(
                sub_font,
                (cx - sub_w * 0.5, cy + size * 0.145),
                &self.subtext,
                p.theme().muted_foreground,
            );
        })
    }
}

/// Clean dual-series vector trend chart with exact 0/25/50/75/100°C ticks and subtle gradient fills.
pub struct TelemetryChart<'a> {
    pub cpu: &'a [f32],
    pub gpu: &'a [f32],
    pub max_samples: usize,
    pub max_y: f32,
    pub unit: &'a str,
    pub cpu_color: Color,
    pub gpu_color: Color,
    pub grid_color: Color,
    pub dot_ring: Color,
}

impl Widget for TelemetryChart<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.canvas(Sizing::FILL, 148.0).pointer_events_none().paint(|p| {
            let (w, h) = p.size();
            let pad_l = 36.0;
            let pad_r = 10.0;
            let pad_t = 10.0;
            let pad_b = 20.0;
            let cw = (w - pad_l - pad_r).max(10.0);
            let ch = (h - pad_t - pad_b).max(10.0);
            let base_y = pad_t + ch;

            let label_color = p.theme().muted_foreground.alpha(0.75);
            let label_font = Font::ui(10.5).tabular_nums();

            // Clean quarter ticks (0 / 25 / 50 / 75 / 100)
            for step in 0..=4 {
                let frac = step as f32 / 4.0;
                let y = pad_t + ch * (1.0 - frac);
                p.line((pad_l, y), (pad_l + cw, y), 1.0, self.grid_color);
                let val = (self.max_y * frac).round() as u32;
                let txt = format!("{val}{}", self.unit);
                let tw = p.measure(label_font, &txt);
                p.text(label_font, (pad_l - tw - 8.0, y - 5.5), &txt, label_color);
            }

            let draw_series = |p: &mut Painter<'_>, data: &[f32], color: Color| {
                if data.is_empty() {
                    return;
                }
                let span = self.max_samples.max(2) - 1;
                let start_slot = span.saturating_sub(data.len().saturating_sub(1));

                let mut pts: Vec<(f32, f32)> = Vec::with_capacity(data.len());
                for (i, &val) in data.iter().enumerate() {
                    let slot = start_slot + i;
                    let x = pad_l + cw * (slot as f32 / span as f32);
                    let frac = (val / self.max_y).clamp(0.0, 1.0);
                    let y = pad_t + ch * (1.0 - frac);
                    pts.push((x, y));
                }

                if pts.len() == 1 {
                    let (lx, ly) = pts[0];
                    p.rounded(Rect::new(lx - 4.5, ly - 4.5, 9.0, 9.0), 4.5, self.dot_ring);
                    p.rounded(Rect::new(lx - 3.0, ly - 3.0, 6.0, 6.0), 3.0, color);
                    return;
                }

                let mut line_path = Path::new();
                build_smooth_path(&mut line_path, &pts);

                let mut area_path = Path::new();
                build_smooth_path(&mut area_path, &pts);
                let last = pts[pts.len() - 1];
                let first = pts[0];
                area_path.line_to(last.0, base_y);
                area_path.line_to(first.0, base_y);
                area_path.close();

                let area_rect = Rect::new(first.0, pad_t, (last.0 - first.0).max(1.0), ch);
                p.fill_path_gradient(
                    &area_path,
                    FillRule::NonZero,
                    GradientShape::Linear(180.0),
                    &[
                        ColorStop::new(color.alpha(0.14), 0.0),
                        ColorStop::new(color.alpha(0.0), 1.0),
                    ],
                    area_rect,
                );

                p.stroke_path(
                    &line_path,
                    StrokeStyle::new(2.0)
                        .cap(LineCap::Round)
                        .join(LineJoin::Round),
                    color,
                );

                // Crisp Apple-style solid dot with thin surface ring
                p.rounded(
                    Rect::new(last.0 - 4.5, last.1 - 4.5, 9.0, 9.0),
                    4.5,
                    self.dot_ring,
                );
                p.rounded(Rect::new(last.0 - 3.0, last.1 - 3.0, 6.0, 6.0), 3.0, color);
            };

            draw_series(p, self.gpu, self.gpu_color);
            draw_series(p, self.cpu, self.cpu_color);

            let caption_font = Font::ui(10.5);
            let hint = if self.cpu.len() <= 2 {
                "正在采集样本..."
            } else {
                "过去 2 分钟"
            };
            p.text(caption_font, (pad_l, h - 13.0), hint, label_color);
            let now_w = p.measure(caption_font, "现在");
            p.text(caption_font, (pad_l + cw - now_w, h - 13.0), "现在", label_color);
        })
    }
}

fn build_smooth_path(path: &mut Path, pts: &[(f32, f32)]) {
    if pts.is_empty() {
        return;
    }
    path.move_to(pts[0].0, pts[0].1);
    for w in pts.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        let mx = (x0 + x1) * 0.5;
        path.cubic_to(mx, y0, mx, y1, x1, y1);
    }
}

/// Interactive 10-step CPU or GPU fan curve editor.
pub struct FanCurveEditor<'a> {
    pub curve: &'a mut FanCurve,
    pub edit_gpu: bool,
    pub line_color: Color,
    pub grid_color: Color,
    pub dot_ring: Color,
}

impl Widget for FanCurveEditor<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let steps_snapshot: [u8; 10] = std::array::from_fn(|i| {
            if self.edit_gpu {
                self.curve.steps[i].gpu_speed
            } else {
                self.curve.steps[i].cpu_speed
            }
        });

        let pad_l = 40.0_f32;
        let pad_r = 16.0_f32;
        let pad_t = 22.0_f32;
        let pad_b = 26.0_f32;

        let mut response = ui.canvas(Sizing::FILL, 210.0).paint(|p| {
            let (w, h) = p.size();
            let cw = (w - pad_l - pad_r).max(10.0);
            let ch = (h - pad_t - pad_b).max(10.0);
            let base_y = pad_t + ch;
            let font = Font::ui(10.5).tabular_nums();
            let muted = p.theme().muted_foreground.alpha(0.75);

            for g in 0..=4 {
                let frac = g as f32 / 4.0;
                let y = pad_t + ch * (1.0 - frac);
                p.line((pad_l, y), (pad_l + cw, y), 1.0, self.grid_color);
                let txt = format!("{}%", (frac * 100.0).round() as u32);
                let tw = p.measure(font, &txt);
                p.text(font, (pad_l - tw - 7.0, y - 5.5), &txt, muted);
            }

            let pts: [(f32, f32); 10] = std::array::from_fn(|i| {
                let x = pad_l + cw * (i as f32 / 9.0);
                let duty = (steps_snapshot[i].min(100) as f32) / 100.0;
                let y = pad_t + ch * (1.0 - duty);
                (x, y)
            });

            for (i, (x, _)) in pts.iter().enumerate() {
                let t = format!("L{}", i + 1);
                let tw = p.measure(font, &t);
                p.text(font, (x - tw * 0.5, h - 16.0), &t, muted);
            }

            let mut area = Path::new();
            area.move_to(pts[0].0, pts[0].1);
            for pt in &pts[1..] {
                area.line_to(pt.0, pt.1);
            }
            area.line_to(pts[9].0, base_y);
            area.line_to(pts[0].0, base_y);
            area.close();
            p.fill_path_gradient(
                &area,
                FillRule::NonZero,
                GradientShape::Linear(180.0),
                &[
                    ColorStop::new(self.line_color.alpha(0.18), 0.0),
                    ColorStop::new(self.line_color.alpha(0.0), 1.0),
                ],
                Rect::new(pad_l, pad_t, cw, ch),
            );

            let mut curve = Path::new();
            curve.move_to(pts[0].0, pts[0].1);
            for pt in &pts[1..] {
                curve.line_to(pt.0, pt.1);
            }
            p.stroke_path(
                &curve,
                StrokeStyle::new(2.2)
                    .cap(LineCap::Round)
                    .join(LineJoin::Round),
                self.line_color,
            );

            for (i, (x, y)) in pts.iter().enumerate() {
                p.rounded(Rect::new(x - 6.0, y - 6.0, 12.0, 12.0), 6.0, self.line_color);
                p.rounded(Rect::new(x - 3.2, y - 3.2, 6.4, 6.4), 3.2, self.dot_ring);
                let val_txt = format!("{}", steps_snapshot[i]);
                let vw = p.measure(font, &val_txt);
                p.text(font, (x - vw * 0.5, y - 19.0), &val_txt, p.theme().foreground);
            }
        });

        if response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }

        if (response.pressed() || response.clicked())
            && let Some((px, py)) = ui.pointer()
        {
            let rect = response.rect();
            let cw = (rect.w - pad_l - pad_r).max(1.0);
            let ch = (rect.h - pad_t - pad_b).max(1.0);
            let rel_x = ((px - rect.x - pad_l) / cw).clamp(0.0, 1.0);
            let idx = (rel_x * 9.0).round() as usize;
            let duty = (((1.0 - (py - rect.y - pad_t) / ch).clamp(0.0, 1.0)) * 100.0).round() as u8;
            let step = &mut self.curve.steps[idx];
            let target = if self.edit_gpu {
                &mut step.gpu_speed
            } else {
                &mut step.cpu_speed
            };
            if *target != duty {
                *target = duty;
                response.mark_changed();
            }
        }
        response
    }
}

/// Minimalist dark aluminum laptop keyboard RGB preview (MacBook/Magic Keyboard aesthetic).
pub struct KeyboardPreview {
    pub state: LightState,
}

impl Widget for KeyboardPreview {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.canvas(Sizing::FILL, 148.0).pointer_events_none().paint(|p| {
            let (w, h) = p.size();
            let chassis_rect = Rect::new(0.0, 0.0, w, h);
            let mut shell = Path::new();
            shell.rounded_rect(chassis_rect, 14.0);
            p.fill_path_gradient(
                &shell,
                FillRule::NonZero,
                GradientShape::Linear(180.0),
                &[
                    ColorStop::new(Color::hex(0x1e2024), 0.0),
                    ColorStop::new(Color::hex(0x141619), 1.0),
                ],
                chassis_rect,
            );
            p.opaque();

            let brightness = if self.state.enabled {
                (self.state.brightness_percent.min(100) as f32) / 100.0
            } else {
                0.0
            };
            let base = rgb(self.state.red, self.state.green, self.state.blue);
            let rows = [14usize, 14, 13, 12, 8];
            let pad_x = 24.0;
            let pad_y = 20.0;
            let gap = 6.0;
            let avail_h = h - pad_y * 2.0;
            let key_h = (avail_h - gap * (rows.len() - 1) as f32) / rows.len() as f32;

            for (ri, &cols) in rows.iter().enumerate() {
                let y = pad_y + ri as f32 * (key_h + gap);
                let avail_w = w - pad_x * 2.0;
                let key_w = (avail_w - gap * (cols - 1) as f32) / cols as f32;
                for ci in 0..cols {
                    let x = pad_x + ci as f32 * (key_w + gap);
                    let glow_color = match self.state.effect {
                        LightEffect::Flow | LightEffect::Wave | LightEffect::GradualChange => {
                            let phase = (ci as f32 / cols as f32) + (ri as f32 * 0.11);
                            hsv_to_color((phase * 360.0) % 360.0, 0.80, brightness)
                        }
                        _ => base,
                    };

                    if brightness > 0.02 {
                        p.rounded(
                            Rect::new(x - 1.0, y - 1.0, key_w + 2.0, key_h + 2.0),
                            5.5,
                            glow_color.alpha(0.18 * brightness),
                        );
                    }
                    p.rounded(Rect::new(x, y, key_w, key_h), 4.5, Color::hex(0x282b30));
                    if brightness > 0.02 {
                        p.rounded(
                            Rect::new(x + 6.0, y + key_h - 4.0, (key_w - 12.0).max(2.0), 1.8),
                            0.9,
                            glow_color.alpha(0.88 * brightness),
                        );
                    }
                }
            }
        })
    }
}

fn hsv_to_color(h: f32, s: f32, v: f32) -> Color {
    let c = v * s;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    Color {
        r: (r + m).clamp(0.0, 1.0),
        g: (g + m).clamp(0.0, 1.0),
        b: (b + m).clamp(0.0, 1.0),
        a: 1.0,
    }
}
