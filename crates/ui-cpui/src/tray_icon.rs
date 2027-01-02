use cpui::Bitmap;
use xptera_core::PerformanceMode;

/// Generates a crisp 32x32 anti-aliased RGBA icon indicating the active performance mode.
pub fn mode_bitmap(mode: PerformanceMode) -> Bitmap {
    let (r, g, b): (u8, u8, u8) = match mode {
        PerformanceMode::Quiet | PerformanceMode::QuietBattery => (34, 197, 94),
        PerformanceMode::Balanced | PerformanceMode::BalancedBattery => (13, 148, 136),
        PerformanceMode::Performance => (239, 68, 68),
        PerformanceMode::Custom => (139, 92, 246),
    };
    build_emblem(r, g, b)
}

pub fn app_bitmap() -> Bitmap {
    build_emblem(13, 148, 136)
}

fn build_emblem(accent_r: u8, accent_g: u8, accent_b: u8) -> Bitmap {
    const SIZE: usize = 32;
    let mut px = vec![0u8; SIZE * SIZE * 4];
    let center = (SIZE as f32 - 1.0) * 0.5;
    let outer_r = 14.5_f32;
    let inner_r = 9.0_f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let d = (dx * dx + dy * dy).sqrt();
            let alpha = (outer_r + 0.6 - d).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            // Dark ring with vibrant accent core + clean diagonal wing notch
            let in_core = (inner_r + 0.6 - d).clamp(0.0, 1.0);
            let wing = (dx.abs() + dy.abs() < 6.0 && (dx - dy).abs() > 1.8)
                || (dx.abs() < 1.3 && dy.abs() < 6.5);
            let (mut cr, mut cg, mut cb) = if in_core > 0.0 {
                let bg = (24.0 * (1.0 - in_core) + accent_r as f32 * in_core).round();
                let bg_g = (28.0 * (1.0 - in_core) + accent_g as f32 * in_core).round();
                let bg_b = (36.0 * (1.0 - in_core) + accent_b as f32 * in_core).round();
                (bg as u8, bg_g as u8, bg_b as u8)
            } else {
                (24, 28, 36)
            };
            if wing {
                cr = 248;
                cg = 250;
                cb = 252;
            }
            let idx = (y * SIZE + x) * 4;
            px[idx] = cr;
            px[idx + 1] = cg;
            px[idx + 2] = cb;
            px[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }

    Bitmap::from_rgba(SIZE as u32, SIZE as u32, px).expect("32x32 RGBA emblem")
}
