use crate::checker::Severity;
use tiny_skia::{Color, ColorU8, FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

const SIZE: u32 = 64;

/// Colors per severity.
fn severity_color(sev: Severity) -> Color {
    match sev {
        Severity::Safe => Color::from_rgba8(76, 175, 80, 255), // green
        Severity::Warning => Color::from_rgba8(255, 152, 0, 255), // orange
        Severity::Critical => Color::from_rgba8(244, 67, 54, 255), // red
        Severity::Expired => Color::from_rgba8(158, 158, 158, 255), // grey
    }
}

/// 5×7 bitmap font for digits 0-9 and '!' (index 10).
const GLYPHS: [[u8; 7]; 11] = [
    [
        0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
    ], // 0
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ], // 1
    [
        0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
    ], // 2
    [
        0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110,
    ], // 3
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
    ], // 4
    [
        0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
    ], // 5
    [
        0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110,
    ], // 6
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
    ], // 7
    [
        0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
    ], // 8
    [
        0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
    ], // 9
    [
        0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100,
    ], // !
];

fn draw_glyph(pixmap: &mut Pixmap, glyph_idx: usize, cx: u32, cy: u32, scale: u32) {
    let glyph = &GLYPHS[glyph_idx];
    let white = ColorU8::from_rgba(255, 255, 255, 255).premultiply();

    for (row, &bits) in glyph.iter().enumerate() {
        for col in 0..5u32 {
            if bits & (1 << (4 - col)) != 0 {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = cx + col * scale + dx;
                        let py = cy + row as u32 * scale + dy;
                        if px < SIZE && py < SIZE {
                            pixmap.pixels_mut()[(py * SIZE + px) as usize] = white;
                        }
                    }
                }
            }
        }
    }
}

fn draw_lock(pixmap: &mut Pixmap, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;

    // Lock body (rounded rect)
    let body = {
        let mut pb = PathBuilder::new();
        let r = 6.0;
        let (x, y, w, h) = (10.0, 22.0, 44.0, 36.0);
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.quad_to(x + w, y, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.quad_to(x + w, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.quad_to(x, y + h, x, y + h - r);
        pb.line_to(x, y + r);
        pb.quad_to(x, y, x + r, y);
        pb.close();
        pb.finish().unwrap()
    };
    pixmap.fill_path(
        &body,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    // Lock shackle
    let shackle = {
        let mut pb = PathBuilder::new();
        let cx = 32.0_f32;
        let cy = 18.0;
        let rx = 12.0;
        let ry = 14.0;
        let k: f32 = 0.5522847498;
        pb.move_to(cx - rx, cy);
        pb.cubic_to(cx - rx, cy - ry * k, cx - rx * k, cy - ry, cx, cy - ry);
        pb.cubic_to(cx + rx * k, cy - ry, cx + rx, cy - ry * k, cx + rx, cy);
        pb.finish().unwrap()
    };
    let mut stroke = Stroke::default();
    stroke.width = 5.0;
    stroke.line_cap = LineCap::Round;
    pixmap.stroke_path(&shackle, &paint, &stroke, Transform::identity(), None);
}

fn draw_badge_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, color: Color) {
    // White outline
    let outline = {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, radius + 1.5);
        pb.finish().unwrap()
    };
    let mut white_paint = Paint::default();
    white_paint.set_color(Color::from_rgba8(255, 255, 255, 255));
    white_paint.anti_alias = true;
    pixmap.fill_path(
        &outline,
        &white_paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    // Colored circle
    let circle = {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, radius);
        pb.finish().unwrap()
    };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    pixmap.fill_path(
        &circle,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

/// Generate icon as a ksni::Icon (ARGB32 network byte order).
pub fn generate_icon(days_left: Option<u8>, severity: Severity) -> ksni::Icon {
    let mut pixmap = Pixmap::new(SIZE, SIZE).unwrap();
    let color = severity_color(severity);

    draw_lock(&mut pixmap, color);

    // Badge for warn/critical/expired
    if let Some(days) = days_left {
        if severity != Severity::Safe {
            let badge_cx = 50.0;
            let badge_cy = 14.0;
            let badge_r = 12.0;

            draw_badge_circle(&mut pixmap, badge_cx, badge_cy, badge_r, color);

            let glyph_scale = 2u32;
            let glyph_w = 5 * glyph_scale;
            let glyph_h = 7 * glyph_scale;

            if days <= 0 {
                let gx = (badge_cx as u32).saturating_sub(glyph_w / 2);
                let gy = (badge_cy as u32).saturating_sub(glyph_h / 2);
                draw_glyph(&mut pixmap, 10, gx, gy, glyph_scale);
            } else if days <= 9 {
                let gx = (badge_cx as u32).saturating_sub(glyph_w / 2);
                let gy = (badge_cy as u32).saturating_sub(glyph_h / 2);
                draw_glyph(&mut pixmap, days as usize, gx, gy, glyph_scale);
            }
        }
    }

    // Convert tiny-skia premultiplied RGBA → ARGB network byte order (big-endian)
    let argb_data: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let p = p.demultiply();
            [p.alpha(), p.red(), p.green(), p.blue()]
        })
        .collect();

    ksni::Icon {
        width: SIZE as i32,
        height: SIZE as i32,
        data: argb_data,
    }
}
