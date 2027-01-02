use std::f32::consts::PI;

use cpui::{
    Color, ColorStop, FillRule, Font, FontWeight, GradientShape, LineCap, LineJoin, Painter, Path,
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

/// Crisp monochrome geometric "X" emblem matching Qt `Main.qml`.
pub struct BrandMark {
    pub size: f32,
    pub bg: Color,
    pub fg: Color,
}

impl Widget for BrandMark {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let s = self.size;
        ui.canvas(s, s).pointer_events_none().paint(|p| {
            p.rounded(Rect::new(0.0, 0.0, s, s), s * 0.28, self.bg);
            let stroke = StrokeStyle::new((s * 0.10).max(2.2)).cap(LineCap::Round);
            let pad = s * 0.29;
            let mut x_path = Path::new();
            x_path
                .move_to(pad, pad)
                .line_to(s - pad, s - pad)
                .move_to(s - pad, pad)
                .line_to(pad, s - pad);
            p.stroke_path(&x_path, stroke, self.fg);
        })
    }
}

/// Minimal circular indicator dot.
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

/// Ultra-clean monochrome linear bar.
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

/// Monochrome circular gauge mirroring Qt `Md3RingGauge`.
pub struct RingGauge {
    pub size: f32,
    pub value: f32,
    pub max_value: f32,
    pub main_text: String,
    pub unit_text: String,
    pub sub_text: String,
    pub ring_color: Color,
    pub track_color: Color,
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
            // Shift center slightly down so the open-bottom 270° arc is optically centered vertically.
            let cy = h * 0.5 + size * 0.055;
            let stroke = (size * 0.068).clamp(6.0, 8.5);
            let radius = size * 0.5 - stroke - 3.0;
            let start = 135.0_f32 * PI / 180.0;
            let sweep = 270.0_f32 * PI / 180.0;
            let style = StrokeStyle::new(stroke).cap(LineCap::Round);

            let mut track = Path::new();
            track.arc((cx, cy), radius, start, start + sweep);
            p.stroke_path(&track, style, self.track_color);

            if ratio > 0.008 {
                let mut arc = Path::new();
                arc.arc((cx, cy), radius, start, start + sweep * ratio);
                p.stroke_path(&arc, style, self.ring_color);
            }

            let val_scale = if self.main_text.len() >= 4 {
                0.175
            } else {
                0.215
            };
            let val_font = Font::ui((size * val_scale).round())
                .weight(FontWeight(700))
                .tabular_nums();
            let unit_font = Font::ui((size * 0.088).max(9.5));
            let sub_font = Font::ui((size * 0.092).max(10.0)).tabular_nums();

            let val_w = p.measure(val_font, &self.main_text);
            let unit_w = p.measure(unit_font, &self.unit_text);
            let total_w = val_w + unit_w + 2.0;
            let tx = cx - total_w * 0.5;
            // Vertically center the two-line (value + subtext) stack inside the full circle center `cy`.
            let ty = cy
                - size
                    * if self.main_text.len() >= 4 {
                        0.165
                    } else {
                        0.195
                    };

            p.text(val_font, (tx, ty), &self.main_text, p.theme().foreground);
            p.text(
                unit_font,
                (
                    tx + val_w + 2.0,
                    ty + size
                        * if self.main_text.len() >= 4 {
                            0.055
                        } else {
                            0.075
                        },
                ),
                &self.unit_text,
                p.theme().muted_foreground,
            );

            let sub_w = p.measure(sub_font, &self.sub_text);
            p.text(
                sub_font,
                (cx - sub_w * 0.5, cy + size * 0.055),
                &self.sub_text,
                p.theme().muted_foreground,
            );
        })
    }
}

/// Monochrome dual-series temperature curve mirroring Qt `HomePage.qml` (`30° / 50° / 70° / 90°`).
pub struct TelemetryChart<'a> {
    pub cpu: &'a [f32],
    pub gpu: &'a [f32],
    pub max_samples: usize,
    pub cpu_color: Color,
    pub gpu_color: Color,
    pub grid_color: Color,
    pub dot_ring: Color,
}

