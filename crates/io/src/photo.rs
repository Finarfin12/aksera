use font_editor_core::boolean::normalize_winding;
use font_editor_core::freehand::trace_bitmap;
use font_editor_core::{Glyph, Point};
use image::{DynamicImage, GenericImageView, GrayImage, ImageFormat};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LetterKind {
    Upper,
    Lower,
    Ascender,
    Descender,
    Digit,
    Punct,
}

impl LetterKind {
    pub fn guess_from_char(ch: Option<char>) -> Self {
        let Some(c) = ch else { return Self::Upper; };
        if c.is_ascii_uppercase() {
            Self::Upper
        } else if c.is_ascii_digit() {
            Self::Digit
        } else if matches!(c, 'b' | 'd' | 'f' | 'h' | 'k' | 'l' | 't') {
            Self::Ascender
        } else if matches!(c, 'g' | 'j' | 'p' | 'q' | 'y') {
            Self::Descender
        } else if c.is_ascii_lowercase() {
            Self::Lower
        } else {
            Self::Punct
        }
    }
}

#[derive(Debug, Clone)]
pub struct CleanedPhoto {
    pub width: usize,
    pub height: usize,
    /// Binary mask: 0 = ink (black), 255 = paper (white)
    pub binary_luma: Vec<u8>,
    /// Original cropped grayscale image (max 1024 px) for background reference
    pub bg_png_bytes: Vec<u8>,
    pub bg_width: u32,
    pub bg_height: u32,
    pub skew_deg: f64,
}

#[derive(Debug, Clone)]
pub struct PhotoMetrics {
    pub ascender: f64,
    pub cap_height: f64,
    pub x_height: f64,
    pub descender: f64,
}

pub fn check_supported_image_format(bytes: &[u8], path_ext: Option<&str>, en: bool) -> Result<ImageFormat, String> {
    if let Some(ext) = path_ext {
        let low = ext.to_ascii_lowercase();
        if matches!(low.as_str(), "heic" | "heif" | "avif" | "webp" | "raw" | "dng") {
            return Err(if en {
                "Unsupported image format. Please save as JPG or PNG first."
            } else {
                "Format gambar tidak didukung. Simpan sebagai JPG atau PNG terlebih dahulu."
            }
            .to_string());
        }
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if matches!(brand, b"heic" | b"heix" | b"hevc" | b"mif1" | b"avif") {
            return Err(if en {
                "Unsupported HEIC/AVIF image format. Please save as JPG first."
            } else {
                "Format HEIC/AVIF tidak didukung. Simpan sebagai JPG terlebih dahulu."
            }
            .to_string());
        }
    }
    let fmt = image::guess_format(bytes).map_err(|_| {
        if en {
            "Unsupported or unreadable image format. Save as JPG or PNG."
        } else {
            "Format gambar tidak didukung atau rusak. Simpan sebagai JPG atau PNG."
        }
        .to_string()
    })?;
    if !matches!(fmt, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err(if en {
            "Unsupported image format. Only PNG and JPG are supported."
        } else {
            "Format gambar tidak didukung. Hanya PNG dan JPG yang didukung."
        }
        .to_string());
    }
    Ok(fmt)
}

fn read_jpeg_exif_orientation(bytes: &[u8]) -> u16 {
    // Minimal JPEG APP1 EXIF Orientation tag (0x0112) reader
    if bytes.len() < 16 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return 1;
    }
    let mut pos = 2usize;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF {
            break;
        }
        let marker = bytes[pos + 1];
        pos += 2;
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if pos + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            break;
        }
        if marker == 0xE1 && seg_len > 14 && &bytes[pos + 2..pos + 8] == b"Exif\0\0" {
            let tiff = &bytes[pos + 8..pos + seg_len];
            if tiff.len() >= 8 {
                let le = &tiff[0..2] == b"II";
                let r16 = |o: usize| -> u16 {
                    if o + 2 > tiff.len() { return 0; }
                    if le { u16::from_le_bytes([tiff[o], tiff[o + 1]]) } else { u16::from_be_bytes([tiff[o], tiff[o + 1]]) }
                };
                let r32 = |o: usize| -> u32 {
                    if o + 4 > tiff.len() { return 0; }
                    if le { u32::from_le_bytes([tiff[o], tiff[o + 1], tiff[o + 2], tiff[o + 3]]) } else { u32::from_be_bytes([tiff[o], tiff[o + 1], tiff[o + 2], tiff[o + 3]]) }
                };
                let ifd0 = r32(4) as usize;
                if ifd0 + 2 <= tiff.len() {
                    let count = r16(ifd0) as usize;
                    for i in 0..count {
                        let e = ifd0 + 2 + i * 12;
                        if e + 12 > tiff.len() { break; }
                        if r16(e) == 0x0112 {
                            return r16(e + 8);
                        }
                    }
                }
            }
        }
        pos += seg_len;
    }
    1
}

