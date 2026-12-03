//! Dependency-free bitmap containers and resampling used by the recovery
//! and attack tooling. The watermark itself works on raw byte slices; these
//! types exist so the CLI, `veilmark-recover` and `veilmark-attacks` do not
//! need an image crate to move pixels around.

use crate::error::{Error, Result};

macro_rules! buffer_type {
    ($name:ident, $bpp:expr, $doc:expr) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name {
            /// Width in pixels.
            pub w: u32,
            /// Height in pixels.
            pub h: u32,
            /// Row-major pixel data, `$bpp` bytes per pixel.
            pub data: Vec<u8>,
        }

        impl $name {
            /// Bytes per pixel.
            pub const BPP: usize = $bpp;

            /// A uniform image filled with `fill`.
            #[must_use]
            pub fn filled(w: u32, h: u32, fill: [u8; $bpp]) -> Self {
                let mut data = Vec::with_capacity(w as usize * h as usize * $bpp);
                for _ in 0..u64::from(w) * u64::from(h) {
                    data.extend_from_slice(&fill);
                }
                Self { w, h, data }
            }

            /// Wraps `data` after checking its length.
            ///
            /// # Errors
            /// [`Error::BufferLengthMismatch`] if the length is wrong.
            pub fn from_vec(w: u32, h: u32, data: Vec<u8>) -> Result<Self> {
                let expected = w as usize * h as usize * $bpp;
                if data.len() != expected {
                    return Err(Error::BufferLengthMismatch {
                        expected,
                        actual: data.len(),
                    });
                }
                Ok(Self { w, h, data })
            }

            /// The pixel at `(x, y)`, or the fill value if out of bounds.
            #[must_use]
            pub fn get(&self, x: i64, y: i64, fill: [u8; $bpp]) -> [u8; $bpp] {
                if x < 0 || y < 0 || x >= i64::from(self.w) || y >= i64::from(self.h) {
                    return fill;
                }
                let i = (y as usize * self.w as usize + x as usize) * $bpp;
                let mut px = [0u8; $bpp];
                px.copy_from_slice(&self.data[i..i + $bpp]);
                px
            }

            /// Overwrites the pixel at `(x, y)`; out-of-bounds writes are ignored.
            pub fn set(&mut self, x: i64, y: i64, px: [u8; $bpp]) {
                if x < 0 || y < 0 || x >= i64::from(self.w) || y >= i64::from(self.h) {
                    return;
                }
                let i = (y as usize * self.w as usize + x as usize) * $bpp;
                self.data[i..i + $bpp].copy_from_slice(&px);
            }

            /// Returns the `cw`×`ch` region starting at `(x, y)`; pixels
            /// outside the source take `fill`.
            #[must_use]
            pub fn crop(&self, x: i64, y: i64, cw: u32, ch: u32, fill: [u8; $bpp]) -> Self {
                let mut out = Self::filled(cw, ch, fill);
                for yy in 0..ch as i64 {
                    for xx in 0..cw as i64 {
                        out.set(xx, yy, self.get(x + xx, y + yy, fill));
                    }
                }
                out
            }

            /// Draws `src` with its top-left corner at `(x, y)`, clipping at
            /// the destination edges.
            pub fn paste(&mut self, src: &Self, x: i64, y: i64) {
                for sy in 0..i64::from(src.h) {
                    let dy = y + sy;
                    if dy < 0 || dy >= i64::from(self.h) {
                        continue;
                    }
                    for sx in 0..i64::from(src.w) {
                        let dx = x + sx;
                        if dx < 0 || dx >= i64::from(self.w) {
                            continue;
                        }
                        self.set(dx, dy, src.get(sx, sy, [0; $bpp]));
                    }
                }
            }

            /// Resamples to `new_w`×`new_h`: box-filter (area) averaging when
            /// downscaling, bilinear when upscaling.
            #[must_use]
            pub fn resize(&self, new_w: u32, new_h: u32) -> Self {
                if new_w == 0 || new_h == 0 {
                    return Self::filled(0, 0, [0; $bpp]);
                }
                if (new_w as f64 / f64::from(self.w)) < 1.0
                    || (new_h as f64 / f64::from(self.h)) < 1.0
                {
                    self.resize_area(new_w, new_h)
                } else {
                    self.resize_bilinear(new_w, new_h)
                }
            }

            /// Box-filter resampling (correct for any scale; best for downscaling).
            #[must_use]
            pub fn resize_area(&self, new_w: u32, new_h: u32) -> Self {
                let mut out = Self::filled(new_w, new_h, [0; $bpp]);
                let (fw, fh) = (
                    f64::from(self.w) / f64::from(new_w),
                    f64::from(self.h) / f64::from(new_h),
                );
                for y in 0..new_h {
                    let sy0 = f64::from(y) * fh;
                    let sy1 = sy0 + fh;
                    for x in 0..new_w {
                        let sx0 = f64::from(x) * fw;
                        let sx1 = sx0 + fw;
                        let mut acc = [0f64; $bpp];
                        let mut wsum = 0f64;
                        let iy0 = sy0.floor() as i64;
                        let iy1 = (sy1.ceil() as i64).min(i64::from(self.h));
                        let ix0 = sx0.floor() as i64;
                        let ix1 = (sx1.ceil() as i64).min(i64::from(self.w));
                        for yy in iy0..iy1 {
                            let wy = (((yy + 1) as f64).min(sy1) - (yy as f64).max(sy0)).max(0.0);
                            for xx in ix0..ix1 {
                                let wx =
                                    (((xx + 1) as f64).min(sx1) - (xx as f64).max(sx0)).max(0.0);
                                let wgt = wx * wy;
                                if wgt <= 0.0 {
                                    continue;
                                }
                                let px = self.get(xx, yy, [0; $bpp]);
                                for (a, p) in acc.iter_mut().zip(px) {
                                    *a += wgt * f64::from(p);
                                }
                                wsum += wgt;
                            }
                        }
                        let px: [u8; $bpp] = std::array::from_fn(|k| {
                            if wsum > 0.0 {
                                (acc[k] / wsum).round_ties_even().clamp(0.0, 255.0) as u8
                            } else {
                                0
                            }
                        });
                        out.set(i64::from(x), i64::from(y), px);
                    }
                }
                out
            }

            /// Bilinear resampling with pixel-centre mapping (clamped edges).
            ///
            /// An empty source yields an empty-fill image instead of a panic
            /// (a degenerate crop can produce a 0-pixel source).
            #[must_use]
            pub fn resize_bilinear(&self, new_w: u32, new_h: u32) -> Self {
                let mut out = Self::filled(new_w, new_h, [0; $bpp]);
                if self.w == 0 || self.h == 0 {
                    return out;
                }
                let (sx_ratio, sy_ratio) = (
                    f64::from(self.w) / f64::from(new_w),
                    f64::from(self.h) / f64::from(new_h),
                );
                for y in 0..new_h {
                    let sy = (f64::from(y) + 0.5) * sy_ratio - 0.5;
                    let y0 = sy.floor().clamp(0.0, f64::from(self.h) - 1.0);
                    let fy = sy - y0;
                    let y0 = y0 as usize;
                    let y1 = (y0 + 1).min(self.h as usize - 1);
                    for x in 0..new_w {
                        let sx = (f64::from(x) + 0.5) * sx_ratio - 0.5;
                        let x0 = sx.floor().clamp(0.0, f64::from(self.w) - 1.0);
                        let fx = sx - x0;
                        let x0 = x0 as usize;
                        let x1 = (x0 + 1).min(self.w as usize - 1);
                        let p00 = self.get(x0 as i64, y0 as i64, [0; $bpp]);
                        let p10 = self.get(x1 as i64, y0 as i64, [0; $bpp]);
                        let p01 = self.get(x0 as i64, y1 as i64, [0; $bpp]);
                        let p11 = self.get(x1 as i64, y1 as i64, [0; $bpp]);
                        let px: [f64; $bpp] = std::array::from_fn(|k| {
                            let top = f64::from(p00[k]) * (1.0 - fx) + f64::from(p10[k]) * fx;
                            let bot = f64::from(p01[k]) * (1.0 - fx) + f64::from(p11[k]) * fx;
                            top * (1.0 - fy) + bot * fy
                        });
                        let p: [u8; $bpp] = std::array::from_fn(|k| {
                            px[k].round_ties_even().clamp(0.0, 255.0) as u8
                        });
                        out.set(i64::from(x), i64::from(y), p);
                    }
                }
                out
            }
        }
    };
}