impl Widget for TelemetryChart<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.canvas(Sizing::FILL, 152.0)
            .pointer_events_none()
            .paint(|p| {
                let (w, h) = p.size();
                let pad_l = 32.0;
                let pad_r = 10.0;
                let pad_t = 10.0;
                let pad_b = 18.0;
                let cw = (w - pad_l - pad_r).max(10.0);
                let ch = (h - pad_t - pad_b).max(10.0);
                let base_y = pad_t + ch;

                let temp_to_y = |val: f32| -> f32 {
                    let frac = ((val - 20.0) / 85.0).clamp(0.0, 1.0);
                    pad_t + (1.0 - frac) * ch
                };

                let label_color = p.theme().muted_foreground.alpha(0.8);
                let label_font = Font::ui(10.0).tabular_nums();

                for deg in [30, 50, 70, 90] {
                    let y = temp_to_y(deg as f32);
                    p.line((pad_l, y), (pad_l + cw, y), 1.0, self.grid_color);
                    let txt = format!("{deg}°");
                    let tw = p.measure(label_font, &txt);
                    p.text(label_font, (pad_l - tw - 6.0, y - 5.0), &txt, label_color);
                }

                let draw_series =
                    |p: &mut Painter<'_>, data: &[f32], color: Color, fill_alpha: f32| {
                        if data.is_empty() {
                            return;
                        }
                        let span = self.max_samples.max(2) - 1;
                        let start_slot = span.saturating_sub(data.len().saturating_sub(1));

                        let mut pts: Vec<(f32, f32)> = Vec::with_capacity(data.len());
                        for (i, &val) in data.iter().enumerate() {
                            let slot = start_slot + i;
                            let x = pad_l + cw * (slot as f32 / span as f32);
                            pts.push((x, temp_to_y(val)));
                        }

                        if pts.len() == 1 {
                            let (lx, ly) = pts[0];
                            p.line((pad_l, ly), (pad_l + cw, ly), 1.0, color.alpha(0.3));
                            p.rounded(Rect::new(lx - 4.5, ly - 4.5, 9.0, 9.0), 4.5, self.dot_ring);
                            p.rounded(Rect::new(lx - 3.2, ly - 3.2, 6.4, 6.4), 3.2, color);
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

                        p.fill_path_gradient(
                            &area_path,
                            FillRule::NonZero,
                            GradientShape::Linear(180.0),
                            &[
                                ColorStop::new(color.alpha(fill_alpha), 0.0),
                                ColorStop::new(color.alpha(0.0), 1.0),
                            ],
                            Rect::new(first.0, pad_t, (last.0 - first.0).max(1.0), ch),
                        );

                        p.stroke_path(
                            &line_path,
                            StrokeStyle::new(2.0)
                                .cap(LineCap::Round)
                                .join(LineJoin::Round),
                            color,
                        );

                        p.rounded(
                            Rect::new(last.0 - 4.5, last.1 - 4.5, 9.0, 9.0),
                            4.5,
                            self.dot_ring,
                        );
                        p.rounded(Rect::new(last.0 - 3.0, last.1 - 3.0, 6.0, 6.0), 3.0, color);
                    };

                draw_series(p, self.gpu, self.gpu_color, 0.11);
                draw_series(p, self.cpu, self.cpu_color, 0.16);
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

/// Interactive monochrome 10-step CPU / GPU fan curve editor.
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
            let muted = p.theme().muted_foreground.alpha(0.8);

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
                    ColorStop::new(self.line_color.alpha(0.14), 0.0),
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
                p.rounded(
                    Rect::new(x - 6.0, y - 6.0, 12.0, 12.0),
                    6.0,
                    self.line_color,
                );
                p.rounded(Rect::new(x - 3.2, y - 3.2, 6.4, 6.4), 3.2, self.dot_ring);
                let val_txt = format!("{}", steps_snapshot[i]);
                let vw = p.measure(font, &val_txt);
                p.text(
                    font,
                    (x - vw * 0.5, y - 19.0),
                    &val_txt,
                    p.theme().foreground,
                );
            }
        });

        if response.hovered() {
            ui.set_cursor(cpui::CursorIcon::Pointer);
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

/// Crisp vector caption-button glyphs for the custom frameless title bar.
#[derive(Clone, Copy)]
pub enum WinBtnKind {
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub struct WinBtnGlyph {
    pub kind: WinBtnKind,
    pub color: Color,
}

impl Widget for WinBtnGlyph {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.canvas(12.0, 12.0).pointer_events_none().paint(|p| {
            let stroke = StrokeStyle::new(1.15)
                .cap(LineCap::Round)
                .join(LineJoin::Round);
            let mut path = Path::new();
            match self.kind {
                WinBtnKind::Minimize => {
                    path.move_to(1.5, 6.0).line_to(10.5, 6.0);
                }
                WinBtnKind::Maximize => {
                    path.rounded_rect(Rect::new(1.8, 1.8, 8.4, 8.4), 1.4);
                }
                WinBtnKind::Restore => {
                    // Back square (top-right offset)
                    path.move_to(3.8, 3.6)
                        .line_to(3.8, 2.0)
                        .line_to(10.2, 2.0)
                        .line_to(10.2, 8.4)
                        .line_to(8.6, 8.4);
                    // Front square
                    path.rounded_rect(Rect::new(1.8, 3.8, 6.6, 6.6), 1.0);
                }
                WinBtnKind::Close => {
                    path.move_to(2.2, 2.2)
                        .line_to(9.8, 9.8)
                        .move_to(9.8, 2.2)
                        .line_to(2.2, 9.8);
                }
            }
            p.stroke_path(&path, stroke, self.color);
        })
    }
}

/// Laptop keyboard backlight preview (renders physical RGB output on dark chassis).
pub struct KeyboardPreview {
    pub state: LightState,
}

impl Widget for KeyboardPreview {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.canvas(Sizing::FILL, 148.0)
            .pointer_events_none()
            .paint(|p| {
                let (w, h) = p.size();
                let chassis_rect = Rect::new(0.0, 0.0, w, h);
                let mut shell = Path::new();
                shell.rounded_rect(chassis_rect, 14.0);
                p.fill_path_gradient(
                    &shell,
                    FillRule::NonZero,
                    GradientShape::Linear(180.0),
                    &[
                        ColorStop::new(Color::hex(0x1f1f23), 0.0),
                        ColorStop::new(Color::hex(0x121215), 1.0),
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
                        p.rounded(Rect::new(x, y, key_w, key_h), 4.5, Color::hex(0x27272a));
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
