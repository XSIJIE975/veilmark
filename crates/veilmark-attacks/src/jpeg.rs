//! JPEG re-compression, the most common real-world attack on a watermark.

use image::codecs::jpeg::JpegEncoder;
use veilmark_core::image::Rgb8;

use crate::convert::{from_dynamic, to_image};

/// Re-encodes `img` as baseline JPEG at `quality` and decodes the result, so
/// the returned bitmap carries exactly the quantisation damage a real
/// save-and-reload cycle inflicts. The result has the same dimensions as
/// `img`.
///
/// `quality` is clamped to `1..=100` (libjpeg's convention: 50 uses the
/// standard tables, 90 is fine, 10 is very coarse). The encoder writes
/// 4:4:4 without chroma sub-sampling.
///
/// If the `image` codec refuses the bitmap — a dimension above JPEG's 65 535
/// limit, an empty image, or a malformed `data` length — the input is
/// returned unchanged instead of panicking; that path is unreachable for
/// well-formed images and therefore trips a `debug_assert!` in debug builds.
#[must_use]
pub fn jpeg(img: &Rgb8, quality: u8) -> Rgb8 {
    let quality = quality.clamp(1, 100);
    let round_trip = encode(img, quality).and_then(|bytes| decode(&bytes));
    debug_assert!(
        round_trip.is_some(),
        "JPEG round-trip failed at quality {quality} for {}x{} image",
        img.w,
        img.h
    );
    round_trip.unwrap_or_else(|| img.clone())
}

/// Encodes as baseline JPEG into memory.
fn encode(img: &Rgb8, quality: u8) -> Option<Vec<u8>> {
    let view = to_image(img)?;
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(&view)
        .ok()?;
    Some(bytes)
}

/// Decodes a JPEG byte stream back to RGB.
fn decode(bytes: &[u8]) -> Option<Rgb8> {
    from_dynamic(image::load_from_memory(bytes).ok()?)
}