buffer_type!(Gray8, 1, "8-bit grayscale image.");
buffer_type!(Rgb8, 3, "8-bit RGB image (no alpha).");
buffer_type!(Rgba8, 4, "8-bit RGBA image.");

/// Deterministic synthetic "document page": light background, a gradient
/// photo block, dark text-like strokes, table lines and mild noise. The
/// noise keeps blocks full-rank (a well-conditioned SVD) and provides the
/// tonal headroom the watermark needs. Used by tests, benchmarks and
/// `veilmark gen`.
#[must_use]
pub fn document_like(w: u32, h: u32) -> Rgba8 {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut noise = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) % 13) as i32 - 6
    };
    let mut img = Rgba8::filled(w, h, [250, 250, 249, 255]);
    for y in 0..h {
        for x in 0..w {
            let mut px = [250i32, 250, 249];
            if (20..300).contains(&x) && (20..240).contains(&y) {
                px = [
                    (x * 6 / 10 + 30) as i32,
                    (y * 8 / 10 + 60) as i32,
                    ((x + y) * 4 / 10 + 80) as i32,
                ];
            }
            if y >= 280 && (y - 280) % 13 < 5 {
                let len = 20 + ((x / 7 * 13 + y / 13 * 29) % 11) * 9;
                if (20..len).contains(&x) {
                    px = [30, 30, 30];
                }
            }
            if (360..=620).contains(&x) && (280..390).contains(&y) && (y - 280) % 22 == 0 {
                px = [120, 120, 120];
            }
            let o = ((y * w + x) * 4) as usize;
            for (dst, p) in img.data[o..o + 3].iter_mut().zip(px) {
                *dst = (p + noise()).clamp(0, 255) as u8;
            }
        }
    }
    img
}

