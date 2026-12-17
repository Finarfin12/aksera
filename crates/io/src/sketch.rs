use super::Document;
use font_editor_core::{freehand::trace_bitmap, Contour, Point};
use image::ImageFormat;
use std::io::Cursor;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GuideLine {
    Vertical(f64),
    Horizontal(f64),
    Angle { x: f64, y: f64, degrees: f64 },
}

fn to_norad_line(a: Point, b: Point) -> Option<norad::Line> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    if dx.hypot(dy) < 1.0 {
        return None;
    }
    if dx.abs() < 1e-3 {
        Some(norad::Line::Vertical(a.x))
    } else if dy.abs() < 1e-3 {
        Some(norad::Line::Horizontal(a.y))
    } else {
        Some(norad::Line::Angle {
            x: a.x,
            y: a.y,
            degrees: dy.atan2(dx).to_degrees().rem_euclid(360.0),
        })
    }
}

fn from_norad_line(line: &norad::Line) -> GuideLine {
    match *line {
        norad::Line::Vertical(x) => GuideLine::Vertical(x),
        norad::Line::Horizontal(y) => GuideLine::Horizontal(y),
        norad::Line::Angle { x, y, degrees } => GuideLine::Angle { x, y, degrees },
    }
}

#[derive(Clone, Debug)]
pub struct SketchData {
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub luma: Vec<u8>,
    pub transform: [f64; 6],
}

impl Document {
    pub fn font_guidelines(&self) -> Vec<GuideLine> {
        self.font
            .font_info
            .guidelines
            .as_ref()
            .map(|list| list.iter().map(|g| from_norad_line(&g.line)).collect())
            .unwrap_or_default()
    }

    pub fn glyph_guidelines(&self, name: &str) -> Vec<GuideLine> {
        self.font
            .get_glyph(name)
            .map(|g| g.guidelines.iter().map(|gl| from_norad_line(&gl.line)).collect())
            .unwrap_or_default()
    }

    pub fn add_font_guideline(&mut self, a: Point, b: Point) -> bool {
        let Some(line) = to_norad_line(a, b) else {
            return false;
        };
        let gl = norad::Guideline::new(line, None, None, None);
        self.font
            .font_info
            .guidelines
            .get_or_insert_with(Vec::new)
            .push(gl);
        true
    }

    pub fn add_glyph_guideline(&mut self, name: &str, a: Point, b: Point) -> bool {
        let Some(line) = to_norad_line(a, b) else {
            return false;
        };
        let Some(g) = self.font.get_glyph_mut(name) else {
            return false;
        };
        g.guidelines.push(norad::Guideline::new(line, None, None, None));
        true
    }

    pub fn import_sketch_bytes(
        &mut self,
        glyph_name: &str,
        source_stem: &str,
        bytes: &[u8],
    ) -> Result<String, String> {
        let dyn_img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
        let mut png_bytes = Vec::new();
        dyn_img
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .map_err(|e| e.to_string())?;

        let clean_stem: String = source_stem
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(32)
            .collect();
        let base = if clean_stem.is_empty() {
            format!("sketch_{glyph_name}")
        } else {
            format!("sketch_{clean_stem}")
        };
        let mut idx = 0usize;
        let file_name = loop {
            let cand = if idx == 0 {
                format!("{base}.png")
            } else {
                format!("{base}_{idx}.png")
            };
            if self.font.images.get(PathBuf::from(&cand).as_path()).is_none() {
                break cand;
            }
            idx += 1;
        };

        self.font
            .images
            .insert(PathBuf::from(&file_name), png_bytes)
            .map_err(|e| e.to_string())?;

        let h = dyn_img.height().max(1) as f64;
        let cap = self
            .font
            .font_info
            .cap_height
            .map(f64::from)
            .unwrap_or(700.0)
            .max(100.0);
        let scale = cap / h;
        let transform = norad::AffineTransform {
            x_scale: scale,
            xy_scale: 0.0,
            yx_scale: 0.0,
            y_scale: scale,
            x_offset: 0.0,
            y_offset: 0.0,
        };
        let img = norad::Image::new(PathBuf::from(&file_name), None, transform)
            .map_err(|e| e.to_string())?;
        let g = self
            .font
            .get_glyph_mut(glyph_name)
            .ok_or_else(|| "missing glyph".to_string())?;
        g.image = Some(img);
        Ok(file_name)
    }

