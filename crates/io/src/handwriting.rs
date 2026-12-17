use crate::photo::{
    adaptive_threshold, check_supported_image_format, decode_photo_gray,
    remove_ruled_lines_and_specks, trace_and_fit_to_metrics, CleanedPhoto, LetterKind, PhotoMetrics,
};
use font_editor_core::boolean::{contour_signed_area, normalize_winding};
use font_editor_core::freehand::trace_bitmap;
use font_editor_core::{Glyph, Point};
use image::{DynamicImage, GrayImage, ImageFormat, Luma};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaperSize {
    A4,
    Letter,
}

impl PaperSize {
    pub fn dimensions_pt(self) -> (f64, f64) {
        match self {
            Self::A4 => (595.0, 842.0),
            Self::Letter => (612.0, 792.0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetBoxLayout {
    pub index: usize,
    pub glyph_name: String,
    pub label: String,
    pub x: f64,
    pub y_top: f64,
    pub w: f64,
    pub h: f64,
    pub baseline_y_top: f64,
    pub x_height_y_top: f64,
    pub cap_y_top: f64,
    pub descender_y_top: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetPageLayout {
    pub page_num: usize,
    pub total_pages: usize,
    pub boxes: Vec<SheetBoxLayout>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetLayout {
    pub sheet_id: u8,
    pub id_str: String,
    pub paper: PaperSize,
    pub page_w: f64,
    pub page_h: f64,
    /// Ideal corner marker centers in top-down page coordinates: [TL, TR, BR, BL]
    pub markers: [(f64, f64); 4],
    pub strip_y_top: f64,
    pub strip_x0: f64,
    pub strip_step: f64,
    pub pages: Vec<SheetPageLayout>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxImportStatus {
    Ready,
    Empty,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct ImportedSheetBox {
    pub glyph_name: String,
    pub label: String,
    pub status: BoxImportStatus,
    pub already_populated: bool,
    pub selected: bool,
    pub glyph: Option<Glyph>,
    pub bg_png_bytes: Vec<u8>,
    pub bg_width: u32,
    pub bg_height: u32,
    pub thumb_png_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ImportedSheetPage {
    pub sheet_id: u8,
    pub id_str: String,
    pub page_num: usize,
    pub total_pages: usize,
    pub boxes: Vec<ImportedSheetBox>,
}

fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let c = if ch.is_ascii() && !ch.is_control() { ch } else { '?' };
        match c {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            _ => out.push(c),
        }
    }
    out
}

/// Generate a vector PDF handwriting sheet (6x7 grid per page, corner markers, 12-dot strip)
/// and matching JSON layout in `out_dir`.
pub fn generate_handwriting_sheet(
    sheet_id: u8,
    id_str: &str,
    paper: PaperSize,
    glyphs: &[(String, String)],
    metrics: &PhotoMetrics,
    out_dir: &Path,
) -> Result<(PathBuf, PathBuf, SheetLayout), String> {
    if glyphs.is_empty() {
        return Err("No glyphs selected for handwriting sheet.".to_string());
    }
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let (page_w, page_h) = paper.dimensions_pt();
    let margin_x = 42.0;
    let margin_top = 56.0;
    let margin_bottom = 52.0;
    let cols = 6usize;
    let rows = 7usize;
    let per_page = cols * rows;
    let gap_x = 8.0;
    let gap_y = 8.0;
    let box_w = (page_w - 2.0 * margin_x - (cols as f64 - 1.0) * gap_x) / cols as f64;
    let box_h = (page_h - margin_top - margin_bottom - (rows as f64 - 1.0) * gap_y) / rows as f64;

    let markers = [
        (24.0, 24.0),
        (page_w - 24.0, 24.0),
        (page_w - 24.0, page_h - 24.0),
        (24.0, page_h - 24.0),
    ];
    let strip_y_top = page_h - 24.0;
    let strip_x0 = page_w * 0.5 - 5.5 * 14.0;
    let strip_step = 14.0;

    let total_span = (metrics.ascender - metrics.descender).max(800.0);
    let inner_top_pad = box_h * 0.14;
    let inner_bot_pad = box_h * 0.10;
    let inner_h = box_h - inner_top_pad - inner_bot_pad;
    let asc_frac = (metrics.ascender - metrics.cap_height).max(0.0) / total_span;
    let cap_frac = (metrics.ascender - metrics.cap_height).max(0.0) / total_span;
    let xh_frac = (metrics.ascender - metrics.x_height).max(0.0) / total_span;
    let base_frac = metrics.ascender / total_span;
    let desc_frac = (metrics.ascender - metrics.descender) / total_span;
    let _ = asc_frac;

    let total_pages = (glyphs.len() + per_page - 1) / per_page;
    let mut pages = Vec::with_capacity(total_pages);
    let mut page_streams = Vec::with_capacity(total_pages);

    for p_idx in 0..total_pages {
        let page_num = p_idx + 1;
        let slice_start = p_idx * per_page;
        let slice_end = (slice_start + per_page).min(glyphs.len());
        let mut boxes = Vec::new();
        let mut stream = String::new();

        // 4 solid black corner markers (18x18 pt)
        stream.push_str("0 0 0 rg\n");
        for &(mx, my_top) in &markers {
            let py = page_h - my_top - 9.0;
            stream.push_str(&format!("{:.2} {:.2} 18.00 18.00 re f\n", mx - 9.0, py));
        }

        // Header text
        stream.push_str(&format!(
            "BT /F1 9 Tf 0.25 0.25 0.25 rg {:.2} {:.2} Td (Aksera \\267 {} \\267 {}/{}) Tj ET\n",
            margin_x,
            page_h - 30.0,
            pdf_escape(id_str),
            page_num,
            total_pages
        ));

        for (local_i, (gname, label)) in glyphs[slice_start..slice_end].iter().enumerate() {
            let r = local_i / cols;
            let c = local_i % cols;
            let bx = margin_x + c as f64 * (box_w + gap_x);
            let by_top = margin_top + r as f64 * (box_h + gap_y);
            let py_bot = page_h - (by_top + box_h);

            let cap_y_top = by_top + inner_top_pad + cap_frac * inner_h;
            let xh_y_top = by_top + inner_top_pad + xh_frac * inner_h;
            let base_y_top = by_top + inner_top_pad + base_frac * inner_h;
            let desc_y_top = by_top + inner_top_pad + desc_frac * inner_h;

            // Light gray guidelines inside box
            stream.push_str("0.82 0.82 0.82 RG 0.5 w\n");
            for gy_top in [cap_y_top, xh_y_top, base_y_top, desc_y_top] {
                let gy_pdf = page_h - gy_top;
                stream.push_str(&format!(
                    "{:.2} {:.2} m {:.2} {:.2} l S\n",
                    bx + 2.0,
                    gy_pdf,
                    bx + box_w - 2.0,
                    gy_pdf
                ));
            }

            // Box border
            stream.push_str("0.45 0.45 0.45 RG 0.7 w\n");
            stream.push_str(&format!("{bx:.2} {py_bot:.2} {box_w:.2} {box_h:.2} re S\n"));

            // Corner label
            let disp_label = if label.is_ascii() && !label.is_empty() {
                label.clone()
            } else {
                gname.clone()
            };
            stream.push_str(&format!(
                "BT /F1 8 Tf 0.40 0.40 0.40 rg {:.2} {:.2} Td ({}) Tj ET\n",
                bx + 3.0,
                page_h - by_top - 10.0,
                pdf_escape(&disp_label)
            ));

            boxes.push(SheetBoxLayout {
                index: slice_start + local_i,
                glyph_name: gname.clone(),
                label: disp_label,
                x: bx,
                y_top: by_top,
                w: box_w,
                h: box_h,
                baseline_y_top: base_y_top,
                x_height_y_top: xh_y_top,
                cap_y_top,
                descender_y_top: desc_y_top,
            });
        }

        // 12-dot strip at bottom: 8 bits sheet_id + 4 bits page_num (1..=15)
        let code: u16 = ((sheet_id as u16) << 4) | ((page_num as u16) & 0x0F);
        for bit in 0..12 {
            let set = ((code >> (11 - bit)) & 1) == 1;
            let dx = strip_x0 + bit as f64 * strip_step;
            let dy_pdf = page_h - strip_y_top;
            if set {
                stream.push_str(&format!(
                    "0 0 0 rg {:.2} {:.2} 6.00 6.00 re f\n",
                    dx - 3.0,
                    dy_pdf - 3.0
                ));
            } else {
                stream.push_str(&format!(
                    "0.75 0.75 0.75 RG 0.5 w {:.2} {:.2} 6.00 6.00 re S\n",
                    dx - 3.0,
                    dy_pdf - 3.0
                ));
            }
        }

        pages.push(SheetPageLayout {
            page_num,
            total_pages,
            boxes,
        });
        page_streams.push(stream);
    }

    let pdf_bytes = build_minimal_pdf(page_w, page_h, &page_streams);
    let pdf_path = out_dir.join(format!("lembar-{id_str}.pdf"));
    let json_path = out_dir.join(format!("lembar-{id_str}.json"));
    fs::write(&pdf_path, pdf_bytes).map_err(|e| e.to_string())?;

    let layout = SheetLayout {
        sheet_id,
        id_str: id_str.to_string(),
        paper,
        page_w,
        page_h,
        markers,
        strip_y_top,
        strip_x0,
        strip_step,
        pages,
    };
    let json_str = serde_json::to_string_pretty(&layout).map_err(|e| e.to_string())?;
    fs::write(&json_path, json_str).map_err(|e| e.to_string())?;
    Ok((pdf_path, json_path, layout))
}

fn build_minimal_pdf(page_w: f64, page_h: f64, page_streams: &[String]) -> Vec<u8> {
    // Objects: 1=Catalog, 2=Pages, 3=Font Helvetica, then per page: (Page, Contents)
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let page_count = page_streams.len();
    let mut kids = String::new();
    for i in 0..page_count {
        let page_obj_id = 4 + i * 2;
        kids.push_str(&format!("{page_obj_id} 0 R "));
    }
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(format!("<< /Type /Pages /Kids [ {kids}] /Count {page_count} >>").into_bytes());
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());

    for (i, stream) in page_streams.iter().enumerate() {
        let content_obj_id = 5 + i * 2;
        let page_dict = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w:.2} {page_h:.2}] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_obj_id} 0 R >>"
        );
        objs.push(page_dict.into_bytes());
        let sb = stream.as_bytes();
        let mut content = format!("<< /Length {} >>\nstream\n", sb.len()).into_bytes();
        content.extend_from_slice(sb);
        content.extend_from_slice(b"\nendstream");
        objs.push(content);
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objs.len() + 1);
    offsets.push(0usize);
    for (idx, body) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objs.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn find_corner_marker(
    w: usize,
    h: usize,
    bin: &[u8],
    x_range: std::ops::Range<usize>,
    y_range: std::ops::Range<usize>,
    corner_xy: (f64, f64),
) -> Option<(f64, f64)> {
    let rw = x_range.end.saturating_sub(x_range.start);
    let rh = y_range.end.saturating_sub(y_range.start);
    if rw < 8 || rh < 8 {
        return None;
    }
    let mut visited = vec![false; rw * rh];
    let mut q = VecDeque::new();
    let min_area = ((w * h) / 15_000).clamp(20, 120);
    let max_area = ((w * h) / 250).max(400);
    let mut best: Option<(f64, f64, f64)> = None;

    for ly in 0..rh {
        let gy = y_range.start + ly;
        for lx in 0..rw {
            let gx = x_range.start + lx;
            let lidx = ly * rw + lx;
            if bin[gy * w + gx] != 0 || visited[lidx] {
                continue;
            }
            visited[lidx] = true;
            q.push_back((lx, ly));
            let mut sum_x = 0usize;
            let mut sum_y = 0usize;
            let mut count = 0usize;
            let mut min_x = lx;
            let mut max_x = lx;
            let mut min_y = ly;
            let mut max_y = ly;
            while let Some((cx, cy)) = q.pop_front() {
                sum_x += x_range.start + cx;
                sum_y += y_range.start + cy;
                count += 1;
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);
                let nbrs = [
                    (cx > 0).then(|| (cx - 1, cy)),
                    (cx + 1 < rw).then(|| (cx + 1, cy)),
                    (cy > 0).then(|| (cx, cy - 1)),
                    (cy + 1 < rh).then(|| (cx, cy + 1)),
                ];
                for (nx, ny) in nbrs.into_iter().flatten() {
                    let nidx = ny * rw + nx;
                    if bin[(y_range.start + ny) * w + (x_range.start + nx)] == 0 && !visited[nidx] {
                        visited[nidx] = true;
                        q.push_back((nx, ny));
                    }
                }
            }
            let bw = (max_x - min_x + 1) as f64;
            let bh = (max_y - min_y + 1) as f64;
            let aspect = (bw / bh).max(bh / bw);
            let fill = count as f64 / (bw * bh);
            // Solid square-ish marker closest to outer page corner
            if count >= min_area && count <= max_area && aspect <= 1.6 && fill >= 0.65 {
                let cx = sum_x as f64 / count as f64;
                let cy = sum_y as f64 / count as f64;
                let dist = (cx - corner_xy.0).hypot(cy - corner_xy.1);
                if best.map_or(true, |(bd, _, _)| dist < bd) {
                    best = Some((dist, cx, cy));
                }
            }
        }
    }
    best.map(|(_, cx, cy)| (cx, cy))
}

/// Solve 8-DOF homography mapping `src` points -> `dst` points via Gaussian elimination.
fn compute_homography(src: [(f64, f64); 4], dst: [(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut a = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let (x, y) = src[i];
        let (u, v) = dst[i];
        let r0 = i * 2;
        let r1 = i * 2 + 1;
        a[r0] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        a[r1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for col in 0..8 {
        let mut pivot = col;
        for row in (col + 1)..8 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs() < 1e-10 {
            return None;
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for c in col..9 {
            a[col][c] /= div;
        }
        for row in 0..8 {
            if row == col {
                continue;
            }
            let f = a[row][col];
            for c in col..9 {
                a[row][c] -= f * a[col][c];
            }
        }
    }
    Some([
        a[0][8], a[1][8], a[2][8],
        a[3][8], a[4][8], a[5][8],
        a[6][8], a[7][8], 1.0,
    ])
}

fn warp_gray(src: &GrayImage, dst_w: u32, dst_h: u32, h_dst_to_src: &[f64; 9]) -> GrayImage {
    let sw = src.width() as isize;
    let sh = src.height() as isize;
    let raw = src.as_raw();
    let mut out = GrayImage::from_pixel(dst_w, dst_h, Luma([255u8]));
    let out_raw = out.as_mut();
    for y in 0..dst_h {
        let fy = y as f64;
        for x in 0..dst_w {
            let fx = x as f64;
            let denom = h_dst_to_src[6] * fx + h_dst_to_src[7] * fy + h_dst_to_src[8];
            if denom.abs() < 1e-9 {
                continue;
            }
            let sx = ((h_dst_to_src[0] * fx + h_dst_to_src[1] * fy + h_dst_to_src[2]) / denom).round() as isize;
            let sy = ((h_dst_to_src[3] * fx + h_dst_to_src[4] * fy + h_dst_to_src[5]) / denom).round() as isize;
            if sx >= 0 && sx < sw && sy >= 0 && sy < sh {
                out_raw[y as usize * dst_w as usize + x as usize] = raw[sy as usize * sw as usize + sx as usize];
            }
        }
    }
    out
}

fn read_strip_code(rect_bin: &[u8], rw: usize, rh: usize, layout: &SheetLayout) -> Option<(u8, usize)> {
    let sx = rw as f64 / layout.page_w;
    let sy = rh as f64 / layout.page_h;
    let cy = (layout.strip_y_top * sy).round() as isize;
    let mut code: u16 = 0;
    for bit in 0..12 {
        let cx = ((layout.strip_x0 + bit as f64 * layout.strip_step) * sx).round() as isize;
        let mut dark = 0usize;
        for dy in -4..=4 {
            for dx in -4..=4 {
                let px = cx + dx;
                let py = cy + dy;
                if px >= 0 && px < rw as isize && py >= 0 && py < rh as isize {
                    if rect_bin[py as usize * rw + px as usize] == 0 {
                        dark += 1;
                    }
                }
            }
        }
        if dark >= 10 {
            code |= 1 << (11 - bit);
        }
    }
    let sheet_id = (code >> 4) as u8;
    let page_num = (code & 0x0F) as usize;
    if page_num == 0 {
        None
    } else {
        Some((sheet_id, page_num))
    }
}

pub fn import_handwriting_sheet_bytes(
    bytes: &[u8],
    path_ext: Option<&str>,
    layouts: &[SheetLayout],
    fallback_sheet: Option<(u8, usize)>,
    existing_nonempty: &HashSet<String>,
    metrics: &PhotoMetrics,
    en: bool,
) -> Result<ImportedSheetPage, String> {
    let _ = check_supported_image_format(bytes, path_ext, en)?;
    let gray = decode_photo_gray(bytes, path_ext, 600, en)?;
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let bin = adaptive_threshold(&gray, 8.0);

    let qx = w / 4;
    let qy = h / 4;
    let tl = find_corner_marker(w, h, &bin, 0..qx, 0..qy, (0.0, 0.0)).ok_or_else(|| {
        if en {
            "Top-left corner marker is not visible, retake the entire sheet."
        } else {
            "Penanda sudut kiri atas tidak terlihat, foto ulang seluruh lembar."
        }
        .to_string()
    })?;
    let tr = find_corner_marker(w, h, &bin, (w - qx)..w, 0..qy, (w as f64, 0.0)).ok_or_else(|| {
        if en {
            "Top-right corner marker is not visible, retake the entire sheet."
        } else {
            "Penanda sudut kanan atas tidak terlihat, foto ulang seluruh lembar."
        }
        .to_string()
    })?;
    let br = find_corner_marker(w, h, &bin, (w - qx)..w, (h - qy)..h, (w as f64, h as f64)).ok_or_else(|| {
        if en {
            "Bottom-right corner marker is not visible, retake the entire sheet."
        } else {
            "Penanda sudut kanan bawah tidak terlihat, foto ulang seluruh lembar."
        }
        .to_string()
    })?;
    let bl = find_corner_marker(w, h, &bin, 0..qx, (h - qy)..h, (0.0, h as f64)).ok_or_else(|| {
        if en {
            "Bottom-left corner marker is not visible, retake the entire sheet."
        } else {
            "Penanda sudut kiri bawah tidak terlihat, foto ulang seluruh lembar."
        }
        .to_string()
    })?;

    let ref_layout = layouts.first().ok_or_else(|| {
        if en {
            "No handwriting sheet layouts found in this project."
        } else {
            "Tidak ada tata letak lembar tulisan tangan di proyek ini."
        }
        .to_string()
    })?;

    let dst_w = 2480u32;
    let dst_h = ((dst_w as f64 * ref_layout.page_h / ref_layout.page_w).round() as u32).max(1600);
    let sx = dst_w as f64 / ref_layout.page_w;
    let sy = dst_h as f64 / ref_layout.page_h;
    let dst_markers = [
        (ref_layout.markers[0].0 * sx, ref_layout.markers[0].1 * sy),
        (ref_layout.markers[1].0 * sx, ref_layout.markers[1].1 * sy),
        (ref_layout.markers[2].0 * sx, ref_layout.markers[2].1 * sy),
        (ref_layout.markers[3].0 * sx, ref_layout.markers[3].1 * sy),
    ];
    let h_mat = compute_homography(dst_markers, [tl, tr, br, bl]).ok_or_else(|| {
        if en {
            "Could not align sheet perspective. Retake photo straighter."
        } else {
            "Tidak dapat meluruskan perspektif lembar. Foto ulang lebih lurus."
        }
        .to_string()
    })?;

    let rect_gray = warp_gray(&gray, dst_w, dst_h, &h_mat);
    let rect_bin = adaptive_threshold(&rect_gray, 12.0);

    let (detected_id, detected_page) = read_strip_code(&rect_bin, dst_w as usize, dst_h as usize, ref_layout)
        .and_then(|(sid, pnum)| {
            layouts
                .iter()
                .find(|l| l.sheet_id == sid && pnum <= l.pages.len())
                .map(|_| (sid, pnum))
        })
        .or(fallback_sheet)
        .ok_or_else(|| {
            if en {
                "Could not recognize sheet code. Select the sheet from the project list."
            } else {
                "Kode lembar tidak terbaca. Pilih lembar dari daftar proyek."
            }
            .to_string()
        })?;

    let layout = layouts
        .iter()
        .find(|l| l.sheet_id == detected_id)
        .ok_or_else(|| "Sheet layout not found.".to_string())?;
    let page_layout = layout
        .pages
        .get(detected_page.saturating_sub(1))
        .ok_or_else(|| "Sheet page not found.".to_string())?;

    let rw = dst_w as usize;
    let rh = dst_h as usize;
    let mut imported_boxes = Vec::with_capacity(page_layout.boxes.len());

    for b in &page_layout.boxes {
        let bx0 = ((b.x + b.w * 0.06) * sx).round().max(0.0) as usize;
        let by0 = ((b.y_top + b.h * 0.06) * sy).round().max(0.0) as usize;
        let bx1 = ((b.x + b.w * 0.94) * sx).round().min(rw as f64) as usize;
        let by1 = ((b.y_top + b.h * 0.94) * sy).round().min(rh as f64) as usize;
        let cw = bx1.saturating_sub(bx0);
        let ch = by1.saturating_sub(by0);

        let mut crop_bin = vec![255u8; cw * ch];
        let mut edge_ink = 0usize;
        let mut total_ink = 0usize;
        for y in 0..ch {
            for x in 0..cw {
                // Ignore corner label area (top 17%, left 30%)
                if y * 100 < ch * 17 && x * 100 < cw * 30 {
                    continue;
                }
                let v = rect_bin[(by0 + y) * rw + (bx0 + x)];
                crop_bin[y * cw + x] = v;
                if v == 0 {
                    total_ink += 1;
                    if x < 2 || y < 2 || x + 2 >= cw || y + 2 >= ch {
                        edge_ink += 1;
                    }
                }
            }
        }

        // Crop grayscale thumbnail and background (max 1024 px)
        let sub_gray = image::imageops::crop_imm(&rect_gray, bx0 as u32, by0 as u32, cw as u32, ch as u32).to_image();
        let mut bg_png_bytes = Vec::new();
        DynamicImage::ImageLuma8(sub_gray.clone())
            .write_to(&mut std::io::Cursor::new(&mut bg_png_bytes), ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let thumb = DynamicImage::ImageLuma8(sub_gray).resize(72, 84, image::imageops::FilterType::Triangle);
        let mut thumb_png_bytes = Vec::new();
        thumb
            .write_to(&mut std::io::Cursor::new(&mut thumb_png_bytes), ImageFormat::Png)
            .map_err(|e| e.to_string())?;

        let already_populated = existing_nonempty.contains(&b.glyph_name);

        if total_ink < 35 {
            imported_boxes.push(ImportedSheetBox {
                glyph_name: b.glyph_name.clone(),
                label: b.label.clone(),
                status: BoxImportStatus::Empty,
                already_populated,
                selected: false,
                glyph: None,
                bg_png_bytes,
                bg_width: cw as u32,
                bg_height: ch as u32,
                thumb_png_bytes,
            });
            continue;
        }

        if edge_ink > 12 {
            let msg = if en {
                "Ink touches box edge"
            } else {
                "Tinta menyentuh tepi kotak"
            };
            imported_boxes.push(ImportedSheetBox {
                glyph_name: b.glyph_name.clone(),
                label: b.label.clone(),
                status: BoxImportStatus::Failed(msg.to_string()),
                already_populated,
                selected: false,
                glyph: None,
                bg_png_bytes,
                bg_width: cw as u32,
                bg_height: ch as u32,
                thumb_png_bytes,
            });
            continue;
        }

        remove_ruled_lines_and_specks(cw, ch, &mut crop_bin);
        let remaining_ink = crop_bin.iter().filter(|&&v| v == 0).count();
        if remaining_ink < 30 {
            let msg = if en {
                "Too thin or only specks"
            } else {
                "Terlalu tipis atau hanya bintik"
            };
            imported_boxes.push(ImportedSheetBox {
                glyph_name: b.glyph_name.clone(),
                label: b.label.clone(),
                status: BoxImportStatus::Failed(msg.to_string()),
                already_populated,
                selected: false,
                glyph: None,
                bg_png_bytes,
                bg_width: cw as u32,
                bg_height: ch as u32,
                thumb_png_bytes,
            });
            continue;
        }

        // Trace using exact printed baseline and cap_height coordinates!
        let mut contours = trace_bitmap(cw, ch, &crop_bin, 127, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        normalize_winding(&mut contours);
        let max_area = contours
            .iter()
            .map(|c| contour_signed_area(c).abs())
            .fold(0.0f64, f64::max);
        if max_area > 40.0 {
            contours.retain(|c| contour_signed_area(c).abs() >= (max_area * 0.0005).max(12.0));
        }
        normalize_winding(&mut contours);

        let base_y_px_from_bottom = ch as f64 - (b.baseline_y_top * sy - by0 as f64) - 0.5;
        let cap_y_px_from_bottom = ch as f64 - (b.cap_y_top * sy - by0 as f64) + 0.5;
        let px_cap_h = (cap_y_px_from_bottom - base_y_px_from_bottom).max(10.0);
        let scale = metrics.cap_height.max(400.0) / px_cap_h;

        let mut glyph = Glyph {
            contours,
            width: 600.0,
            ..Default::default()
        };
        if let Some(rect) = glyph.bounds() {
            let lsb = 50.0;
            for c in &mut glyph.contours {
                for n in &mut c.nodes {
                    n.p = Point::new(
                        ((n.p.x - rect.x0) * scale + lsb).round(),
                        ((n.p.y - base_y_px_from_bottom) * scale).round(),
                    );
                    n.incoming = n.incoming.map(|h| {
                        Point::new(
                            ((h.x - rect.x0) * scale + lsb).round(),
                            ((h.y - base_y_px_from_bottom) * scale).round(),
                        )
                    });
                    n.outgoing = n.outgoing.map(|h| {
                        Point::new(
                            ((h.x - rect.x0) * scale + lsb).round(),
                            ((h.y - base_y_px_from_bottom) * scale).round(),
                        )
                    });
                }
            }
            normalize_winding(&mut glyph.contours);
            if let Some(gb) = glyph.bounds() {
                glyph.width = (gb.x1 - gb.x0 + 2.0 * lsb).round().max(100.0);
            }
        }

        if glyph.contours.is_empty() {
            let msg = if en { "Trace failed" } else { "Gagal menjiplak" };
            imported_boxes.push(ImportedSheetBox {
                glyph_name: b.glyph_name.clone(),
                label: b.label.clone(),
                status: BoxImportStatus::Failed(msg.to_string()),
                already_populated,
                selected: false,
                glyph: None,
                bg_png_bytes,
                bg_width: cw as u32,
                bg_height: ch as u32,
                thumb_png_bytes,
            });
        } else {
            imported_boxes.push(ImportedSheetBox {
                glyph_name: b.glyph_name.clone(),
                label: b.label.clone(),
                status: BoxImportStatus::Ready,
                already_populated,
                selected: !already_populated,
                glyph: Some(glyph),
                bg_png_bytes,
                bg_width: cw as u32,
                bg_height: ch as u32,
                thumb_png_bytes,
            });
        }
    }

    let _ = (CleanedPhoto {
        width: 0,
        height: 0,
        binary_luma: Vec::new(),
        bg_png_bytes: Vec::new(),
        bg_width: 0,
        bg_height: 0,
        skew_deg: 0.0,
    }, trace_and_fit_to_metrics, LetterKind::Upper);

    Ok(ImportedSheetPage {
        sheet_id: layout.sheet_id,
        id_str: layout.id_str.clone(),
        page_num: page_layout.page_num,
        total_pages: page_layout.total_pages,
        boxes: imported_boxes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_core::boolean::check_winding_ok;
    use font_editor_core::{ellipse, rectangle};

    fn test_metrics() -> PhotoMetrics {
        PhotoMetrics {
            ascender: 800.0,
            cap_height: 700.0,
            x_height: 500.0,
            descender: -200.0,
        }
    }

    #[test]
    fn t114_bad_photo_errors_and_missing_marker() {
        let dir = std::env::temp_dir().join(format!("ZZTest-t114-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let metrics = test_metrics();

        // 1. HEIC rejected
        let heic = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00";
        let e_heic = import_handwriting_sheet_bytes(heic, Some("heic"), &[], None, &HashSet::new(), &metrics, false).unwrap_err();
        assert!(e_heic.to_lowercase().contains("jpg"), "heic={e_heic}");

        // 2. Too small (300x300)
        let small = GrayImage::from_pixel(300, 300, Luma([220u8]));
        let mut small_png = Vec::new();
        DynamicImage::ImageLuma8(small).write_to(&mut std::io::Cursor::new(&mut small_png), ImageFormat::Png).unwrap();
        let e_small = decode_photo_gray(&small_png, Some("png"), 600, false).unwrap_err();
        assert!(e_small.contains("600"), "small={e_small}");

        // 3. Too dark
        let dark = GrayImage::from_pixel(700, 700, Luma([10u8]));
        let e_dark = crate::photo::clean_photo_gray(&dark, 0.0, false, false).unwrap_err();
        assert!(e_dark.to_lowercase().contains("gelap"), "dark={e_dark}");

        // 4. Too flat/blurry
        let flat = GrayImage::from_pixel(700, 700, Luma([200u8]));
        let e_flat = crate::photo::clean_photo_gray(&flat, 0.0, false, false).unwrap_err();
        assert!(e_flat.to_lowercase().contains("buram"), "flat={e_flat}");

        // 5. Missing bottom-left corner marker
        let glyphs = vec![("A".to_string(), "A".to_string())];
        let (_, _, layout) = generate_handwriting_sheet(1, "001", PaperSize::A4, &glyphs, &metrics, &dir).unwrap();
        let mut sheet_img = GrayImage::from_pixel(900, 1274, Luma([245u8]));
        let sx = 900.0 / layout.page_w;
        let sy = 1274.0 / layout.page_h;
        // Draw only TL, TR, BR markers (omit BL!)
        for &(mx, my) in &layout.markers[0..3] {
            let cx = (mx * sx).round() as i32;
            let cy = (my * sy).round() as i32;
            for dy in -14..=14 {
                for dx in -14..=14 {
                    sheet_img.put_pixel((cx + dx) as u32, (cy + dy) as u32, Luma([10u8]));
                }
            }
        }
        let mut sheet_png = Vec::new();
        DynamicImage::ImageLuma8(sheet_img).write_to(&mut std::io::Cursor::new(&mut sheet_png), ImageFormat::Png).unwrap();
        let e_bl = import_handwriting_sheet_bytes(&sheet_png, Some("png"), &[layout], None, &HashSet::new(), &metrics, false).unwrap_err();
        assert!(e_bl.to_lowercase().contains("kiri bawah"), "bl={e_bl}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn t185_generate_handwriting_sheet_a4_and_letter() {
        let dir = std::env::temp_dir().join(format!("ZZTest-t185-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let metrics = test_metrics();
        let pairs: Vec<(String, String)> = ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .map(|c| (c.to_string(), c.to_string()))
            .collect();
        assert_eq!(pairs.len(), 62);

        let (pdf_a4, json_a4, layout_a4) =
            generate_handwriting_sheet(42, "042", PaperSize::A4, &pairs, &metrics, &dir).unwrap();
        let pdf_bytes = fs::read(&pdf_a4).unwrap();
        let pdf_str = String::from_utf8_lossy(&pdf_bytes);
        assert!(pdf_str.starts_with("%PDF-1.4"));
        assert!(pdf_str.contains("MediaBox [0 0 595.00 842.00]"));
        assert!(pdf_str.contains("Aksera \\267 042 \\267 1/2"));
        assert!(pdf_str.contains("Aksera \\267 042 \\267 2/2"));
        assert!(pdf_str.contains("%%EOF"));
        assert_eq!(layout_a4.pages.len(), 2);
        assert_eq!(layout_a4.pages[0].boxes.len(), 42);
        assert_eq!(layout_a4.pages[1].boxes.len(), 20);
        assert!(json_a4.exists());

        let (pdf_lt, _, layout_lt) =
            generate_handwriting_sheet(7, "007", PaperSize::Letter, &pairs[..10], &metrics, &dir).unwrap();
        let lt_bytes = fs::read(&pdf_lt).unwrap();
        assert!(String::from_utf8_lossy(&lt_bytes).contains("MediaBox [0 0 612.00 792.00]"));
        assert_eq!(layout_lt.pages.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn t186_synthetic_sheet_import_62_glyphs_rotated_perspective() {
        let dir = std::env::temp_dir().join(format!("ZZTest-t186-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let metrics = test_metrics();
        let pairs: Vec<(String, String)> = ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .map(|c| (c.to_string(), c.to_string()))
            .collect();
        let (_, _, layout) =
            generate_handwriting_sheet(19, "019", PaperSize::A4, &pairs, &metrics, &dir).unwrap();

        let pw = 1240usize;
        let ph = ((pw as f64 * layout.page_h / layout.page_w).round() as usize).max(800);
        let sx = pw as f64 / layout.page_w;
        let sy = ph as f64 / layout.page_h;

        let mut total_ready = 0usize;
        for (p_idx, page) in layout.pages.iter().enumerate() {
            let mut canvas = GrayImage::from_pixel(pw as u32, ph as u32, Luma([242u8]));
            // Draw 4 solid corner markers
            for &(mx, my) in &layout.markers {
                let cx = (mx * sx).round() as i32;
                let cy = (my * sy).round() as i32;
                for dy in -18..=18 {
                    for dx in -18..=18 {
                        canvas.put_pixel((cx + dx) as u32, (cy + dy) as u32, Luma([12u8]));
                    }
                }
            }
            // Draw 12-dot strip
            let code: u16 = ((layout.sheet_id as u16) << 4) | ((page.page_num as u16) & 0x0F);
            for bit in 0..12 {
                if ((code >> (11 - bit)) & 1) == 1 {
                    let dx = ((layout.strip_x0 + bit as f64 * layout.strip_step) * sx).round() as i32;
                    let dy = (layout.strip_y_top * sy).round() as i32;
                    for oy in -6..=6 {
                        for ox in -6..=6 {
                            canvas.put_pixel((dx + ox) as u32, (dy + oy) as u32, Luma([12u8]));
                        }
                    }
                }
            }
            // Draw synthetic glyph inside every box sitting on printed baseline..cap_y_top
            for (bi, b) in page.boxes.iter().enumerate() {
                let gx0 = ((b.x + b.w * 0.28) * sx).round() as i32;
                let gx1 = ((b.x + b.w * 0.72) * sx).round() as i32;
                let gy0 = (b.cap_y_top * sy).round() as i32;
                let gy1 = (b.baseline_y_top * sy).round() as i32;
                let has_hole = matches!(b.glyph_name.as_str(), "O" | "B" | "8" | "o" | "D" | "P" | "R" | "Q");
                for y in gy0..gy1 {
                    for x in gx0..gx1 {
                        let in_hole = has_hole
                            && x > gx0 + 10
                            && x < gx1 - 10
                            && y > gy0 + 10
                            && y < gy1 - 10;
                        // Vary shape slightly per index
                        let notch = !has_hole && (bi % 3 == 1) && x > (gx0 + gx1) / 2 && y < (gy0 + gy1) / 2;
                        if !in_hole && !notch {
                            canvas.put_pixel(x as u32, y as u32, Luma([20u8]));
                        }
                    }
                }
            }

            // Apply 10 deg rotation + slight perspective + lighting bias + JPEG q=70 with outer margin (like real camera frame)
            let rad = 10.0f64.to_radians();
            let cos_a = rad.cos();
            let sin_a = rad.sin();
            let cx = pw as f64 * 0.5;
            let cy = ph as f64 * 0.5;
            let out_w = pw + 280;
            let out_h = ph + 280;
            let ocx = out_w as f64 * 0.5;
            let ocy = out_h as f64 * 0.5;
            let mut photo = GrayImage::from_pixel(out_w as u32, out_h as u32, Luma([235u8]));
            for y in 0..out_h {
                for x in 0..out_w {
                    let dx = x as f64 - ocx;
                    let dy = y as f64 - ocy;
                    let persp = 1.0 + 0.000015 * dy;
                    let sx_p = (cx + (dx * cos_a + dy * sin_a) * persp).round() as isize;
                    let sy_p = (cy + (-dx * sin_a + dy * cos_a) * persp).round() as isize;
                    let base = if sx_p >= 0 && sx_p < pw as isize && sy_p >= 0 && sy_p < ph as isize {
                        canvas.get_pixel(sx_p as u32, sy_p as u32)[0] as i32
                    } else {
                        235
                    };
                    let light = ((x as f64 / out_w as f64) * 28.0 - 14.0) as i32;
                    photo.put_pixel(x as u32, y as u32, Luma([(base + light).clamp(0, 255) as u8]));
                }
            }
            let blurred = image::imageops::blur(&photo, 0.4);
            let mut jpg = Vec::new();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 70);
            enc.encode_image(&DynamicImage::ImageLuma8(blurred)).unwrap();

            let imported = import_handwriting_sheet_bytes(
                &jpg,
                Some("jpg"),
                std::slice::from_ref(&layout),
                None,
                &HashSet::new(),
                &metrics,
                false,
            )
            .unwrap();
            assert_eq!(imported.sheet_id, 19);
            assert_eq!(imported.page_num, p_idx + 1);
            for b in &imported.boxes {
                if b.status == BoxImportStatus::Ready {
                    total_ready += 1;
                    let g = b.glyph.as_ref().unwrap();
                    assert!(check_winding_ok(&g.contours));
                    let rect = g.bounds().unwrap();
                    assert!(rect.y0.abs() <= 10.0, "{} baseline y0={}", b.glyph_name, rect.y0);
                    assert!((rect.y1 - 700.0).abs() <= 10.0, "{} cap y1={}", b.glyph_name, rect.y1);
                }
            }
        }
        assert!(total_ready >= 61, "total_ready={total_ready}/62");

        let _ = (ellipse((0.0, 0.0).into(), (10.0, 10.0).into()), rectangle((0.0, 0.0).into(), (10.0, 10.0).into()));
        let _ = fs::remove_dir_all(&dir);
    }
}
