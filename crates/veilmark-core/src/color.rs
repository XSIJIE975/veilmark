//! BT.601 YUV conversion on `f32` pixels in `[0, 255]`.
//!
//! The watermark lives in the luma plane and, on coloured blocks, in the
//! chroma planes, so the conversion must be exactly reversible up to
//! rounding: `YUV2RGB(RGB2YUV(x)) ≈ x`.

/// RGB → YUV (U and V are offset by 0.5 so they stay in `[0, 1]`-scaled
/// range for 8-bit input, i.e. centred at 127.5).
#[inline]
#[must_use]
pub fn rgb_to_yuv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    // (b - y) * 0.492 + 0.5 * 255 expanded into a dot product.
    let u = -0.147_108 * r - 0.288_804 * g + 0.435_912 * b + 127.5;
    let v = 0.614_777 * r - 0.514_799 * g - 0.099_978 * b + 127.5;
    (y, u, v)
}

/// YUV → RGB (inverse of [`rgb_to_yuv`]).
#[inline]
#[must_use]
pub fn yuv_to_rgb(y: f32, u: f32, v: f32) -> (f32, f32, f32) {
    let u = u - 127.5;
    let v = v - 127.5;
    // Exact inverse of the forward matrix (OpenCV's 1.14 / 0.395 / 0.581 /
    // 2.032 are rounded and leave a ~0.05 colour shift per round trip).
    let (rv, gu, gv, bu): (f32, f32, f32, f32) = (
        1.140_251_f64 as f32,
        0.394_730_f64 as f32,
        0.580_810_f64 as f32,
        2.032_520_f64 as f32,
    );
    (y + rv * v, y - gu * u - gv * v, y + bu * u)
}

/// Clamp to `[0, 255]` and round half to even (what a lossless PNG writer
/// does with a float buffer; ties-to-even avoids a +0.5 bias).
#[inline]
#[must_use]
pub fn round_u8(x: f32) -> u8 {
    if x.is_nan() {
        0
    } else {
        x.clamp(0.0, 255.0).round_ties_even() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_is_exact_up_to_float_noise() {
        for r in [0f32, 1.0, 37.0, 128.0, 200.0, 255.0] {
            for g in [0f32, 64.0, 129.0, 255.0] {
                for b in [0f32, 3.0, 130.0, 254.0] {
                    let (y, u, v) = rgb_to_yuv(r, g, b);
                    let (r2, g2, b2) = yuv_to_rgb(y, u, v);
                    assert!(
                        (r - r2).abs() < 1e-3 && (g - g2).abs() < 1e-3 && (b - b2).abs() < 1e-3
                    );
                }
            }
        }
    }

    #[test]
    fn neutral_grey_is_around_127() {
        let (y, u, v) = rgb_to_yuv(127.0, 127.0, 127.0);
        assert!((y - 127.0).abs() < 1e-4);
        assert!((u - 127.5).abs() < 1e-4);
        assert!((v - 127.5).abs() < 1e-4);
    }

    #[test]
    fn rounding_is_half_to_even_and_clamps() {
        assert_eq!(round_u8(0.5), 0);
        assert_eq!(round_u8(1.5), 2);
        assert_eq!(round_u8(2.5), 2);
        assert_eq!(round_u8(-3.0), 0);
        assert_eq!(round_u8(300.0), 255);
        assert_eq!(round_u8(f32::NAN), 0);
    }
}
