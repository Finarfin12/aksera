use crate::photo::{
    adaptive_threshold, decode_photo_gray, remove_ruled_lines_and_specks, trace_and_fit_to_metrics,
    CleanedPhoto, LetterKind, PhotoMetrics,
};
use font_editor_core::Glyph;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone)]
pub struct FreePhotoCandidate {
    pub index: usize,
    pub bbox: (usize, usize, usize, usize),
    pub glyph: Glyph,
    pub bg_png_bytes: Vec<u8>,
    pub bg_width: u32,
    pub bg_height: u32,
    pub thumb_png_bytes: Vec<u8>,
    pub guessed_char: String,
    pub accepted: bool,
}

#[derive(Debug, Clone)]
pub struct FreePhotoExtraction {
    pub annotated_png_bytes: Vec<u8>,
    pub candidates: Vec<FreePhotoCandidate>,
}

fn draw_rect_outline(img: &mut RgbImage, x0: usize, y0: usize, x1: usize, y1: usize, col: Rgb<u8>) {
    let w = img.width() as usize;
    let h = img.height() as usize;
    for x in x0..=x1.min(w.saturating_sub(1)) {
        if y0 < h {
            img.put_pixel(x as u32, y0 as u32, col);
        }
        if y1 < h {
            img.put_pixel(x as u32, y1 as u32, col);
        }
    }
    for y in y0..=y1.min(h.saturating_sub(1)) {
        if x0 < w {
            img.put_pixel(x0 as u32, y as u32, col);
        }
        if x1 < w {
            img.put_pixel(x1 as u32, y as u32, col);
        }
    }
}

fn draw_digit_badge(img: &mut RgbImage, x: usize, y: usize, num: usize) {
    let s = num.to_string();
    let bw = s.len() * 6 + 6;
    let bh = 11usize;
    let w = img.width() as usize;
    let h = img.height() as usize;
    for dy in 0..bh {
        for dx in 0..bw {
            if x + dx < w && y + dy < h {
                img.put_pixel((x + dx) as u32, (y + dy) as u32, Rgb([210, 45, 45]));
            }
        }
    }
    // Simple 3x5 bitmap digits 0-9
    const FONT: [[u8; 5]; 10] = [
        [0b111, 0b101, 0b101, 0b101, 0b111],
        [0b010, 0b110, 0b010, 0b010, 0b111],
        [0b111, 0b001, 0b111, 0b100, 0b111],
        [0b111, 0b001, 0b111, 0b001, 0b111],
        [0b101, 0b101, 0b111, 0b001, 0b001],
        [0b111, 0b100, 0b111, 0b001, 0b111],
        [0b111, 0b100, 0b111, 0b101, 0b111],
        [0b111, 0b001, 0b001, 0b010, 0b010],
        [0b111, 0b101, 0b111, 0b101, 0b111],
        [0b111, 0b101, 0b111, 0b001, 0b111],
    ];
    for (ci, ch) in s.chars().enumerate() {
        let d = (ch as usize).saturating_sub('0' as usize).min(9);
        for ry in 0..5 {
            for rx in 0..3 {
                if ((FONT[d][ry] >> (2 - rx)) & 1) == 1 {
                    let px = x + 3 + ci * 6 + rx;
                    let py = y + 3 + ry;
                    if px < w && py < h {
                        img.put_pixel(px as u32, py as u32, Rgb([255, 255, 255]));
                    }
                }
            }
        }
    }
}

