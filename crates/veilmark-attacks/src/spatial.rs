//! Geometric and photometric attacks: resampling, cropping, brightness,
//! rotation. Pixel plumbing that already exists on [`Rgb8`] (`crop`, `paste`,
//! `resize`) is forwarded to rather than re-implemented.

use veilmark_core::image::Rgb8;

/// Resizes by `scale`: area-average when shrinking, bilinear when growing
/// (the policy of [`Rgb8::resize`]). Each dimension becomes
/// `round(dim * scale)`, never less than one pixel.
///
/// A non-finite or non-positive `scale` yields an unchanged copy, as does a
/// target larger than the core's `MAX_PIXELS` (2²⁶) — a 9-billion-pixel
/// request is a test-harness mistake, not an image.
#[must_use]
pub fn resize(img: &Rgb8, scale: f64) -> Rgb8 {
    if !(scale.is_finite() && scale > 0.0) {
        return img.clone();
    }
    let new_w = (f64::from(img.w) * scale).round().max(1.0);
    let new_h = (f64::from(img.h) * scale).round().max(1.0);
    if new_w > f64::from(u32::MAX) || new_h > f64::from(u32::MAX) {
        return img.clone();
    }
    let (new_w, new_h) = (new_w as u32, new_h as u32);
    if u64::from(new_w) * u64::from(new_h) > veilmark_core::dims::MAX_PIXELS {
        return img.clone();
    }
    img.resize(new_w, new_h)
}

/// Crops the `w`×`h` rectangle whose top-left corner is `(x, y)`; pixels
/// outside the source become `fill`.
#[must_use]
pub fn crop(img: &Rgb8, x: u32, y: u32, w: u32, h: u32, fill: [u8; 3]) -> Rgb8 {
    img.crop(i64::from(x), i64::from(y), w, h, fill)
}

/// Crops the `w`×`h` rectangle at `(x, y)` and pastes it back at the same
/// position on an `orig_w × orig_h` canvas of `fill`.
///
/// This models the "screenshot with known crop parameters" attack: the
/// attacker cut a region out of the image, the defender knows exactly which
/// region, so the surroundings are restored as flat `fill` before extraction.
/// Parts of the rectangle that fall outside the canvas are clipped.
#[allow(clippy::too_many_arguments)] // the signature is fixed by the CLI contract
#[must_use]
pub fn crop_pad_back(
    img: &Rgb8,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    orig_w: u32,
    orig_h: u32,
    fill: [u8; 3],
) -> Rgb8 {
    let piece = crop(img, x, y, w, h, fill);
    let mut canvas = Rgb8::filled(orig_w, orig_h, fill);
    canvas.paste(&piece, i64::from(x), i64::from(y));
    canvas
}

/// Cuts a fraction `f` off the top and bottom edge and pads the canvas back
/// to the original size (`cropv:<f>` — the original project's vertical crop
/// with padding).
/// `f` is clamped to `[0, 0.5]` (0.5 empties the axis); a degenerate value
/// returns a copy.
#[must_use]
pub fn crop_v(img: &Rgb8, f: f64, fill: [u8; 3]) -> Rgb8 {
    let cut = axis_cut(img.h, f);
    let h = img.h.saturating_sub(2 * cut);
    crop_pad_back(img, 0, cut, img.w, h, img.w, img.h, fill)
}

/// [`crop_v`] for the left and right edges (`croph:<f>` — the horizontal
/// counterpart).
#[must_use]
pub fn crop_h(img: &Rgb8, f: f64, fill: [u8; 3]) -> Rgb8 {
    let cut = axis_cut(img.w, f);
    let w = img.w.saturating_sub(2 * cut);
    crop_pad_back(img, cut, 0, w, img.h, img.w, img.h, fill)
}

fn axis_cut(len: u32, f: f64) -> u32 {
    if !f.is_finite() || f <= 0.0 {
        return 0;
    }
    ((f64::from(len) * f).floor() as u32).min(len / 2)
}

