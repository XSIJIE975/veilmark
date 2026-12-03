//! Top-two singular triplets of a 4×4 matrix.
//!
//! Only `s0` and `s1` (with their singular vectors) are needed — the
//! watermark modifies exactly those two — so we diagonalise the symmetric
//! 4×4 matrix `AᵀA` with cyclic Jacobi rotations and recover `u = A v / s`.
//! The convergence test is *relative* to `‖AᵀA‖²`, so blocks with pixel-scale
//! singular values (≈10³) terminate after a handful of sweeps instead of
//! running the iteration cap.

/// The two largest singular values with their singular vectors.
#[derive(Debug, Clone, PartialEq)]
pub struct Svd2 {
    /// Largest singular value.
    pub s0: f64,
    /// Left singular vector of `s0`.
    pub u0: [f64; 4],
    /// Right singular vector of `s0`.
    pub v0: [f64; 4],
    /// Second largest singular value.
    pub s1: f64,
    /// Left singular vector of `s1` (orthogonal to `u0`).
    pub u1: [f64; 4],
    /// Right singular vector of `s1` (orthogonal to `v0`).
    pub v1: [f64; 4],
}

#[inline]
fn dot4(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

#[must_use]
fn mat_vec4(a: &[f64; 16], v: &[f64; 4]) -> [f64; 4] {
    let mut out = [0f64; 4];
    for (r, o) in out.iter_mut().enumerate() {
        *o = a[r * 4] * v[0] + a[r * 4 + 1] * v[1] + a[r * 4 + 2] * v[2] + a[r * 4 + 3] * v[3];
    }
    out
}

#[must_use]
fn ata(a: &[f64; 16]) -> [[f64; 4]; 4] {
    let mut m = [[0f64; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[k * 4 + i] * a[k * 4 + j];
            }
            m[i][j] = s;
        }
    }
    m
}

