//! Orthonormal 4×4 DCT-II and its inverse.
//!
//! `C[u][x] = α(u) · cos((2x + 1) u π / 8)` with `α(0) = ½`, `α(u>0) = √½`.
//! Applied row-wise then column-wise; orthonormal, so the inverse is the
//! transpose and a round trip is exact up to float noise.

/// The 4×4 DCT basis, `C[u][x]`.
const C: [[f64; 4]; 4] = [
    [0.5, 0.5, 0.5, 0.5],
    [
        0.653_281_482_438_188_3,
        0.270_598_050_073_098_5,
        -0.270_598_050_073_098_5,
        -0.653_281_482_438_188_3,
    ],
    [0.5, -0.5, -0.5, 0.5],
    [
        0.270_598_050_073_098_5,
        -0.653_281_482_438_188_3,
        0.653_281_482_438_188_3,
        -0.270_598_050_073_098_5,
    ],
];

/// Forward transform `C · X · Cᵀ` of a row-major 4×4 block (computed in `f64`).
#[allow(clippy::needless_range_loop)] // explicit matrix indexing mirrors the definition
#[must_use]
pub fn dct4(x: &[f32; 16]) -> [f64; 16] {
    // Rows: t[i][j] = Σ_k C[i][k] · x[k][j]
    let mut t = [[0f64; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0;
            for (k, ck) in C[i].iter().enumerate() {
                s += ck * f64::from(x[k * 4 + j]);
            }
            t[i][j] = s;
        }
    }
    // Columns: out[i][j] = Σ_k t[i][k] · C[j][k]
    let mut out = [0f64; 16];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0;
            for (k, ck) in C[j].iter().enumerate() {
                s += t[i][k] * ck;
            }
            out[i * 4 + j] = s;
        }
    }
    out
}

/// Inverse transform `Cᵀ · Y · C`, rounded back to `f32`.
#[allow(clippy::needless_range_loop)]
#[must_use]
pub fn idct4(y: &[f64; 16]) -> [f32; 16] {
    // Rows: t[i][j] = Σ_k C[k][i] · y[k][j]
    let mut t = [[0f64; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += C[k][i] * y[k * 4 + j];
            }
            t[i][j] = s;
        }
    }
    // Columns: x[i][j] = Σ_k t[i][k] · C[k][j]
    let mut out = [0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += t[i][k] * C[k][j];
            }
            out[i * 4 + j] = s as f32;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut x = [0f32; 16];
        for (i, v) in x.iter_mut().enumerate() {
            *v = ((i as f32 * 7.3 + 1.7).sin() * 40.0) + 100.0;
        }
        let z = idct4(&dct4(&x));
        for i in 0..16 {
            assert!((x[i] - z[i]).abs() < 1e-3, "{i}: {} {}", x[i], z[i]);
        }
    }

    #[test]
    fn constant_block_has_only_dc() {
        let x = [7f32; 16];
        let y = dct4(&x);
        assert!((y[0] - 28.0).abs() < 1e-9);
        assert!(y[1..].iter().all(|v| v.abs() < 1e-9));
    }

    #[test]
    #[allow(clippy::needless_range_loop)]
    fn basis_is_orthonormal() {
        for i in 0..4 {
            for j in 0..4 {
                let dot: f64 = (0..4).map(|k| C[i][k] * C[j][k]).sum();
                let want = if i == j { 1.0 } else { 0.0 };
                assert!((dot - want).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn energy_is_preserved() {
        let mut x = [0f32; 16];
        for (i, v) in x.iter_mut().enumerate() {
            *v = (i * 31 % 97) as f32 - 48.0;
        }
        let y = dct4(&x);
        let ex: f64 = x.iter().map(|v| f64::from(*v).powi(2)).sum();
        let ey: f64 = y.iter().map(|v| v * v).sum();
        assert!((ex - ey).abs() / ex < 1e-9);
    }
}