    pub fn sketch_data(&self, glyph_name: &str) -> Option<SketchData> {
        let g = self.font.get_glyph(glyph_name)?;
        let img = g.image.as_ref()?;
        let bytes = self.font.images.get(img.file_name())?.ok()?;
        let dyn_img = image::load_from_memory(&bytes).ok()?;
        let rgba_img = dyn_img.to_rgba8();
        let luma_img = dyn_img.to_luma8();
        let (width, height) = rgba_img.dimensions();
        let t = &img.transform;
        Some(SketchData {
            file_name: img.file_name().to_string_lossy().into_owned(),
            width,
            height,
            rgba: rgba_img.into_raw(),
            luma: luma_img.into_raw(),
            transform: [
                t.x_scale,
                t.xy_scale,
                t.yx_scale,
                t.y_scale,
                t.x_offset,
                t.y_offset,
            ],
        })
    }

    pub fn set_sketch_transform(&mut self, glyph_name: &str, transform: [f64; 6]) -> bool {
        let Some(g) = self.font.get_glyph_mut(glyph_name) else {
            return false;
        };
        let Some(img) = g.image.as_mut() else {
            return false;
        };
        img.transform = norad::AffineTransform {
            x_scale: transform[0],
            xy_scale: transform[1],
            yx_scale: transform[2],
            y_scale: transform[3],
            x_offset: transform[4],
            y_offset: transform[5],
        };
        true
    }

    pub fn trace_sketch(&self, glyph_name: &str, threshold: u8) -> Result<Vec<Contour>, String> {
        let data = self
            .sketch_data(glyph_name)
            .ok_or_else(|| "no sketch image attached".to_string())?;
        Ok(trace_bitmap(
            data.width as usize,
            data.height as usize,
            &data.luma,
            threshold,
            data.transform,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_core::check::{check_glyph, Severity};
    use font_editor_core::Glyph;

    #[test]
    fn t161_guidelines_persist_in_ufo() {
        let root = std::env::temp_dir().join(format!("ZZTest-font-guide-{}", std::process::id()));
        fs_setup(&root);
        let path = root.join("ZZTest-guide.ufo");
        let mut d = Document::default();
        let a = d.ensure_char('A');
        assert!(d.add_glyph_guideline(&a, Point::new(0.0, 0.0), Point::new(100.0, 100.0)));
        assert!(d.add_font_guideline(Point::new(200.0, 0.0), Point::new(200.0, 700.0)));
        d.save_project(&path).unwrap();
        let (reopened, _) = Document::open(&path).unwrap();
        assert_eq!(reopened.glyph_guidelines(&a).len(), 1);
        assert_eq!(reopened.font_guidelines().len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn t162_import_png_and_jpg_copies_to_images_and_traces() {
        let root = std::env::temp_dir().join(format!("ZZTest-font-sketch-{}", std::process::id()));
        fs_setup(&root);
        let path = root.join("ZZTest-sketch.ufo");
        let mut img_buf = image::GrayImage::from_pixel(40, 40, image::Luma([255u8]));
        for y in 8..32 {
            for x in 10..30 {
                img_buf.put_pixel(x, y, image::Luma([0u8]));
            }
        }
        let dyn_img = image::DynamicImage::ImageLuma8(img_buf);
        let mut png_bytes = Vec::new();
        dyn_img
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();
        let mut jpg_bytes = Vec::new();
        dyn_img
            .to_rgb8()
            .write_to(&mut Cursor::new(&mut jpg_bytes), ImageFormat::Jpeg)
            .unwrap();

        let mut d = Document::default();
        let a = d.ensure_char('A');
        let b = d.ensure_char('B');
        let fn1 = d.import_sketch_bytes(&a, "a_sketch", &png_bytes).unwrap();
        let fn2 = d.import_sketch_bytes(&b, "b_sketch", &jpg_bytes).unwrap();
        assert!(fn1.ends_with(".png"));
        assert!(fn2.ends_with(".png"));

        let traced = d.trace_sketch(&a, 128).unwrap();
        assert!(!traced.is_empty());
        let g = Glyph {
            contours: traced,
            ..Default::default()
        };
        assert!(check_glyph(&a, &g, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));

        d.save_project(&path).unwrap();
        assert!(path.join("images").join(&fn1).is_file());
        assert!(path.join("images").join(&fn2).is_file());
        let (reopened, _) = Document::open(&path).unwrap();
        assert!(reopened.sketch_data(&a).is_some());
        assert!(reopened.sketch_data(&b).is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    fn fs_setup(root: &PathBuf) {
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir_all(root).unwrap();
    }
}