/// Cyclic Jacobi on a symmetric 4×4 matrix. Returns eigenvalues sorted
/// descending and (optionally) the eigenvectors as columns.
#[allow(clippy::needless_range_loop)] // symmetric-matrix rotations read best as indices
fn jacobi(mut a: [[f64; 4]; 4], want_vectors: bool) -> ([f64; 4], [[f64; 4]; 4]) {
    let mut v = [[0f64; 4]; 4];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    let norm2: f64 = a.iter().flat_map(|r| r.iter()).map(|x| x * x).sum();
    // After convergence the off-diagonal residue sits at ~ε²·‖A‖² ≈ 5e-32·norm2;
    // 1e-28·norm2 is comfortably above that floor and far below any real rotation.
    let tol = 1e-28 * norm2;
    for _ in 0..50 {
        let mut off = 0.0;
        for p in 0..4 {
            for q in (p + 1)..4 {
                off += a[p][q] * a[p][q];
            }
        }
        if off <= tol {
            break;
        }
        for p in 0..3 {
            for q in (p + 1)..4 {
                let apq = a[p][q];
                if apq * apq <= tol {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * apq);
                let t = if theta >= 0.0 {
                    1.0 / (theta + (theta * theta + 1.0).sqrt())
                } else {
                    -1.0 / (-theta + (theta * theta + 1.0).sqrt())
                };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                let app = a[p][p];
                let aqq = a[q][q];
                a[p][p] = c * c * app - 2.0 * c * s * apq + s * s * aqq;
                a[q][q] = s * s * app + 2.0 * c * s * apq + c * c * aqq;
                a[p][q] = 0.0;
                a[q][p] = 0.0;
                for k in 0..4 {
                    if k != p && k != q {
                        let akp = a[k][p];
                        let akq = a[k][q];
                        a[k][p] = c * akp - s * akq;
                        a[p][k] = a[k][p];
                        a[k][q] = s * akp + c * akq;
                        a[q][k] = a[k][q];
                    }
                    if want_vectors {
                        let vkp = v[k][p];
                        let vkq = v[k][q];
                        v[k][p] = c * vkp - s * vkq;
                        v[k][q] = s * vkp + c * vkq;
                    }
                }
            }
        }
    }
    let mut order = [0usize, 1, 2, 3];
    order.sort_by(|&i, &j| {
        a[j][j]
            .partial_cmp(&a[i][i])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut evals = [0f64; 4];
    let mut evecs = [[0f64; 4]; 4];
    for (col, &i) in order.iter().enumerate() {
        evals[col] = a[i][i];
        for (r, row) in evecs.iter_mut().enumerate() {
            row[col] = v[r][i];
        }
    }
    (evals, evecs)
}

/// Unit vector orthogonal to `u` (deterministic fallback for rank-deficient blocks).
fn orthogonal_unit(u: &[f64; 4]) -> [f64; 4] {
    for axis in 0..4 {
        let mut cand = [0f64; 4];
        cand[axis] = 1.0;
        let d = dot4(&cand, u);
        for (c, ui) in cand.iter_mut().zip(u) {
            *c -= d * ui;
        }
        let n = dot4(&cand, &cand).sqrt();
        if n > 1e-6 {
            for c in &mut cand {
                *c /= n;
            }
            return cand;
        }
    }
    [1.0, 0.0, 0.0, 0.0]
}

/// Top-two singular triplets of the row-major 4×4 matrix `a`.
#[must_use]
pub fn svd_top2(a: &[f64; 16]) -> Svd2 {
    let (evals, evecs) = jacobi(ata(a), true);
    let s0 = evals[0].max(0.0).sqrt();
    let s1 = evals[1].max(0.0).sqrt();
    let v0 = [evecs[0][0], evecs[1][0], evecs[2][0], evecs[3][0]];
    let v1 = [evecs[0][1], evecs[1][1], evecs[2][1], evecs[3][1]];
    let mut u0 = mat_vec4(a, &v0);
    let mut u1 = mat_vec4(a, &v1);

    if s0 > 1e-9 {
        for x in &mut u0 {
            *x /= s0;
        }
        let n = dot4(&u0, &u0).sqrt();
        if n > 1e-9 {
            for x in &mut u0 {
                *x /= n;
            }
        } else {
            u0 = [1.0, 0.0, 0.0, 0.0];
        }
    } else {
        u0 = [1.0, 0.0, 0.0, 0.0];
    }

    if s1 > 1e-9 {
        for x in &mut u1 {
            *x /= s1;
        }
    }
    // Force orthonormality against u0 (rank-deficient blocks).
    let d = dot4(&u1, &u0);
    for (u, u0i) in u1.iter_mut().zip(&u0) {
        *u -= d * u0i;
    }
    let n = dot4(&u1, &u1).sqrt();
    if n > 1e-6 {
        for x in &mut u1 {
            *x /= n;
        }
    } else {
        u1 = orthogonal_unit(&u0);
    }

    Svd2 {
        s0,
        u0,
        v0,
        s1,
        u1,
        v1,
    }
}

/// Only the two largest singular values (extraction path: no vectors needed).
#[must_use]
pub fn svd_top2_values(a: &[f64; 16]) -> (f64, f64) {
    let (evals, _) = jacobi(ata(a), false);
    (evals[0].max(0.0).sqrt(), evals[1].max(0.0).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_block() -> [f64; 16] {
        [
            1988.9942626953125,
            4.079_520_225_524_902,
            0.577_488_481_998_443_6,
            -0.852_615_356_445_312_5,
            -0.290_419_667_959_213_26,
            0.299_087_524_414_062_5,
            -1.485_792_875_289_917,
            -3.713_523_387_908_935_5,
            -2.139_042_854_309_082,
            -3.974_196_434_020_996,
            -1.145_719_170_570_373_5,
            -0.789_283_335_208_892_8,
            -0.379_170_656_204_223_63,
            0.777_254_521_846_771_2,
            1.308_909_058_570_861_8,
            1.633_911_132_812_5,
        ]
    }

    #[test]
    #[allow(clippy::needless_range_loop)]
    fn matches_numpy_reference() {
        // numpy f32 SVD of this block: s = [1988.9998779296875, 5.000014781951904, ...]
        let sv = svd_top2(&reference_block());
        assert!((sv.s0 - 1988.9998779296875).abs() < 1e-3, "s0={}", sv.s0);
        assert!((sv.s1 - 5.000_014_781_951_904).abs() < 1e-3, "s1={}", sv.s1);
        for (v, u, s) in [(&sv.v0, &sv.u0, sv.s0), (&sv.v1, &sv.u1, sv.s1)] {
            let av = mat_vec4(&reference_block(), v);
            for r in 0..4 {
                assert!((av[r] - s * u[r]).abs() < 1e-6, "residual {r}");
            }
        }
        assert!(dot4(&sv.u0, &sv.u1).abs() < 1e-9);
        assert!(dot4(&sv.v0, &sv.v1).abs() < 1e-9);
        let (a, b) = svd_top2_values(&reference_block());
        assert!((a - sv.s0).abs() < 1e-9 && (b - sv.s1).abs() < 1e-9);
    }

    #[test]
    fn rank_one_block() {
        // A = k · e2 e3ᵀ  →  s0 = k, everything else 0.
        let mut a = [0f64; 16];
        a[2 * 4 + 3] = 400.0;
        let sv = svd_top2(&a);
        assert!((sv.s0 - 400.0).abs() < 1e-9);
        assert!(sv.s1 < 1e-9);
        assert!((dot4(&sv.u0, &sv.u0) - 1.0).abs() < 1e-12);
        assert!(dot4(&sv.u0, &sv.u1).abs() < 1e-9);
        assert!(dot4(&sv.v0, &sv.v1).abs() < 1e-9);
    }

    #[test]
    fn zero_block_does_not_panic() {
        let sv = svd_top2(&[0f64; 16]);
        assert_eq!(sv.s0, 0.0);
        assert_eq!(sv.s1, 0.0);
    }

    #[test]
    fn pixel_scale_matrix_converges_quickly() {
        let mut a = [0f64; 16];
        for (i, v) in a.iter_mut().enumerate() {
            *v = ((i * 977) % 509) as f64 * 8.0;
        }
        let sv = svd_top2(&a);
        let av = mat_vec4(&a, &sv.v0);
        for (av_r, u_r) in av.iter().zip(&sv.u0) {
            assert!((av_r - sv.s0 * u_r).abs() < 1e-6 * sv.s0);
        }
    }

    #[test]
    fn sorted_descending() {
        let mut a = [0f64; 16];
        a[0] = 3.0;
        a[5] = 100.0;
        a[10] = 7.0;
        a[15] = 0.5;
        let (s0, s1) = svd_top2_values(&a);
        assert!((s0, s1) == (100.0, 7.0));
    }
}
