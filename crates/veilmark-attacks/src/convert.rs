//! Conversions between `veilmark_core::image` bitmaps and the `image` crate.
//!
//! The `image` crate is an implementation detail of the JPEG attack; these
//! helpers keep it out of the public API.

use image::{DynamicImage, RgbImage};
use veilmark_core::image::{Rgb8, Rgba8};

/// Converts RGBA → RGB by dropping the alpha channel.
///
/// This forwards to [`Rgba8::to_rgb`] rather than re-implementing it; the free
/// function exists so the CLI can import every attack-side image helper from
/// this crate alone.
#[must_use]
pub fn rgba_to_rgb(img: &Rgba8) -> Rgb8 {
    img.to_rgb()
}

/// Copies an [`Rgb8`] into an `image` crate buffer.
///
/// Returns `None` when the pixel buffer length does not match the dimensions
/// (possible because the fields of [`Rgb8`] are public).
pub(crate) fn to_image(img: &Rgb8) -> Option<RgbImage> {
    RgbImage::from_raw(img.w, img.h, img.data.clone())
}

/// Unwraps a decoded `image` crate bitmap into an [`Rgb8`], converting to RGB
/// first if the decoder produced another layout.
pub(crate) fn from_dynamic(img: DynamicImage) -> Option<Rgb8> {
    let (w, h) = (img.width(), img.height());
    let data = match img {
        DynamicImage::ImageRgb8(buf) => buf.into_raw(),
        other => other.to_rgb8().into_raw(),
    };
    Rgb8::from_vec(w, h, data).ok()
}