impl Rgb8 {
    /// BT.601 luma (`0.299 R + 0.587 G + 0.114 B`), rounded.
    #[must_use]
    pub fn to_gray(&self) -> Gray8 {
        let mut out = Gray8::filled(self.w, self.h, [0]);
        for (o, px) in out.data.iter_mut().zip(self.data.chunks_exact(3)) {
            let luma =
                0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2]);
            *o = luma.round_ties_even().clamp(0.0, 255.0) as u8;
        }
        out
    }
}

impl Rgba8 {
    /// Drops the alpha channel.
    #[must_use]
    pub fn to_rgb(&self) -> Rgb8 {
        let mut out = Rgb8::filled(self.w, self.h, [0; 3]);
        for (o, px) in out.data.chunks_exact_mut(3).zip(self.data.chunks_exact(4)) {
            o.copy_from_slice(&px[..3]);
        }
        out
    }

    /// Adds an opaque alpha channel.
    #[must_use]
    pub fn from_rgb(rgb: &Rgb8) -> Self {
        let mut out = Self::filled(rgb.w, rgb.h, [0, 0, 0, 255]);
        for (o, px) in out.data.chunks_exact_mut(4).zip(rgb.data.chunks_exact(3)) {
            o[..3].copy_from_slice(px);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_paste_and_fill() {
        let img = Rgb8::filled(10, 8, [1, 2, 3]);
        let c = img.crop(8, 6, 4, 4, [9, 9, 9]);
        assert_eq!(c.get(0, 0, [0; 3]), [1, 2, 3]);
        assert_eq!(c.get(3, 3, [0; 3]), [9, 9, 9]);
        let mut canvas = Rgb8::filled(6, 6, [0; 3]);
        canvas.paste(&Rgb8::filled(4, 4, [7; 3]), 4, 4);
        assert_eq!(canvas.get(5, 5, [0; 3]), [7; 3]);
        assert_eq!(canvas.get(0, 0, [0; 3]), [0; 3]);
    }

    #[test]
    fn area_resize_is_exact_for_integer_factors() {
        let mut img = Gray8::filled(8, 8, [0]);
        for y in 0..8 {
            for x in 0..8 {
                img.set(x as i64, y as i64, [(x * 16) as u8]);
            }
        }
        let small = img.resize_area(4, 4);
        assert_eq!(small.get(0, 0, [0]), [8]);
        assert_eq!(small.get(1, 0, [0]), [40]);
        assert_eq!(small.get(3, 0, [0]), [104]);
    }

    #[test]
    fn bilinear_upscale_reproduces_constant() {
        let img = Rgb8::filled(3, 3, [10, 20, 30]);
        let big = img.resize_bilinear(9, 7);
        assert_eq!(big.w, 9);
        assert_eq!(big.h, 7);
        assert!(big
            .data
            .iter()
            .enumerate()
            .all(|(i, v)| *v == [10, 20, 30][i % 3]));
    }

    #[test]
    fn resize_picks_area_for_downscale() {
        let img = Gray8::filled(10, 10, [100]);
        let s = img.resize(5, 5);
        assert_eq!(s.get(2, 2, [0]), [100]);
        let b = s.resize(10, 10);
        assert_eq!(b.get(0, 0, [0]), [100]);
    }

    #[test]
    fn conversions() {
        let rgb = Rgb8::filled(2, 2, [255, 0, 0]);
        assert_eq!(rgb.to_gray().data, [76u8; 4]);
        let rgba = Rgba8::from_rgb(&rgb);
        assert_eq!(rgba.data, [255u8, 0, 0, 255].repeat(4));
        assert_eq!(rgba.to_rgb(), rgb);
    }

    #[test]
    fn document_like_is_deterministic_and_varied() {
        let a = document_like(320, 240);
        let b = document_like(320, 240);
        assert_eq!(a, b);
        assert!(a.data.chunks_exact(4).any(|p| p[0] < 60));
        assert!(a.data.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn from_vec_checks_length() {
        assert!(Rgb8::from_vec(2, 2, vec![0; 11]).is_err());
        assert!(Rgb8::from_vec(2, 2, vec![0; 12]).is_ok());
    }

    #[test]
    fn bilinear_from_empty_source_returns_fill() {
        // A degenerate crop can produce a 0-pixel source; this used to panic
        // in `f64::clamp(0.0, -1.0)`.
        let empty = Rgb8::filled(0, 0, [0, 0, 0]);
        let out = empty.resize_bilinear(4, 3);
        assert_eq!((out.w, out.h), (4, 3));
        assert!(out.data.iter().all(|&b| b == 0));
    }
}
