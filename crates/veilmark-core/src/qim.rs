//! Dithered Quantisation Index Modulation.
//!
//! Each block carries one bit in the phase of a singular value `s` on a
//! lattice of step `d`:
//!
//! ```text
//! embed:   s' = δ + d · (⌊(s − δ) / d⌋ + ¼ + ½·bit)
//! extract: r = ((s − δ) mod d) / d  ∈ [0, 1)      bit = r > ½
//! ```
//!
//! `δ ∈ [0, d)` is a secret per-block offset (the *dither*). Without it the
//! lattice is the same in every block and a JPEG quantiser grid can align
//! with it globally — the "dead zone" where a whole image loses a fifth of
//! its bits at one quality setting while the neighbouring ones stay near
//! zero. With the dither
//! every block sits at a different phase, so the attack produces independent
//! per-block errors that averaging and the convolutional code can absorb.

/// Distance on the unit circle between two phases in `[0, 1)`.
#[inline]
#[must_use]
fn circ_dist(a: f64, b: f64) -> f64 {
    let x = (a - b).abs() % 1.0;
    if x > 0.5 {
        1.0 - x
    } else {
        x
    }
}

/// Moves `s` onto the lattice point encoding `bit`, keeping the singular
/// value non-negative (adding whole steps `d` preserves the phase).
#[must_use]
pub fn embed_value(s: f64, d: f64, delta: f64, bit: bool) -> f64 {
    embed_value_capped(s, d, delta, bit, None)
}

/// [`embed_value`] with an optional upper bound. Every lattice point `d`
/// apart encodes the same bit, so among the candidates the one nearest to
/// `s` that lies in `[0, cap]` is chosen; `cap` is what keeps near-white
/// blocks from pushing pixels past 255 (where clipping would erase the
/// phase). Falls back to the plain nearest point if no candidate fits.
#[must_use]
pub fn embed_value_capped(s: f64, d: f64, delta: f64, bit: bool, cap: Option<f64>) -> f64 {
    let k = ((s - delta) / d).floor();
    let phase = 0.25 + if bit { 0.5 } else { 0.0 };
    let lower = delta + d * (k + phase);
    let candidates = [lower - d, lower, lower + d];
    let mut best = candidates[1];
    let mut best_dist = f64::INFINITY;
    for &c in &candidates {
        if c < 0.0 || cap.is_some_and(|m| c > m) {
            continue;
        }
        let dist = (c - s).abs();
        if dist < best_dist {
            best = c;
            best_dist = dist;
        }
    }
    if best_dist.is_finite() {
        return best;
    }
    let mut v = if (candidates[2] - s).abs() < (s - candidates[1]).abs() {
        candidates[2]
    } else {
        candidates[1]
    };
    while v < 0.0 {
        v += d;
    }
    v
}

/// [`embed_value`] variant for near-black blocks: picks the *smallest*
/// non-negative lattice point encoding `bit`. The s1 term is a bipolar
/// pattern whose negative half would clip at 0 on dark pixels, so the lower
/// its amplitude, the less is lost.
///
/// The choice does not depend on the current value: every lattice point is
/// `δ + d·(m + phase)`, whose smallest non-negative representative is
/// `(δ + d·phase) mod d`. `current` is accepted only for symmetry with
/// [`embed_value`].
#[must_use]
pub fn embed_value_lowest(current: f64, d: f64, delta: f64, bit: bool) -> f64 {
    let _ = current;
    let phase = 0.25 + if bit { 0.5 } else { 0.0 };
    (delta + d * phase).rem_euclid(d)
}

/// Phase of `s` in `[0, 1)`: `0.25` encodes 0, `0.75` encodes 1.
#[inline]
#[must_use]
pub fn extract_frac(s: f64, d: f64, delta: f64) -> f64 {
    let r = (s - delta) % d;
    (if r < 0.0 { r + d } else { r }) / d
}

