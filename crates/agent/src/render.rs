use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use font_editor_core::{Glyph, Point, flatten_glyph_segments};
use std::fmt::Write as _;

/// Encode an RGBA buffer (width * height * 4 bytes) into PNG bytes.
pub fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| format!("png header: {e}"))?;
        writer.write_image_data(rgba).map_err(|e| format!("png write: {e}"))?;
    }
    Ok(out)
}

pub fn to_base64(bytes: &[u8]) -> String {
    B64.encode(bytes)
}

/// Generate an SVG `d` path string for a glyph's contours in font coordinates.
pub fn glyph_svg_path(glyph: &Glyph) -> String {
    let mut d = String::new();
    for c in &glyph.contours {
        let n = c.nodes.len();
        if n == 0 {
            continue;
        }
        let _ = write!(d, "M {:.2} {:.2} ", c.nodes[0].p.x, c.nodes[0].p.y);
        let seg_count = if c.closed { n } else { n.saturating_sub(1) };
        for i in 0..seg_count {
            let a = &c.nodes[i];
            let b = &c.nodes[(i + 1) % n];
            match (a.outgoing, b.incoming) {
                (None, None) => {
                    let _ = write!(d, "L {:.2} {:.2} ", b.p.x, b.p.y);
                }
                (c1, c2) => {
                    let p1 = c1.unwrap_or(a.p);
                    let p2 = c2.unwrap_or(b.p);
                    let _ = write!(
                        d,
                        "C {:.2} {:.2}, {:.2} {:.2}, {:.2} {:.2} ",
                        p1.x, p1.y, p2.x, p2.y, b.p.x, b.p.y
                    );
                }
            }
        }
        if c.closed {
            d.push_str("Z ");
        }
    }
    d.trim_end().to_string()
}

fn blend_pixel(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, rgba: [u8; 4]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = ((y as u32 * w + x as u32) * 4) as usize;
    let a = rgba[3] as f32 / 255.0;
    let inv = 1.0 - a;
    buf[idx] = (rgba[0] as f32 * a + buf[idx] as f32 * inv).round() as u8;
    buf[idx + 1] = (rgba[1] as f32 * a + buf[idx + 1] as f32 * inv).round() as u8;
    buf[idx + 2] = (rgba[2] as f32 * a + buf[idx + 2] as f32 * inv).round() as u8;
    buf[idx + 3] = 255;
}

pub(crate) fn draw_line(buf: &mut [u8], w: u32, h: u32, x0: f32, y0: f32, x1: f32, y1: f32, rgba: [u8; 4], thick: f32) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
    let r = ((thick - 1.0) * 0.5).max(0.0).ceil() as i32;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let px = (x0 + dx * t).round() as i32;
        let py = (y0 + dy * t).round() as i32;
        for oy in -r..=r {
            for ox in -r..=r {
                blend_pixel(buf, w, h, px + ox, py + oy, rgba);
            }
        }
    }
}

pub(crate) fn fill_segments_evenodd(buf: &mut [u8], w: u32, h: u32, segs: &[((f32, f32), (f32, f32))], rgba: [u8; 4]) {
    if segs.is_empty() {
        return;
    }
    let mut xs = Vec::new();
    for y in 0..h as i32 {
        let sy = y as f32 + 0.5;
        xs.clear();
        for &(a, b) in segs {
            let (y0, y1) = (a.1, b.1);
            if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                let t = (sy - y0) / (y1 - y0);
                xs.push(a.0 + t * (b.0 - a.0));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let x_start = pair[0].ceil().max(0.0) as i32;
            let x_end = pair[1].floor().min((w - 1) as f32) as i32;
            for x in x_start..=x_end {
                blend_pixel(buf, w, h, x, y, rgba);
            }
        }
    }
}

/// Render a single resolved glyph to an RGBA PNG image without a window.
pub fn render_glyph_png(glyph: &Glyph, upm: i32, ascender: f64, descender: f64, size: u32) -> Result<Vec<u8>, String> {
    let mut buf = vec![255u8; (size * size * 4) as usize];
    let span = (ascender - descender).max(upm.max(1) as f64) as f32;
    let pad = size as f32 * 0.14;
    let draw_h = (size as f32 - pad * 2.0).max(1.0);
    let scale = draw_h / span;
    let baseline_y = pad + ascender as f32 * scale;
    let x_offset = ((size as f32 - glyph.width as f32 * scale) * 0.5).max(pad * 0.5);

    // Subtle baseline & advance guides
    let guide_col = [224, 226, 232, 255];
    let by = baseline_y.round() as i32;
    for x in 0..size as i32 {
        blend_pixel(&mut buf, size, size, x, by, guide_col);
    }

    let segs = flatten_glyph_segments(glyph, 1.5);
    let screen_segs: Vec<((f32, f32), (f32, f32))> = segs
        .into_iter()
        .map(|(a, b)| {
            (
                (x_offset + a.x as f32 * scale, baseline_y - a.y as f32 * scale),
                (x_offset + b.x as f32 * scale, baseline_y - b.y as f32 * scale),
            )
        })
        .collect();

    fill_segments_evenodd(&mut buf, size, size, &screen_segs, [28, 30, 34, 255]);
    for (a, b) in &screen_segs {
        draw_line(&mut buf, size, size, a.0, a.1, b.0, b.1, [28, 30, 34, 255], 1.5);
    }
    encode_rgba_png(&buf, size, size)
}

/// Render a horizontal preview strip of glyphs (with kerning advance) to PNG without a window.
pub fn render_text_png(
    items: &[(Option<Glyph>, char, f64)],
    upm: i32,
    width: u32,
    height: u32,
    font_px: f32,
) -> Result<Vec<u8>, String> {
    let mut buf = vec![255u8; (width * height * 4) as usize];
    let scale = font_px / upm.max(1) as f32;
    let baseline_y = height as f32 * 0.76;
    let mut x = 14.0f32;
    let ink = [28, 30, 34, 255];
    let muted = [148, 152, 160, 255];

    for (glyph_opt, ch, adv_units) in items {
        if x > width as f32 - 10.0 {
            break;
        }
        if let Some(g) = glyph_opt {
            if g.node_count() > 0 {
                let segs = flatten_glyph_segments(g, 2.0);
                let screen_segs: Vec<((f32, f32), (f32, f32))> = segs
                    .into_iter()
                    .map(|(a, b)| {
                        (
                            (x + a.x as f32 * scale, baseline_y - a.y as f32 * scale),
                            (x + b.x as f32 * scale, baseline_y - b.y as f32 * scale),
                        )
                    })
                    .collect();
                fill_segments_evenodd(&mut buf, width, height, &screen_segs, ink);
                for (a, b) in &screen_segs {
                    draw_line(&mut buf, width, height, a.0, a.1, b.0, b.1, ink, 1.5);
                }
            } else if !ch.is_whitespace() {
                // Subtle baseline tick for empty non-whitespace glyph
                let w = upm as f32 * 0.5 * scale;
                let mid = x + w * 0.5;
                draw_line(&mut buf, width, height, mid - 3.0, baseline_y - 2.0, mid + 3.0, baseline_y - 2.0, muted, 1.5);
            }
        } else if !ch.is_whitespace() {
            let w = upm as f32 * 0.5 * scale;
            let mid = x + w * 0.5;
            draw_line(&mut buf, width, height, mid - 3.0, baseline_y - 2.0, mid + 3.0, baseline_y - 2.0, muted, 1.5);
        }
        x += (*adv_units as f32) * scale;
    }

    encode_rgba_png(&buf, width, height)
}

#[allow(dead_code)]
fn _point_unused(_: Point) {}