fn apply_orientation(img: DynamicImage, orient: u16) -> DynamicImage {
    match orient {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

pub fn decode_photo_gray(
    bytes: &[u8],
    path_ext: Option<&str>,
    min_short_side: u32,
    en: bool,
) -> Result<GrayImage, String> {
    let fmt = check_supported_image_format(bytes, path_ext, en)?;
    let orient = if fmt == ImageFormat::Jpeg {
        read_jpeg_exif_orientation(bytes)
    } else {
        1
    };
    let mut img = image::load_from_memory_with_format(bytes, fmt).map_err(|e| {
        if en {
            format!("Failed to decode image: {e}")
        } else {
            format!("Gagal membaca gambar: {e}")
        }
    })?;
    img = apply_orientation(img, orient);
    let (w, h) = img.dimensions();
    if w.min(h) < min_short_side {
        return Err(if en {
            format!("Image is too small ({w}x{h}). Minimum short side is {min_short_side} px.")
        } else {
            format!("Foto terlalu kecil ({w}x{h}). Sisi pendek minimal {min_short_side} px.")
        });
    }
    // Downscale > 3000 px on long side (also safely handles > 40 MP photos)
    let long = w.max(h);
    if long > 3000 {
        let scale = 3000.0 / long as f64;
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        img = img.resize(nw, nh, image::imageops::FilterType::Triangle);
    }
    Ok(img.to_luma8())
}

fn check_brightness_and_blur(gray: &GrayImage, en: bool) -> Result<(), String> {
    let (w, h) = gray.dimensions();
    let raw = gray.as_raw();
    let n = raw.len() as f64;
    let mean = raw.iter().map(|&v| v as f64).sum::<f64>() / n.max(1.0);
    if mean < 24.0 {
        return Err(if en {
            "Photo is too dark. Retake with brighter lighting."
        } else {
            "Foto terlalu gelap. Ambil ulang dengan cahaya lebih terang."
        }
        .to_string());
    }
    // Laplacian variance on strided grid for speed
    let step = ((w.min(h) / 200).max(1)) as usize;
    let w_us = w as usize;
    let h_us = h as usize;
    let mut sum = 0.0;
    let mut sum_sq = 0.0;
    let mut cnt = 0usize;
    let mut y = 1usize;
    while y + 1 < h_us {
        let mut x = 1usize;
        while x + 1 < w_us {
            let c = raw[y * w_us + x] as f64;
            let lap = raw[(y - 1) * w_us + x] as f64
                + raw[(y + 1) * w_us + x] as f64
                + raw[y * w_us + (x - 1)] as f64
                + raw[y * w_us + (x + 1)] as f64
                - 4.0 * c;
            sum += lap;
            sum_sq += lap * lap;
            cnt += 1;
            x += step;
        }
        y += step;
    }
    if cnt > 0 {
        let m = sum / cnt as f64;
        let var = (sum_sq / cnt as f64) - m * m;
        if var < 4.0 {
            return Err(if en {
                "Photo is too blurry or flat. Retake in sharper focus."
            } else {
                "Foto terlalu buram atau datar. Ambil ulang dengan fokus lebih tajam."
            }
            .to_string());
        }
    }
    Ok(())
}

fn otsu_threshold(raw: &[u8]) -> f64 {
    let mut hist = [0u64; 256];
    for &v in raw {
        hist[v as usize] += 1;
    }
    let total = raw.len() as f64;
    let sum_all: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let mut sum_b = 0.0;
    let mut w_b = 0.0;
    let mut best_var = -1.0;
    let mut best_t = 128.0;
    for (t, &c) in hist.iter().enumerate() {
        w_b += c as f64;
        if w_b == 0.0 { continue; }
        let w_f = total - w_b;
        if w_f == 0.0 { break; }
        sum_b += t as f64 * c as f64;
        let m_b = sum_b / w_b;
        let m_f = (sum_all - sum_b) / w_f;
        let var = w_b * w_f * (m_b - m_f) * (m_b - m_f);
        if var > best_var {
            best_var = var;
            best_t = t as f64;
        }
    }
    best_t
}

/// Adaptive local thresholding via integral image (Bradley-Roth + Otsu floor).
pub fn adaptive_threshold(gray: &GrayImage, bias_pct: f64) -> Vec<u8> {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let raw = gray.as_raw();
    let otsu_floor = otsu_threshold(raw) * 0.85;
    let mut integ = vec![0u64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row_sum = 0u64;
        for x in 0..w {
            row_sum += raw[y * w + x] as u64;
            integ[(y + 1) * (w + 1) + (x + 1)] = integ[y * (w + 1) + (x + 1)] + row_sum;
        }
    }
    let rad = (w.min(h) / 10).clamp(24, 80);
    let factor = (1.0 - bias_pct / 100.0).clamp(0.55, 0.98);
    let mut out = vec![255u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(rad);
        let y1 = (y + rad + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(rad);
            let x1 = (x + rad + 1).min(w);
            let area = ((y1 - y0) * (x1 - x0)) as f64;
            let sum = integ[y1 * (w + 1) + x1] + integ[y0 * (w + 1) + x0]
                - integ[y0 * (w + 1) + x1]
                - integ[y1 * (w + 1) + x0];
            let local_mean = sum as f64 / area;
            let val = raw[y * w + x] as f64;
            let thresh = (local_mean * factor).max(otsu_floor);
            if val < thresh && val < 225.0 {
                out[y * w + x] = 0;
            }
        }
    }
    out
}

pub fn remove_ruled_lines_and_specks(w: usize, h: usize, bin: &mut [u8]) {
    // 1. Remove thin horizontal or tilted (-15..=+15 deg) ruled-paper lines,
    // including segments crossing glyph ink where vertical ink thickness <= 6 px.
    let mut thin_mask = vec![false; w * h];
    let mut thin_pts: Vec<(usize, usize)> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if bin[y * w + x] != 0 {
                continue;
            }
            let mut up = 0usize;
            while y > up && up < 7 && bin[(y - up - 1) * w + x] == 0 {
                up += 1;
            }
            let mut dn = 0usize;
            while y + dn + 1 < h && dn < 7 && bin[(y + dn + 1) * w + x] == 0 {
                dn += 1;
            }
            if up + dn + 1 <= 6 {
                thin_mask[y * w + x] = true;
                thin_pts.push((x, y));
            }
        }
    }

    // 1a. Detect horizontal/tilted lines via quantized (angle, y_intercept) accumulator on thin pixels.
    // A ruled line spans at least 55% of width and has >= 28% of width in thin pixels.
    if !thin_pts.is_empty() && w >= 32 {
        let min_span = (w * 55) / 100;
        let min_hits = (w * 28) / 100;
        let cx = w as f64 * 0.5;
        let mut to_erase = vec![false; w * h];
        for step_deg in -30..=30 {
            let deg = step_deg as f64 * 0.5;
            let slope = deg.to_radians().tan();
            let mut buckets: std::collections::HashMap<i32, (usize, usize, usize)> =
                std::collections::HashMap::new();
            for &(x, y) in &thin_pts {
                let y0 = (y as f64 - (x as f64 - cx) * slope).round() as i32;
                let entry = buckets.entry(y0).or_insert((0, w, 0));
                entry.0 += 1;
                entry.1 = entry.1.min(x);
                entry.2 = entry.2.max(x);
            }
            for (y0, (hits, min_x, max_x)) in buckets {
                if hits >= min_hits && max_x.saturating_sub(min_x) >= min_span {
                    for x in 0..w {
                        let yc = (y0 as f64 + (x as f64 - cx) * slope).round() as isize;
                        for dy in -3isize..=3 {
                            let yy = yc + dy;
                            if yy >= 0 && (yy as usize) < h {
                                let idx = yy as usize * w + x;
                                if thin_mask[idx] {
                                    to_erase[idx] = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        for i in 0..(w * h) {
            if to_erase[i] {
                bin[i] = 255;
            }
        }
    }

    // 2. Remove tiny isolated specks and thin ruled-line fragments via 4-connected BFS
    let min_area = ((w * h) / 1000).clamp(64, 400);
    let mut visited = vec![false; w * h];
    let mut q = VecDeque::new();
    let mut comps: Vec<(Vec<usize>, usize, usize, usize, usize)> = Vec::new();
    let mut max_area = 0usize;
    for idx in 0..(w * h) {
        if bin[idx] != 0 || visited[idx] {
            continue;
        }
        visited[idx] = true;
        q.push_back(idx);
        let mut comp = Vec::new();
        let mut x0 = w;
        let mut y0 = h;
        let mut x1 = 0usize;
        let mut y1 = 0usize;
        while let Some(cur) = q.pop_front() {
            comp.push(cur);
            let cx = cur % w;
            let cy = cur / w;
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx);
            y1 = y1.max(cy);
            let nbrs = [
                (cx > 0).then(|| cur - 1),
                (cx + 1 < w).then(|| cur + 1),
                (cy > 0).then(|| cur - w),
                (cy + 1 < h).then(|| cur + w),
            ];
            for n in nbrs.into_iter().flatten() {
                if bin[n] == 0 && !visited[n] {
                    visited[n] = true;
                    q.push_back(n);
                }
            }
        }
        max_area = max_area.max(comp.len());
        comps.push((comp, x0, y0, x1, y1));
    }
    let rel_min = (max_area / 25).max(min_area);
    for (comp, x0, y0, x1, y1) in comps {
        let cw = x1 - x0 + 1;
        let ch = y1 - y0 + 1;
        let is_thin_line = (ch <= 6 && cw >= 32) || (cw <= 6 && ch >= 32);
        if comp.len() < rel_min || is_thin_line {
            for p in comp {
                bin[p] = 255;
            }
        }
    }
}

fn rotate_binary(w: usize, h: usize, bin: &[u8], deg: f64) -> Vec<u8> {
    if deg.abs() < 0.25 {
        return bin.to_vec();
    }
    let rad = deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let cx = w as f64 * 0.5;
    let cy = h as f64 * 0.5;
    let mut out = vec![255u8; w * h];
    for y in 0..h {
        let dy = y as f64 - cy;
        for x in 0..w {
            let dx = x as f64 - cx;
            let sx = (cx + dx * cos_a + dy * sin_a).round() as isize;
            let sy = (cy - dx * sin_a + dy * cos_a).round() as isize;
            if sx >= 0 && sx < w as isize && sy >= 0 && sy < h as isize {
                out[y * w + x] = bin[sy as usize * w + sx as usize];
            }
        }
    }
    out
}

/// Detect skew angle (in -15..=15 deg) strictly from ruled paper lines (at least 2 long thin lines).
/// Returns None if no ruled lines are found (plain paper -> automatic rotation = 0 deg).
fn estimate_ruled_line_skew_deg(w: usize, h: usize, bin: &[u8]) -> Option<f64> {
    let mut thin_pts = Vec::new();
    let cx = w as f64 * 0.5;
    let cy = h as f64 * 0.5;
    let step_x = ((w / 320).max(1)) as usize;
    for y in 0..h {
        for x in (0..w).step_by(step_x) {
            if bin[y * w + x] != 0 {
                continue;
            }
            let mut up = 0usize;
            while y > up && up < 7 && bin[(y - up - 1) * w + x] == 0 {
                up += 1;
            }
            let mut dn = 0usize;
            while y + dn + 1 < h && dn < 7 && bin[(y + dn + 1) * w + x] == 0 {
                dn += 1;
            }
            if up + dn + 1 <= 6 {
                thin_pts.push((x as f64 - cx, y as f64 - cy));
            }
        }
    }
    let min_line_samples = ((w / step_x) * 35) / 100;
    if thin_pts.len() < min_line_samples * 2 {
        return None;
    }
    let dim = w + h;
    let half = dim as f64 * 0.5;
    let mut best_deg = 0.0;
    let mut best_score = 0.0;
    let mut best_line_count = 0usize;
    let mut step_idx = -30i32;
    while step_idx <= 30 {
        let deg = step_idx as f64 * 0.5;
        let rad = deg.to_radians();
        let sin_a = rad.sin();
        let cos_a = rad.cos();
        let mut rbins = vec![0u32; dim];
        for &(px, py) in &thin_pts {
            let ry = (half + px * sin_a + py * cos_a).round() as isize;
            if ry >= 0 && (ry as usize) < dim {
                rbins[ry as usize] += 1;
            }
        }
        // Group adjacent 3-pixel bands to count distinct long ruled lines
        let mut line_count = 0usize;
        let mut score = 0.0;
        let mut y = 1usize;
        while y + 1 < dim {
            let band = rbins[y - 1] + rbins[y] + rbins[y + 1];
            if band as usize >= min_line_samples {
                line_count += 1;
                score += (band as f64) * (band as f64);
                y += 12;
            } else {
                y += 1;
            }
        }
        if line_count >= 2 && score > best_score {
            best_score = score;
            best_deg = deg;
            best_line_count = line_count;
        }
        step_idx += 1;
    }
    if best_line_count >= 2 {
        Some(best_deg)
    } else {
        None
    }
}

pub fn crop_to_ink(w: usize, h: usize, bin: &[u8], pad: usize) -> Option<(usize, usize, Vec<u8>, (usize, usize, usize, usize))> {
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in 0..h {
        for x in 0..w {
            if bin[y * w + x] == 0 {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !found {
        return None;
    }
    let x0 = min_x.saturating_sub(pad);
    let y0 = min_y.saturating_sub(pad);
    let x1 = (max_x + 1 + pad).min(w);
    let y1 = (max_y + 1 + pad).min(h);
    let cw = x1 - x0;
    let ch = y1 - y0;
    let mut out = vec![255u8; cw * ch];
    for y in 0..ch {
        out[y * cw..(y + 1) * cw].copy_from_slice(&bin[(y0 + y) * w + x0..(y0 + y) * w + x1]);
    }
    Some((cw, ch, out, (x0, y0, cw, ch)))
}

pub fn clean_photo_gray(
    gray: &GrayImage,
    threshold_bias_pct: f64,
    deskew: bool,
    en: bool,
) -> Result<CleanedPhoto, String> {
    clean_photo_gray_with_rotation(gray, threshold_bias_pct, 0.0, deskew, en)
}

pub fn clean_photo_gray_with_rotation(
    gray: &GrayImage,
    threshold_bias_pct: f64,
    manual_rotate_deg: f64,
    auto_ruled_deskew: bool,
    en: bool,
) -> Result<CleanedPhoto, String> {
    check_brightness_and_blur(gray, en)?;
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let mut bin = adaptive_threshold(gray, threshold_bias_pct);
    let ruled_skew = if auto_ruled_deskew {
        estimate_ruled_line_skew_deg(w, h, &bin).unwrap_or(0.0)
    } else {
        0.0
    };
    if ruled_skew.abs() >= 0.25 {
        bin = rotate_binary(w, h, &bin, ruled_skew);
    }
    remove_ruled_lines_and_specks(w, h, &mut bin);
    let total_rot = ruled_skew + manual_rotate_deg;
    if manual_rotate_deg.abs() >= 0.25 {
        bin = rotate_binary(w, h, &bin, manual_rotate_deg);
    }
    let (cw, ch, cropped_bin, (cx0, cy0, crop_w, crop_h)) = crop_to_ink(w, h, &bin, 8).ok_or_else(|| {
        if en {
            "No letter ink detected in the photo."
        } else {
            "Tidak ada tinta huruf yang terdeteksi pada foto."
        }
        .to_string()
    })?;

    // Crop grayscale background (max 1024 px) for glyph background layer
    let sub = image::imageops::crop_imm(gray, cx0 as u32, cy0 as u32, crop_w as u32, crop_h as u32).to_image();
    let dyn_sub = DynamicImage::ImageLuma8(sub);
    let bg_img = if crop_w.max(crop_h) > 1024 {
        let s = 1024.0 / crop_w.max(crop_h) as f64;
        dyn_sub.resize(
            ((crop_w as f64 * s).round() as u32).max(1),
            ((crop_h as f64 * s).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        dyn_sub
    };
    let bg_width = bg_img.width();
    let bg_height = bg_img.height();
    let mut bg_png_bytes = Vec::new();
    bg_img
        .write_to(&mut std::io::Cursor::new(&mut bg_png_bytes), ImageFormat::Png)
        .map_err(|e| e.to_string())?;

    Ok(CleanedPhoto {
        width: cw,
        height: ch,
        binary_luma: cropped_bin,
        bg_png_bytes,
        bg_width,
        bg_height,
        skew_deg: total_rot,
    })
}

pub fn trace_and_fit_to_metrics(
    cleaned: &CleanedPhoto,
    kind: LetterKind,
    metrics: &PhotoMetrics,
) -> Glyph {
    let raw_contours = trace_bitmap(
        cleaned.width,
        cleaned.height,
        &cleaned.binary_luma,
        127,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    );
    let mut glyph = Glyph {
        contours: raw_contours,
        width: 600.0,
        ..Default::default()
    };
    normalize_winding(&mut glyph.contours);
    // Drop microscopic 1-pixel corner artifacts (< 0.05% of largest contour area)
    let max_abs_area = glyph
        .contours
        .iter()
        .map(|c| font_editor_core::boolean::contour_signed_area(c).abs())
        .fold(0.0f64, f64::max);
    if max_abs_area > 100.0 {
        let min_keep = (max_abs_area * 0.0005).max(25.0);
        glyph
            .contours
            .retain(|c| font_editor_core::boolean::contour_signed_area(c).abs() >= min_keep);
    }
    normalize_winding(&mut glyph.contours);

    let Some(rect) = glyph.bounds() else {
        return glyph;
    };
    let ink_h = (rect.y1 - rect.y0).max(1.0);
    let (target_y0, target_h) = match kind {
        LetterKind::Upper | LetterKind::Digit => (0.0, metrics.cap_height.max(400.0)),
        LetterKind::Lower | LetterKind::Punct => (0.0, metrics.x_height.max(300.0)),
        LetterKind::Ascender => (0.0, metrics.ascender.max(metrics.cap_height).max(450.0)),
        LetterKind::Descender => (
            metrics.descender.min(-150.0),
            (metrics.x_height - metrics.descender).max(450.0),
        ),
    };
    let scale = target_h / ink_h;
    let lsb = 50.0;
    for c in &mut glyph.contours {
        for n in &mut c.nodes {
            let nx = (n.p.x - rect.x0) * scale + lsb;
            let ny = (n.p.y - rect.y0) * scale + target_y0;
            n.p = Point::new(nx.round(), ny.round());
            n.incoming = n.incoming.map(|h| {
                Point::new(
                    ((h.x - rect.x0) * scale + lsb).round(),
                    ((h.y - rect.y0) * scale + target_y0).round(),
                )
            });
            n.outgoing = n.outgoing.map(|h| {
                Point::new(
                    ((h.x - rect.x0) * scale + lsb).round(),
                    ((h.y - rect.y0) * scale + target_y0).round(),
                )
            });
        }
    }
    normalize_winding(&mut glyph.contours);
    // Drop microscopic 1-pixel corner artifacts (< 0.05% of largest contour area)
    let max_abs_area = glyph
        .contours
        .iter()
        .map(|c| font_editor_core::boolean::contour_signed_area(c).abs())
        .fold(0.0f64, f64::max);
    if max_abs_area > 100.0 {
        let min_keep = (max_abs_area * 0.0005).max(25.0);
        glyph
            .contours
            .retain(|c| font_editor_core::boolean::contour_signed_area(c).abs() >= min_keep);
    }
    normalize_winding(&mut glyph.contours);
    if let Some(b) = glyph.bounds() {
        glyph.width = (b.x1 - b.x0 + 2.0 * lsb).round().max(100.0);
    }
    glyph
}

pub fn import_letter_photo_bytes(
    bytes: &[u8],
    path_ext: Option<&str>,
    threshold_bias_pct: f64,
    kind: LetterKind,
    metrics: &PhotoMetrics,
    en: bool,
) -> Result<(Glyph, CleanedPhoto), String> {
    import_letter_photo_bytes_with_rotation(bytes, path_ext, threshold_bias_pct, 0.0, true, kind, metrics, en)
}

pub fn import_letter_photo_bytes_with_rotation(
    bytes: &[u8],
    path_ext: Option<&str>,
    threshold_bias_pct: f64,
    manual_rotate_deg: f64,
    auto_ruled_deskew: bool,
    kind: LetterKind,
    metrics: &PhotoMetrics,
    en: bool,
) -> Result<(Glyph, CleanedPhoto), String> {
    let gray = decode_photo_gray(bytes, path_ext, 600, en)?;
    let cleaned = clean_photo_gray_with_rotation(
        &gray,
        threshold_bias_pct,
        manual_rotate_deg,
        auto_ruled_deskew,
        en,
    )?;
    let glyph = trace_and_fit_to_metrics(&cleaned, kind, metrics);
    if glyph.contours.is_empty() {
        return Err(if en {
            "No closed letter shapes could be traced."
        } else {
            "Tidak ada bentuk huruf tertutup yang dapat dijiplak."
        }
        .to_string());
    }
    Ok((glyph, cleaned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_core::boolean::{check_winding_ok, contour_to_bezpath};
    use font_editor_core::{kurbo, rectangle, Shape};
    use image::Luma;
    use kurbo::BezPath;
    use std::time::Instant;

    fn rasterize_glyph(g: &Glyph, w: usize, h: usize, pad: f64) -> Vec<bool> {
        let mut out = vec![false; w * h];
        let Some(rect) = g.bounds() else { return out; };
        let bw = (rect.x1 - rect.x0).max(1.0);
        let bh = (rect.y1 - rect.y0).max(1.0);
        let scale = ((w as f64 - 2.0 * pad) / bw).min((h as f64 - 2.0 * pad) / bh);
        let ox = (w as f64 - bw * scale) * 0.5 - rect.x0 * scale;
        let oy = (h as f64 - bh * scale) * 0.5 - rect.y0 * scale;
        let paths: Vec<BezPath> = g.contours.iter().map(contour_to_bezpath).collect();
        for y in 0..h {
            let gy = (h as f64 - 1.0 - y as f64 - oy) / scale;
            for x in 0..w {
                let gx = (x as f64 - ox) / scale;
                let mut winding = 0i32;
                for p in &paths {
                    winding += p.winding((gx, gy).into());
                }
                if winding != 0 {
                    out[y * w + x] = true;
                }
            }
        }
        out
    }

    fn poly(pts: &[(f64, f64)]) -> font_editor_core::Contour {
        font_editor_core::Contour {
            closed: true,
            nodes: pts
                .iter()
                .map(|&(x, y)| font_editor_core::Node::corner(Point::new(x, y)))
                .collect(),
        }
    }

    fn glyph_from_union(parts: &[font_editor_core::Contour], holes: &[font_editor_core::Contour]) -> Glyph {
        let mut cur = vec![parts[0].clone()];
        for p in &parts[1..] {
            if let Ok(u) = font_editor_core::boolean::boolean_op(&cur, std::slice::from_ref(p), font_editor_core::boolean::BoolOp::Union) {
                cur = u;
            }
        }
        for h in holes {
            if let Ok(d) = font_editor_core::boolean::boolean_op(&cur, std::slice::from_ref(h), font_editor_core::boolean::BoolOp::Difference) {
                cur = d;
            }
        }
        normalize_winding(&mut cur);
        Glyph {
            width: 600.0,
            contours: cur,
            ..Default::default()
        }
    }

    fn make_synthetic_glyphs() -> Vec<(&'static str, Glyph)> {
        let mut list = Vec::new();

        // 1. ZZ_O (hole)
        list.push(("ZZ_O", glyph_from_union(
            &[font_editor_core::ellipse((60.0, 0.0).into(), (540.0, 700.0).into())],
            &[font_editor_core::ellipse((165.0, 105.0).into(), (435.0, 595.0).into())],
        )));

        // 2. ZZ_B (2 holes)
        list.push(("ZZ_B", glyph_from_union(
            &[
                rectangle((70.0, 0.0).into(), (280.0, 700.0).into()),
                font_editor_core::ellipse((170.0, 340.0).into(), (510.0, 700.0).into()),
                font_editor_core::ellipse((170.0, 0.0).into(), (530.0, 380.0).into()),
            ],
            &[
                font_editor_core::ellipse((170.0, 420.0).into(), (410.0, 610.0).into()),
                font_editor_core::ellipse((170.0, 90.0).into(), (430.0, 300.0).into()),
            ],
        )));

        // 3. ZZ_D (1 hole)
        list.push(("ZZ_D", glyph_from_union(
            &[
                rectangle((70.0, 0.0).into(), (300.0, 700.0).into()),
                font_editor_core::ellipse((120.0, 0.0).into(), (540.0, 700.0).into()),
            ],
            &[
                rectangle((170.0, 100.0).into(), (290.0, 600.0).into()),
                font_editor_core::ellipse((200.0, 100.0).into(), (435.0, 600.0).into()),
            ],
        )));

        // 4. ZZ_P (1 hole)
        list.push(("ZZ_P", glyph_from_union(
            &[
                rectangle((80.0, 0.0).into(), (180.0, 700.0).into()),
                rectangle((140.0, 310.0).into(), (360.0, 700.0).into()),
                font_editor_core::ellipse((200.0, 310.0).into(), (520.0, 700.0).into()),
            ],
            &[font_editor_core::ellipse((180.0, 405.0).into(), (420.0, 605.0).into())],
        )));

        // 5. ZZ_R (1 hole + leg)
        list.push(("ZZ_R", glyph_from_union(
            &[
                rectangle((80.0, 0.0).into(), (180.0, 700.0).into()),
                rectangle((140.0, 310.0).into(), (350.0, 700.0).into()),
                font_editor_core::ellipse((200.0, 310.0).into(), (520.0, 700.0).into()),
                poly(&[(280.0, 350.0), (390.0, 350.0), (530.0, 0.0), (420.0, 0.0)]),
            ],
            &[font_editor_core::ellipse((180.0, 405.0).into(), (420.0, 605.0).into())],
        )));

        // 6. ZZ_Q (1 hole + tail)
        list.push(("ZZ_Q", glyph_from_union(
            &[
                font_editor_core::ellipse((60.0, 40.0).into(), (540.0, 700.0).into()),
                poly(&[(330.0, 170.0), (410.0, 210.0), (550.0, -20.0), (460.0, -20.0)]),
            ],
            &[font_editor_core::ellipse((165.0, 145.0).into(), (435.0, 595.0).into())],
        )));

        // 7. ZZ_8 (2 holes)
        list.push(("ZZ_8", glyph_from_union(
            &[
                font_editor_core::ellipse((100.0, 330.0).into(), (500.0, 700.0).into()),
                font_editor_core::ellipse((75.0, 0.0).into(), (525.0, 380.0).into()),
            ],
            &[
                font_editor_core::ellipse((195.0, 415.0).into(), (405.0, 610.0).into()),
                font_editor_core::ellipse((175.0, 90.0).into(), (425.0, 295.0).into()),
            ],
        )));

        // 8. ZZ_A (1 hole)
        list.push(("ZZ_A", glyph_from_union(
            &[
                poly(&[(50.0, 0.0), (245.0, 700.0), (355.0, 700.0), (550.0, 0.0), (440.0, 0.0), (300.0, 540.0), (160.0, 0.0)]),
                rectangle((170.0, 190.0).into(), (430.0, 285.0).into()),
            ],
            &[],
        )));

        // 9. ZZ_C
        list.push(("ZZ_C", glyph_from_union(
            &[font_editor_core::ellipse((60.0, 0.0).into(), (540.0, 700.0).into())],
            &[
                font_editor_core::ellipse((165.0, 105.0).into(), (450.0, 595.0).into()),
                rectangle((320.0, 220.0).into(), (560.0, 480.0).into()),
            ],
        )));

        // 10. ZZ_E
        list.push(("ZZ_E", glyph_from_union(
            &[
                rectangle((90.0, 0.0).into(), (195.0, 700.0).into()),
                rectangle((90.0, 595.0).into(), (490.0, 700.0).into()),
                rectangle((90.0, 310.0).into(), (440.0, 410.0).into()),
                rectangle((90.0, 0.0).into(), (500.0, 105.0).into()),
            ],
            &[],
        )));

        // 11. ZZ_F
        list.push(("ZZ_F", glyph_from_union(
            &[
                rectangle((90.0, 0.0).into(), (195.0, 700.0).into()),
                rectangle((90.0, 595.0).into(), (490.0, 700.0).into()),
                rectangle((90.0, 310.0).into(), (440.0, 410.0).into()),
            ],
            &[],
        )));

        // 12. ZZ_H
        list.push(("ZZ_H", glyph_from_union(
            &[
                rectangle((80.0, 0.0).into(), (185.0, 700.0).into()),
                rectangle((415.0, 0.0).into(), (520.0, 700.0).into()),
                rectangle((170.0, 305.0).into(), (430.0, 405.0).into()),
            ],
            &[],
        )));

        // 13. ZZ_I
        list.push(("ZZ_I", glyph_from_union(
            &[
                rectangle((245.0, 0.0).into(), (355.0, 700.0).into()),
                rectangle((140.0, 600.0).into(), (460.0, 700.0).into()),
                rectangle((140.0, 0.0).into(), (460.0, 100.0).into()),
            ],
            &[],
        )));

        // 14. ZZ_K
        list.push(("ZZ_K", glyph_from_union(
            &[
                rectangle((80.0, 0.0).into(), (185.0, 700.0).into()),
                poly(&[(180.0, 320.0), (180.0, 440.0), (430.0, 700.0), (540.0, 700.0)]),
                poly(&[(240.0, 380.0), (330.0, 420.0), (540.0, 0.0), (420.0, 0.0)]),
            ],
            &[],
        )));

        // 15. ZZ_L
        list.push(("ZZ_L", glyph_from_union(
            &[
                rectangle((90.0, 0.0).into(), (195.0, 700.0).into()),
                rectangle((90.0, 0.0).into(), (490.0, 105.0).into()),
            ],
            &[],
        )));

        // 16. ZZ_M
        list.push(("ZZ_M", glyph_from_union(
            &[
                rectangle((60.0, 0.0).into(), (160.0, 700.0).into()),
                rectangle((440.0, 0.0).into(), (540.0, 700.0).into()),
                poly(&[(60.0, 700.0), (170.0, 700.0), (330.0, 220.0), (260.0, 220.0)]),
                poly(&[(540.0, 700.0), (430.0, 700.0), (270.0, 220.0), (340.0, 220.0)]),
            ],
            &[],
        )));

        // 17. ZZ_N
        list.push(("ZZ_N", glyph_from_union(
            &[
                rectangle((80.0, 0.0).into(), (180.0, 700.0).into()),
                rectangle((420.0, 0.0).into(), (520.0, 700.0).into()),
                poly(&[(80.0, 700.0), (185.0, 700.0), (520.0, 0.0), (415.0, 0.0)]),
            ],
            &[],
        )));

        // 18. ZZ_T
        list.push(("ZZ_T", glyph_from_union(
            &[
                rectangle((60.0, 595.0).into(), (540.0, 700.0).into()),
                rectangle((245.0, 0.0).into(), (355.0, 610.0).into()),
            ],
            &[],
        )));

        // 19. ZZ_U
        list.push(("ZZ_U", glyph_from_union(
            &[
                rectangle((80.0, 220.0).into(), (185.0, 700.0).into()),
                rectangle((415.0, 220.0).into(), (520.0, 700.0).into()),
                font_editor_core::ellipse((80.0, 0.0).into(), (520.0, 440.0).into()),
            ],
            &[
                font_editor_core::ellipse((185.0, 105.0).into(), (415.0, 350.0).into()),
                rectangle((185.0, 220.0).into(), (415.0, 700.0).into()),
            ],
        )));

        // 20. ZZ_X
        list.push(("ZZ_X", glyph_from_union(
            &[
                poly(&[(70.0, 700.0), (190.0, 700.0), (530.0, 0.0), (410.0, 0.0)]),
                poly(&[(410.0, 700.0), (530.0, 700.0), (190.0, 0.0), (70.0, 0.0)]),
            ],
            &[],
        )));

        list
    }

    fn rotate_glyph(g: &Glyph, deg: f64) -> Glyph {
        if deg.abs() < 1e-6 {
            return g.clone();
        }
        // In screen Y-down photo synthesis, sx = cx + dx*cos + dy*sin rotates glyph CW by `deg` on screen,
        // which corresponds to CCW/CW in Y-up: (x', y') around center (300, 350) by +deg.
        let rad = deg.to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let cx = 300.0;
        let cy = 350.0;
        let rot_pt = |p: Point| -> Point {
            let dx = p.x - cx;
            let dy = p.y - cy;
            Point::new(cx + dx * cos_a - dy * sin_a, cy + dx * sin_a + dy * cos_a)
        };
        let mut out = g.clone();
        for c in &mut out.contours {
            for n in &mut c.nodes {
                n.p = rot_pt(n.p);
                n.incoming = n.incoming.map(rot_pt);
                n.outgoing = n.outgoing.map(rot_pt);
            }
        }
        out
    }

    fn synthesize_photo_jpeg(g: &Glyph, idx: usize, ruled_paper: bool) -> Vec<u8> {
        let size = 640usize;
        let mask = rasterize_glyph(g, size, size, 120.0);
        let mut img = GrayImage::from_pixel(size as u32, size as u32, Luma([240u8]));
        let angle = ((idx as f64 % 5.0) - 2.0) * 3.5; // -7..+7 deg
        let rad = angle.to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let cx = size as f64 * 0.5;
        let cy = size as f64 * 0.5;
        for y in 0..size {
            for x in 0..size {
                let dx = x as f64 - cx;
                let dy = y as f64 - cy;
                let sx = (cx + dx * cos_a + dy * sin_a).round() as isize;
                let sy = (cy - dx * sin_a + dy * cos_a).round() as isize;
                let is_ink = sx >= 0 && sx < size as isize && sy >= 0 && sy < size as isize
                    && mask[sy as usize * size + sx as usize];
                let light_bias = ((x as f64 / size as f64) * 36.0 - 18.0) as i32;
                let ruled = ruled_paper && sy >= 0 && (sy as usize) % 90 < 2;
                let mut val = if is_ink {
                    30 + light_bias
                } else if ruled {
                    125 + light_bias
                } else {
                    235 + light_bias
                };
                val = val.clamp(0, 255);
                img.put_pixel(x as u32, y as u32, Luma([val as u8]));
            }
        }
        let blurred = image::imageops::blur(&img, 1.0);
        let mut jpg = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 75);
        enc.encode_image(&DynamicImage::ImageLuma8(blurred)).unwrap();
        jpg
    }

    #[test]
    fn t184_gate_a2_0_trace_benchmark() {
        let glyphs = make_synthetic_glyphs();
        let metrics = PhotoMetrics {
            ascender: 800.0,
            cap_height: 700.0,
            x_height: 500.0,
            descender: -200.0,
        };
        let mut total_trace_iou = 0.0;
        let mut total_ms = 0.0;
        let mut plain_manual_iou = 0.0;
        let mut plain_count = 0usize;
        let mut ruled_max_err = 0.0f64;

        println!("| Photo | Paper | Angle | AutoDeskew | TraceIoU | ManualIoU | Closed | Winding | Time(ms) |");
        println!("|---|---|---|---|---|---|---|---|---|");
        for (idx, (name, orig)) in glyphs.iter().enumerate() {
            let ruled = idx % 2 == 0;
            let angle = ((idx as f64 % 5.0) - 2.0) * 3.5;
            let jpg = synthesize_photo_jpeg(orig, idx, ruled);

            // 1. Run pipeline with ruled-line auto-deskew (on plain paper, auto-deskew = 0.0)
            let t0 = Instant::now();
            let (traced_auto, cleaned_auto) = import_letter_photo_bytes_with_rotation(
                &jpg,
                Some("jpg"),
                14.0,
                0.0,
                true,
                LetterKind::Upper,
                &metrics,
                false,
            )
            .unwrap();
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let all_closed = traced_auto.contours.iter().all(|c| c.closed);
            let winding_ok = check_winding_ok(&traced_auto.contours);
            if !winding_ok {
                for (ci, c) in traced_auto.contours.iter().enumerate() {
                    println!("DEBUG {name} c{ci}: nodes={} area={:.2}", c.nodes.len(), font_editor_core::boolean::contour_signed_area(c));
                }
            }
            assert!(all_closed, "{name} not closed");
            assert!(winding_ok, "{name} bad winding");

            if ruled {
                let err = (angle + cleaned_auto.skew_deg).abs();
                ruled_max_err = ruled_max_err.max(err);
                assert!(err <= 1.0, "{name} ruled deskew err={err:.2} (angle={angle}, deskew={})", cleaned_auto.skew_deg);
            } else {
                assert_eq!(cleaned_auto.skew_deg, 0.0, "{name} plain paper rotated by {}", cleaned_auto.skew_deg);
            }

            // Compare traced output against reference with the same net rotation
            let net_rot = angle + cleaned_auto.skew_deg;
            let orig_ref = rotate_glyph(orig, -net_rot);
            let r_orig_ref = rasterize_glyph(&orig_ref, 128, 128, 12.0);
            let r_traced = rasterize_glyph(&traced_auto, 128, 128, 12.0);
            let inter = r_orig_ref.iter().zip(&r_traced).filter(|&(a, b)| *a && *b).count() as f64;
            let union = r_orig_ref.iter().zip(&r_traced).filter(|&(a, b)| *a || *b).count() as f64;
            let trace_iou = if union > 0.0 { inter / union } else { 0.0 };
            total_trace_iou += trace_iou;
            total_ms += ms;

            // 3. Measure manual Rotate slider on plain paper
            let manual_iou_str = if !ruled {
                let (traced_manual, _) = import_letter_photo_bytes_with_rotation(
                    &jpg,
                    Some("jpg"),
                    14.0,
                    -angle,
                    false,
                    LetterKind::Upper,
                    &metrics,
                    false,
                )
                .unwrap();
                let r_orig = rasterize_glyph(orig, 128, 128, 12.0);
                let r_man = rasterize_glyph(&traced_manual, 128, 128, 12.0);
                let mi = r_orig.iter().zip(&r_man).filter(|&(a, b)| *a && *b).count() as f64;
                let mu = r_orig.iter().zip(&r_man).filter(|&(a, b)| *a || *b).count() as f64;
                let iou = if mu > 0.0 { mi / mu } else { 0.0 };
                plain_manual_iou += iou;
                plain_count += 1;
                format!("{iou:.4}")
            } else {
                "-".to_string()
            };

            let paper_lbl = if ruled { "ruled" } else { "plain" };
            println!(
                "| {name} | {paper_lbl} | {angle:+.1} | {:+.1} | {trace_iou:.4} | {manual_iou_str} | {all_closed} | {winding_ok} | {ms:.1} |",
                cleaned_auto.skew_deg
            );
        }

        let avg_trace_iou = total_trace_iou / glyphs.len() as f64;
        let avg_manual_iou = plain_manual_iou / plain_count as f64;
        let avg_ms = total_ms / glyphs.len() as f64;
        println!(
            "AVG_TRACE_IOU={avg_trace_iou:.4} AVG_PLAIN_MANUAL_IOU={avg_manual_iou:.4} RULED_MAX_ERR={ruled_max_err:.2} AVG_MS={avg_ms:.1}"
        );
        assert!(avg_trace_iou >= 0.95, "avg_trace_iou={avg_trace_iou:.4}");
        assert!(avg_manual_iou >= 0.95, "avg_manual_iou={avg_manual_iou:.4}");
        if !cfg!(debug_assertions) {
            assert!(avg_ms <= 200.0, "avg_ms={avg_ms:.1}");
        }
    }

    #[test]
    fn ruled_line_crossing_glyph_leaves_no_thin_contour_and_preserves_iou() {
        let glyphs = make_synthetic_glyphs();
        let (_, orig) = glyphs.iter().find(|(n, _)| *n == "ZZ_A").expect("ZZ_A glyph");
        let metrics = PhotoMetrics {
            ascender: 800.0,
            cap_height: 700.0,
            x_height: 500.0,
            descender: -200.0,
        };

        // Render A with a tilted (~3 deg) ruled line crossing right through both legs and crossbar
        let size = 640usize;
        let mut img = image::GrayImage::from_pixel(size as u32, size as u32, image::Luma([242u8]));
        let r_orig = rasterize_glyph(orig, size, size, 120.0);
        for y in 0..size {
            for x in 0..size {
                if r_orig[y * size + x] {
                    img.put_pixel(x as u32, y as u32, image::Luma([26u8]));
                }
            }
        }
        // Draw a single tilted 2-px ruled line crossing the middle of 'A' (y ~ 340, ~3 deg)
        let slope = 3.0_f64.to_radians().tan();
        for x in 0..size {
            let yc = (340.0 + (x as f64 - 320.0) * slope).round() as isize;
            for dy in 0..=1isize {
                let yy = yc + dy;
                if yy >= 0 && yy < size as isize {
                    let cur = img.get_pixel(x as u32, yy as u32).0[0];
                    img.put_pixel(x as u32, yy as u32, image::Luma([cur.min(72)]));
                }
            }
        }
        let mut jpg = Vec::new();
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut std::io::Cursor::new(&mut jpg), ImageFormat::Jpeg)
            .unwrap();

        let (traced, cleaned) = import_letter_photo_bytes(
            &jpg,
            Some("jpg"),
            0.0,
            LetterKind::Upper,
            &metrics,
            false,
        )
        .unwrap();

        for (ci, c) in traced.contours.iter().enumerate() {
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for pt in &c.nodes {
                min_x = min_x.min(pt.p.x);
                max_x = max_x.max(pt.p.x);
                min_y = min_y.min(pt.p.y);
                max_y = max_y.max(pt.p.y);
            }
            let cw = (max_x - min_x).abs();
            let ch = (max_y - min_y).abs();
            let ratio = cw.max(ch) / cw.min(ch).max(1.0);
            assert!(
                ratio <= 20.0,
                "contour {ci} looks like a leftover ruled line (w={cw:.1}, h={ch:.1}, ratio={ratio:.1})"
            );
        }

        let orig_ref = rotate_glyph(orig, -cleaned.skew_deg);
        let r_ref = rasterize_glyph(&orig_ref, 128, 128, 12.0);
        let r_tr = rasterize_glyph(&traced, 128, 128, 12.0);
        let inter = r_ref.iter().zip(&r_tr).filter(|&(a, b)| *a && *b).count() as f64;
        let union = r_ref.iter().zip(&r_tr).filter(|&(a, b)| *a || *b).count() as f64;
        let iou = if union > 0.0 { inter / union } else { 0.0 };
        assert!(iou >= 0.95, "IoU with crossing ruled line too low: {iou:.4}");
    }
}
