//! One-level, orthonormal 2-D Haar wavelet transform.
//!
//! ```text
//! lo[x] = (src[2x] + src[2x+1]) / √2        hi[x] = (src[2x] − src[2x+1]) / √2
//! LL = lo-rows ∘ lo-cols   LH = lo-rows ∘ hi-cols   HL = hi-rows ∘ lo-cols   HH = hi-rows ∘ hi-cols
//! ```
//!
//! Only LL is watermarked; the other three bands are carried through
//! untouched (or not computed at all on the extraction path).

use std::f32::consts::FRAC_1_SQRT_2 as S;

/// All four sub-bands of a `w`×`h` plane (`w`, `h` even).
/// Returns `(LL, LH, HL, HH)`, each `w/2`×`h/2`.
#[must_use]
pub fn dwt2_full(src: &[f32], w: usize, h: usize) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>) {
    let hw = w / 2;
    let hh = h / 2;
    // Row pass: lo and hi per row.
    let mut lo = vec![0f32; hw * h];
    let mut hi = vec![0f32; hw * h];
    for y in 0..h {
        let row = y * w;
        let orow = y * hw;
        for x in 0..hw {
            let a = src[row + 2 * x];
            let b = src[row + 2 * x + 1];
            lo[orow + x] = (a + b) * S;
            hi[orow + x] = (a - b) * S;
        }
    }
    // Column pass on each of lo / hi.
    let mut ll = vec![0f32; hw * hh];
    let mut lh = vec![0f32; hw * hh];
    let mut hl = vec![0f32; hw * hh];
    let mut hhb = vec![0f32; hw * hh];
    for y in 0..hh {
        let l0 = (2 * y) * hw;
        let l1 = (2 * y + 1) * hw;
        let d = y * hw;
        for x in 0..hw {
            let a = lo[l0 + x];
            let b = lo[l1 + x];
            let c = hi[l0 + x];
            let e = hi[l1 + x];
            ll[d + x] = (a + b) * S;
            hl[d + x] = (a - b) * S;
            lh[d + x] = (c + e) * S;
            hhb[d + x] = (c - e) * S;
        }
    }
    (ll, lh, hl, hhb)
}

/// LL sub-band only (the extraction path never needs the detail bands).
#[must_use]
pub fn dwt2_ll(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    let hw = w / 2;
    let hh = h / 2;
    let mut lo = vec![0f32; hw * h];
    for y in 0..h {
        let row = y * w;
        let orow = y * hw;
        for x in 0..hw {
            lo[orow + x] = (src[row + 2 * x] + src[row + 2 * x + 1]) * S;
        }
    }
    let mut ll = vec![0f32; hw * hh];
    for y in 0..hh {
        let l0 = (2 * y) * hw;
        let l1 = (2 * y + 1) * hw;
        let d = y * hw;
        for x in 0..hw {
            ll[d + x] = (lo[l0 + x] + lo[l1 + x]) * S;
        }
    }
    ll
}

/// Inverse of [`dwt2_full`].
#[must_use]
pub fn idwt2(ll: &[f32], lh: &[f32], hl: &[f32], hh: &[f32], w: usize, h: usize) -> Vec<f32> {
    let hw = w / 2;
    let half_h = h / 2;
    let mut lo = vec![0f32; hw * h];
    let mut hi = vec![0f32; hw * h];
    for y in 0..half_h {
        let l0 = (2 * y) * hw;
        let l1 = (2 * y + 1) * hw;
        let d = y * hw;
        for x in 0..hw {
            let a = ll[d + x];
            let b = hl[d + x];
            let c = lh[d + x];
            let e = hh[d + x];
            lo[l0 + x] = (a + b) * S;
            lo[l1 + x] = (a - b) * S;
            hi[l0 + x] = (c + e) * S;
            hi[l1 + x] = (c - e) * S;
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let row = y * w;
        let orow = y * hw;
        for x in 0..hw {
            let a = lo[orow + x];
            let b = hi[orow + x];
            out[row + 2 * x] = (a + b) * S;
            out[row + 2 * x + 1] = (a - b) * S;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(w: usize, h: usize) -> Vec<f32> {
        (0..w * h)
            .map(|i| ((i * 7919 % 65521) as f32 / 65521.0) * 255.0)
            .collect()
    }

    #[test]
    fn roundtrip_is_exact_to_float_noise() {
        for (w, h) in [(8usize, 8usize), (64, 32), (320, 240)] {
            let src = sample(w, h);
            let (ll, lh, hl, hh) = dwt2_full(&src, w, h);
            let back = idwt2(&ll, &lh, &hl, &hh, w, h);
            for i in 0..w * h {
                assert!((src[i] - back[i]).abs() < 2e-3, "{w}x{h} @{i}");
            }
        }
    }

    #[test]
    fn ll_only_matches_full() {
        let (w, h) = (40usize, 24usize);
        let src = sample(w, h);
        let (ll, _, _, _) = dwt2_full(&src, w, h);
        let ll2 = dwt2_ll(&src, w, h);
        assert_eq!(ll, ll2);
    }

    #[test]
    fn constant_plane_lands_in_ll_only() {
        let (w, h) = (16usize, 16usize);
        let src = vec![10f32; w * h];
        let (ll, lh, hl, hh) = dwt2_full(&src, w, h);
        assert!(ll.iter().all(|&v| (v - 20.0).abs() < 1e-4));
        assert!(lh
            .iter()
            .chain(hl.iter())
            .chain(hh.iter())
            .all(|&v| v.abs() < 1e-4));
    }

    #[test]
    fn orthonormality_preserves_energy() {
        let (w, h) = (32usize, 32usize);
        let src = sample(w, h);
        let e_src: f32 = src.iter().map(|v| v * v).sum();
        let (ll, lh, hl, hh) = dwt2_full(&src, w, h);
        let e: f32 = ll
            .iter()
            .chain(lh.iter())
            .chain(hl.iter())
            .chain(hh.iter())
            .map(|v| v * v)
            .sum();
        assert!((e_src - e).abs() / e_src < 1e-5);
    }
}