pub fn extract_free_photo_candidates(
    bytes: &[u8],
    path_ext: Option<&str>,
    threshold_bias_pct: f64,
    metrics: &PhotoMetrics,
    en: bool,
) -> Result<FreePhotoExtraction, String> {
    let gray = decode_photo_gray(bytes, path_ext, 600, en)?;
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let mut bin = adaptive_threshold(&gray, threshold_bias_pct);
    remove_ruled_lines_and_specks(w, h, &mut bin);

    // Connected components
    let mut visited = vec![false; w * h];
    let mut q = VecDeque::new();
    let mut comps: Vec<(usize, usize, usize, usize, usize)> = Vec::new();
    let min_area = ((w * h) / 4000).clamp(24, 150);

    for idx in 0..(w * h) {
        if bin[idx] != 0 || visited[idx] {
            continue;
        }
        visited[idx] = true;
        q.push_back(idx);
        let mut x0 = w;
        let mut y0 = h;
        let mut x1 = 0usize;
        let mut y1 = 0usize;
        let mut area = 0usize;
        while let Some(cur) = q.pop_front() {
            area += 1;
            let cx = cur % w;
            let cy = cur / w;
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx);
            y1 = y1.max(cy);
            for n in [
                (cx > 0).then(|| cur - 1),
                (cx + 1 < w).then(|| cur + 1),
                (cy > 0).then(|| cur - w),
                (cy + 1 < h).then(|| cur + w),
            ]
            .into_iter()
            .flatten()
            {
                if bin[n] == 0 && !visited[n] {
                    visited[n] = true;
                    q.push_back(n);
                }
            }
        }
        if area >= min_area {
            comps.push((x0, y0, x1, y1, area));
        }
    }

    if comps.is_empty() {
        return Err(if en {
            "No letter shapes detected in the photo."
        } else {
            "Tidak ada bentuk huruf yang terdeteksi pada foto."
        }
        .to_string());
    }

    // Merge dots/diacritics (small component directly above a larger component)
    let mut merged: Vec<Option<(usize, usize, usize, usize, usize)>> = comps.into_iter().map(Some).collect();
    for i in 0..merged.len() {
        let Some((ax0, ay0, ax1, ay1, a_area)) = merged[i] else { continue };
        let acx = (ax0 + ax1) / 2;
        let mut best_host: Option<(usize, usize)> = None;
        for j in 0..merged.len() {
            if i == j {
                continue;
            }
            let Some((bx0, by0, bx1, _by1, b_area)) = merged[j] else { continue };
            if a_area * 3 >= b_area {
                continue;
            }
            let bw = (bx1 - bx0).max(1);
            let above = ay1 <= by0 + bw / 2 && ay0 < by0;
            let x_near = acx + bw / 2 >= bx0 && acx <= bx1 + bw / 2;
            if above && x_near {
                let dist = by0.saturating_sub(ay1);
                if dist <= bw * 2 && best_host.map_or(true, |(_, bd)| dist < bd) {
                    best_host = Some((j, dist));
                }
            }
        }
        if let Some((hj, _)) = best_host {
            if let Some(host) = merged[hj].as_mut() {
                host.0 = host.0.min(ax0);
                host.1 = host.1.min(ay0);
                host.2 = host.2.max(ax1);
                host.3 = host.3.max(ay1);
                host.4 += a_area;
                merged[i] = None;
            }
        }
    }

    let mut boxes: Vec<(usize, usize, usize, usize)> = merged
        .into_iter()
        .flatten()
        .map(|(x0, y0, x1, y1, _)| (x0, y0, x1, y1))
        .collect();
    // Sort top-to-bottom bands then left-to-right
    boxes.sort_by(|a, b| {
        let ay = (a.1 + a.3) / 2;
        let by = (b.1 + b.3) / 2;
        let ah = (a.3 - a.1).max(20);
        if ay.abs_diff(by) > ah / 2 {
            ay.cmp(&by)
        } else {
            a.0.cmp(&b.0)
        }
    });

    // Build annotated image (max 1568 px long side)
    let mut rgb = DynamicImage::ImageLuma8(gray.clone()).to_rgb8();
    let mut candidates = Vec::with_capacity(boxes.len());

    for (idx, &(x0, y0, x1, y1)) in boxes.iter().enumerate() {
        let num = idx + 1;
        let pad = 6usize;
        let px0 = x0.saturating_sub(pad);
        let py0 = y0.saturating_sub(pad);
        let px1 = (x1 + pad).min(w.saturating_sub(1));
        let py1 = (y1 + pad).min(h.saturating_sub(1));
        let cw = px1 - px0 + 1;
        let ch = py1 - py0 + 1;

        let mut crop_bin = vec![255u8; cw * ch];
        for y in 0..ch {
            crop_bin[y * cw..(y + 1) * cw].copy_from_slice(&bin[(py0 + y) * w + px0..(py0 + y) * w + px1 + 1]);
        }

        let sub_gray = image::imageops::crop_imm(&gray, px0 as u32, py0 as u32, cw as u32, ch as u32).to_image();
        let mut bg_png_bytes = Vec::new();
        DynamicImage::ImageLuma8(sub_gray.clone())
            .write_to(&mut std::io::Cursor::new(&mut bg_png_bytes), ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let thumb = DynamicImage::ImageLuma8(sub_gray).resize(64, 72, image::imageops::FilterType::Triangle);
        let mut thumb_png_bytes = Vec::new();
        thumb
            .write_to(&mut std::io::Cursor::new(&mut thumb_png_bytes), ImageFormat::Png)
            .map_err(|e| e.to_string())?;

        let cleaned = CleanedPhoto {
            width: cw,
            height: ch,
            binary_luma: crop_bin,
            bg_png_bytes: bg_png_bytes.clone(),
            bg_width: cw as u32,
            bg_height: ch as u32,
            skew_deg: 0.0,
        };
        let glyph = trace_and_fit_to_metrics(&cleaned, LetterKind::Upper, metrics);

        draw_rect_outline(&mut rgb, px0, py0, px1, py1, Rgb([210, 45, 45]));
        draw_digit_badge(&mut rgb, px0, py0.saturating_sub(12), num);

        candidates.push(FreePhotoCandidate {
            index: num,
            bbox: (px0, py0, px1, py1),
            glyph,
            bg_png_bytes,
            bg_width: cw as u32,
            bg_height: ch as u32,
            thumb_png_bytes,
            guessed_char: String::new(),
            accepted: true,
        });
    }

    let dyn_rgb = DynamicImage::ImageRgb8(rgb);
    let long = w.max(h);
    let scaled = if long > 1568 {
        let s = 1568.0 / long as f64;
        dyn_rgb.resize(
            ((w as f64 * s).round() as u32).max(1),
            ((h as f64 * s).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        dyn_rgb
    };
    let mut annotated_png_bytes = Vec::new();
    scaled
        .write_to(&mut std::io::Cursor::new(&mut annotated_png_bytes), ImageFormat::Png)
        .map_err(|e| e.to_string())?;

    Ok(FreePhotoExtraction {
        annotated_png_bytes,
        candidates,
    })
}

/// Parse AI JSON `{ "1": "A", "2": "b" }` and validate single non-whitespace char + valid index.
pub fn parse_ai_char_guesses(raw: &str, max_index: usize) -> BTreeMap<usize, String> {
    let mut out = BTreeMap::new();
    let trimmed = raw.trim();
    let json_slice = if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            &trimmed[start..=end]
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_slice) else {
        return out;
    };
    let Some(map) = val.as_object() else {
        return out;
    };
    for (k, v) in map {
        let Ok(idx) = k.trim().parse::<usize>() else {
            continue;
        };
        if idx == 0 || idx > max_index {
            continue;
        }
        let Some(s) = v.as_str() else {
            continue;
        };
        let cs = s.trim();
        let mut chars = cs.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            if !ch.is_whitespace() {
                out.insert(idx, ch.to_string());
            }
        }
    }
    out
}
