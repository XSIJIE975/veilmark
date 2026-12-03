//! PNG / JPEG loading and saving (CLI only; the core stays dependency-free).

#![forbid(unsafe_code)]

use std::path::Path;

use veilmark_core::image::{Rgb8, Rgba8};

/// Loads a PNG or JPEG file as RGBA (alpha defaults to 255).
pub fn load_rgba(path: &Path) -> Result<Rgba8, String> {
    let img = image::ImageReader::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let img = img
        .decode()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    Rgba8::from_vec(w, h, rgba.into_raw()).map_err(|e| e.to_string())
}

/// Loads a PNG or JPEG file as RGB.
pub fn load_rgb(path: &Path) -> Result<Rgb8, String> {
    Ok(load_rgba(path)?.to_rgb())
}

/// Saves `img` as PNG or JPEG (by extension). Transparent images must be PNG.
///
/// For JPEG the alpha channel is dropped onto black; prefer PNG for anything
/// that will be analysed later — JPEG is lossy and the watermark's first
/// enemy.
pub fn save_image(path: &Path, img: &Rgba8, jpeg_quality: u8) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let has_alpha = img.data.chunks_exact(4).any(|p| p[3] != 255);
    match ext.as_str() {
        "png" => {
            let buf = image::RgbaImage::from_raw(img.w, img.h, img.data.clone())
                .ok_or_else(|| format!("{}: bad buffer", path.display()))?;
            buf.save_with_format(path, image::ImageFormat::Png)
                .map_err(|e| e.to_string())
        }
        "jpg" | "jpeg" => {
            if has_alpha {
                return Err(format!(
                    "{}: image has transparency, save as .png",
                    path.display()
                ));
            }
            let rgb = Rgb8::from_vec(
                img.w,
                img.h,
                img.data
                    .chunks_exact(4)
                    .flat_map(|p| p[..3].iter().copied())
                    .collect(),
            )
            .map_err(|e| e.to_string())?;
            let q = jpeg_quality.clamp(1, 100);
            let buf = image::RgbImage::from_raw(img.w, img.h, rgb.data.clone())
                .ok_or_else(|| format!("{}: bad buffer", path.display()))?;
            let mut out = Vec::new();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
            let dynimg = image::DynamicImage::ImageRgb8(buf);
            enc.encode_image(&dynimg).map_err(|e| e.to_string())?;
            std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
        }
        other => Err(format!(
            "{}: unsupported extension '{other}' (use .png or .jpg)",
            path.display()
        )),
    }
}
