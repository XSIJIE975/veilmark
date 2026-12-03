//! Seed-driven noise: salt-and-pepper impulses and rectangle occlusion.
//!
//! Both attacks draw from a private 64-bit LCG so that the same seed always
//! reproduces the same result — a robustness report must be repeatable.

use veilmark_core::image::Rgb8;

/// Knuth's MMIX linear congruential generator. The full 64-bit state is the
/// output, so the bits used here (the top 53) enjoy the full 2^64 period.
struct Lcg {
    state: u64,
}

impl Lcg {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.state
    }

    /// Uniform in `[0, 1)` with 53-bit resolution.
    fn next_unit(&mut self) -> f64 {
        // The top 53 bits of the state are exactly representable in an f64.
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// Uniform integer in `0..span` (the caller guarantees `span > 0`).
    fn below(&mut self, span: u32) -> u32 {
        (self.next_u64() % u64::from(span)) as u32
    }
}

/// Sets each pixel to `value` with probability `ratio` (salt-and-pepper
/// noise), drawing from an LCG seeded with `seed`: the same `(ratio, seed)`
/// always yields the same result. `ratio` is clamped to `0..=1` (NaN → 0).
#[must_use]
pub fn salt_pepper(img: &Rgb8, ratio: f64, seed: u64, value: [u8; 3]) -> Rgb8 {
    let mut out = img.clone();
    let ratio = clamp_unit(ratio);
    let mut rng = Lcg::new(seed);
    for px in out.data.chunks_exact_mut(Rgb8::BPP) {
        if rng.next_unit() < ratio {
            px.copy_from_slice(&value);
        }
    }
    out
}

/// Blanks `n` rectangles, each about `ratio` of the width and `ratio` of the
/// height, at LCG-chosen positions with `fill`. The same `(n, ratio, seed)`
/// always yields the same result. `ratio` is clamped to `0..=1` (NaN → 0,
/// i.e. a no-op).
#[must_use]
pub fn occlude(img: &Rgb8, n: usize, ratio: f64, seed: u64, fill: [u8; 3]) -> Rgb8 {
    let mut out = img.clone();
    let ratio = clamp_unit(ratio);
    let rw = (f64::from(img.w) * ratio).round() as u32;
    let rh = (f64::from(img.h) * ratio).round() as u32;
    if n == 0 || rw == 0 || rh == 0 {
        return out;
    }
    let mut rng = Lcg::new(seed);
    for _ in 0..n {
        let x = rng.below(img.w - rw + 1);
        let y = rng.below(img.h - rh + 1);
        for yy in y..y + rh {
            for xx in x..x + rw {
                out.set(i64::from(xx), i64::from(yy), fill);
            }
        }
    }
    out
}

/// Clamps a probability-like parameter to `0..=1`, mapping NaN to 0.
fn clamp_unit(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
