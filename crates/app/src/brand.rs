use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use std::io::Cursor;

const ICON_PNG: &[u8] = include_bytes!("../../../assets/branding/aksera-icon-5-biru-penuh-256.png");
const MINI_PNG: &[u8] = include_bytes!("../../../assets/branding/aksera-mini-5-biru-penuh-64.png");
const LONG_LIGHT_PNG: &[u8] = include_bytes!("../../../assets/branding/aksera-long-4-terang-transparan-960.png");
const LONG_DARK_PNG: &[u8] = include_bytes!("../../../assets/branding/aksera-long-2-putih-hijau-transparan-960.png");

fn decode_rgba(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().expect("embedded PNG header");
    let mut buf = vec![0; reader.output_buffer_size().expect("PNG buffer size")];
    let info = reader.next_frame(&mut buf).expect("embedded PNG frame");
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in data.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in data.chunks_exact(2) {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in data {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => panic!("Unsupported embedded PNG color type: {other:?}"),
    };
    (info.width, info.height, rgba)
}

fn color_image(bytes: &[u8]) -> ColorImage {
    let (w, h, rgba) = decode_rgba(bytes);
    ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)
}

pub fn window_icon() -> egui::IconData {
    let (width, height, rgba) = decode_rgba(ICON_PNG);
    egui::IconData { rgba, width, height }
}

fn load_texture(ctx: &egui::Context, id: &str, bytes: &[u8]) -> TextureHandle {
    let key = egui::Id::unique(id);
    if let Some(tex) = ctx.data_mut(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let img = color_image(bytes);
    let tex = ctx.load_texture(id, img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

pub fn mini_logo(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let tex = load_texture(ui.ctx(), "aksera-brand-mini", MINI_PNG);
    let img = egui::Image::new(&tex).fit_to_exact_size(Vec2::splat(size));
    ui.add(img)
}

pub fn long_logo(ui: &mut egui::Ui, dark: bool, width: f32) -> egui::Response {
    let (id, bytes) = if dark {
        ("aksera-brand-long-dark", LONG_DARK_PNG)
    } else {
        ("aksera-brand-long-light", LONG_LIGHT_PNG)
    };
    let tex = load_texture(ui.ctx(), id, bytes);
    let height = width * (280.0 / 960.0);
    let img = egui::Image::new(&tex).fit_to_exact_size(Vec2::new(width, height));
    ui.add(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t140_embedded_logo_assets_decode_cleanly() {
        let icon = window_icon();
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);

        let mini = color_image(MINI_PNG);
        assert_eq!(mini.size(), [64, 64]);

        let light = color_image(LONG_LIGHT_PNG);
        let dark = color_image(LONG_DARK_PNG);
        assert_eq!(light.size(), [960, 280]);
        assert_eq!(dark.size(), [960, 280]);
    }
}