/// Multiplies every channel by `ratio` and clamps to `0..=255`.
///
/// A non-finite `ratio` yields an unchanged copy; a negative `ratio` clamps
/// to black.
#[must_use]
pub fn brightness(img: &Rgb8, ratio: f64) -> Rgb8 {
    if !ratio.is_finite() {
        return img.clone();
    }
    let mut out = img.clone();
    for v in &mut out.data {
        *v = (f64::from(*v) * ratio).round_ties_even().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Converts to greyscale with the BT.601 luma weights
/// (`0.299 R + 0.587 G + 0.114 B`, rounded half to even), the same luma the
/// watermark's Y plane uses. Every channel of a pixel becomes that value.
#[must_use]
pub fn grayscale(img: &Rgb8) -> Rgb8 {
    let mut out = img.clone();
    for px in out.data.chunks_exact_mut(3) {
        let y = (0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2]))
            .round_ties_even()
            .clamp(0.0, 255.0) as u8;
        px.copy_from_slice(&[y, y, y]);
    }
    out
}

/// Rotates around the image centre by `degrees` (positive is clockwise on
/// screen, where y grows downwards), sampling bilinearly on the same canvas;
/// pixels whose source falls outside the image become `fill`.
///
/// A multiple of 360° is an exact copy; a non-finite angle yields an
/// unchanged copy.
#[must_use]
pub fn rotate(img: &Rgb8, degrees: f64, fill: [u8; 3]) -> Rgb8 {
    if !degrees.is_finite() || degrees % 360.0 == 0.0 {
        return img.clone();
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (img.w, img.h);
    // Pixel centres sit on integer coordinates; the centre of the canvas is
    // (cx, cy), a half-pixel position for even dimensions.
    let (cx, cy) = ((f64::from(w) - 1.0) * 0.5, (f64::from(h) - 1.0) * 0.5);
    // A sample up to half a pixel beyond the outermost pixel centre still
    // belongs to that edge pixel; further out it is `fill`.
    let (max_x, max_y) = (f64::from(w) - 0.5, f64::from(h) - 0.5);
    let mut out = Rgb8::filled(w, h, fill);
    for y in 0..h {
        let dy = f64::from(y) - cy;
        for x in 0..w {
            let dx = f64::from(x) - cx;
            // Inverse mapping: rotate the offset from the centre back by the
            // same angle to find where this destination pixel comes from.
            let sx = cx + cos * dx + sin * dy;
            let sy = cy - sin * dx + cos * dy;
            if sx < -0.5 || sy < -0.5 || sx > max_x || sy > max_y {
                continue;
            }
            out.set(i64::from(x), i64::from(y), bilinear(img, sx, sy));
        }
    }
    out
}

/// Bilinear sample at pixel-centre coordinates `(sx, sy)`; neighbours are
/// clamped at the edges. The caller guarantees `sx`/`sy` lie within the
/// half-pixel border of the image.
fn bilinear(img: &Rgb8, sx: f64, sy: f64) -> [u8; 3] {
    let (w, h) = (img.w as usize, img.h as usize);
    let (x0f, y0f) = (sx.floor(), sy.floor());
    let (fx, fy) = (sx - x0f, sy - y0f);
    // Both neighbours are clamped to the image, so the outermost half-pixel
    // band extends the edge pixel instead of extrapolating beyond it.
    let x0 = (x0f.max(0.0) as usize).min(w - 1);
    let y0 = (y0f.max(0.0) as usize).min(h - 1);
    let x1 = ((x0f + 1.0).max(0.0) as usize).min(w - 1);
    let y1 = ((y0f + 1.0).max(0.0) as usize).min(h - 1);
    let p00 = pixel(img, x0, y0);
    let p10 = pixel(img, x1, y0);
    let p01 = pixel(img, x0, y1);
    let p11 = pixel(img, x1, y1);
    std::array::from_fn(|k| {
        let top = f64::from(p00[k]) * (1.0 - fx) + f64::from(p10[k]) * fx;
        let bottom = f64::from(p01[k]) * (1.0 - fx) + f64::from(p11[k]) * fx;
        let v = top * (1.0 - fy) + bottom * fy;
        v.round_ties_even().clamp(0.0, 255.0) as u8
    })
}

/// The pixel at `(x, y)` for in-bounds `usize` coordinates.
fn pixel(img: &Rgb8, x: usize, y: usize) -> [u8; 3] {
    let i = (y * img.w as usize + x) * Rgb8::BPP;
    [img.data[i], img.data[i + 1], img.data[i + 2]]
}