/// Soft metric in `[-0.5, 0.5]`; sign is the hard decision (positive → 1),
/// magnitude is the margin. Computed from the circular distances to the two
/// lattice phases so that `0.25 → −0.5`, `0.75 → +0.5`, `0.5 → 0`.
#[inline]
#[must_use]
pub fn soft_metric(r: f64) -> f64 {
    circ_dist(r, 0.25) - circ_dist(r, 0.75)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undithered_lattice_and_minimal_displacement() {
        for s in [0.0, 5.0, 35.9, 36.0, 100.0, 1988.99] {
            let zero = embed_value(s, 36.0, 0.0, false);
            let one = embed_value(s, 36.0, 0.0, true);
            assert!(((zero - 9.0) / 36.0).fract() < 1e-9, "{zero}");
            assert!(((one - 27.0) / 36.0).fract() < 1e-9, "{one}");
            assert!(
                (zero - s).abs() <= 18.0 + 1e-9 || zero < 36.0,
                "{s} -> {zero}"
            );
            assert!((one - s).abs() <= 18.0 + 1e-9 || one < 36.0, "{s} -> {one}");
            assert!(zero >= 0.0 && one >= 0.0);
        }
    }

    #[test]
    fn roundtrip_for_any_dither() {
        let mut seed = 7u64;
        let mut rand = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 11) as f64) / ((1u64 << 53) as f64)
        };
        for d in [16.0, 20.0, 36.0, 48.0] {
            for _ in 0..2000 {
                let s = rand() * 3000.0;
                let delta = rand() * d;
                for bit in [false, true] {
                    let e = embed_value(s, d, delta, bit);
                    assert!(e >= 0.0, "negative singular value");
                    let r = extract_frac(e, d, delta);
                    assert_eq!(r > 0.5, bit, "s={s} d={d} δ={delta} bit={bit} r={r}");
                    assert!((soft_metric(r).abs() - 0.5).abs() < 1e-9);
                    // Moving by less than a quarter step keeps the bit.
                    let bumped = e + (if bit { -1.0 } else { 1.0 }) * d * 0.24;
                    let r2 = extract_frac(bumped, d, delta);
                    assert_eq!(r2 > 0.5, bit);
                }
            }
        }
    }

    #[test]
    fn capped_embedding_respects_the_cap_and_keeps_the_bit() {
        let s = 2040.0; // pure white block: 8 × 255
        let cap = s - 4.0;
        for delta in [0.0, 7.0, 30.0] {
            for bit in [false, true] {
                let v = embed_value_capped(s, 36.0, delta, bit, Some(cap));
                assert!(v <= cap + 1e-9, "{v}");
                assert!(v >= 0.0);
                assert_eq!(extract_frac(v, 36.0, delta) > 0.5, bit);
            }
        }
        // An impossible cap falls back to the nearest point.
        let v = embed_value_capped(s, 36.0, 0.0, true, Some(-1.0));
        assert!(extract_frac(v, 36.0, 0.0) > 0.5);
    }

    #[test]
    fn lowest_candidate_keeps_bit_and_minimises_amplitude() {
        for delta in [0.0, 3.0, 17.5] {
            for bit in [false, true] {
                let v = embed_value_lowest(0.0, 20.0, delta, bit);
                assert!((0.0..20.0).contains(&v), "{v}");
                assert!(bit == (extract_frac(v, 20.0, delta) > 0.5));
                assert!(embed_value_lowest(1000.0, 20.0, delta, bit) < 20.0);
            }
        }
    }

    #[test]
    fn nearest_candidate_is_within_half_a_step() {
        for i in 0..720 {
            let s = f64::from(i) * 0.5;
            for bit in [false, true] {
                let v = embed_value(s, 36.0, 0.0, bit);
                // Below half a step from zero the only legal points are ≥ 9 away.
                assert!(
                    (v - s).abs() <= 18.0 + 1e-9 || v < 36.0,
                    "s={s} bit={bit} v={v}"
                );
            }
        }
    }

    #[test]
    fn negative_intermediate_stays_in_phase() {
        // s = 0.5, δ = 10 → (s−δ)/d floors to −1 → raw value would be negative.
        let e = embed_value(0.5, 36.0, 10.0, false);
        assert!(e >= 0.0);
        let r = extract_frac(e, 36.0, 10.0);
        assert!((r - 0.25).abs() < 1e-9);
    }

    #[test]
    fn soft_metric_shape() {
        assert!((soft_metric(0.25) + 0.5).abs() < 1e-12);
        assert!((soft_metric(0.75) - 0.5).abs() < 1e-12);
        assert!(soft_metric(0.5).abs() < 1e-12);
        assert!(soft_metric(0.0).abs() < 1e-12);
        assert!(soft_metric(0.1) < 0.0);
        assert!(soft_metric(0.9) > 0.0);
        assert!((soft_metric(0.35) + 0.3).abs() < 1e-12);
    }

    #[test]
    fn extract_frac_handles_negatives() {
        assert!((extract_frac(-3.0, 10.0, 0.0) - 0.7).abs() < 1e-12);
        assert!((extract_frac(0.0, 10.0, 4.0) - 0.6).abs() < 1e-12);
    }
}
