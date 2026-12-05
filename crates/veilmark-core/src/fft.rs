//! Radix-2 complex FFT (iterative Cooley–Tukey) for power-of-two lengths.
//!
//! The only consumer is the screen watermark's pilot lock
//! ([`crate::screen`]), which cross-correlates two 256×256 planes for every
//! candidate tile period. Done directly that costs 2³² multiply-adds per
//! candidate; with the FFT it is about 10⁷. Everything accumulates in `f64`,
//! and the result only feeds an arg-max and a z-score, so last-bit
//! differences between platforms cannot change what a screenshot decodes to.

use std::f64::consts::PI;

/// Precomputed bit-reversal and twiddle tables for one FFT length.
///
/// A sequence does not have to be contiguous: every method addresses element
/// `i` at `base + i · stride`, so the column pass of a 2-D transform needs
/// no transpose.
#[derive(Debug, Clone)]
pub struct Fft {
    n: usize,
    rev: Vec<usize>,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Fft {
    /// Tables for a transform of `n ≥ 2` elements.
    ///
    /// # Panics
    /// If `n` is not a power of two (a programming error: every length comes
    /// from a constant).
    #[must_use]
    pub fn new(n: usize) -> Self {
        assert!(
            n.is_power_of_two() && n >= 2,
            "FFT length must be a power of two, got {n}"
        );
        let bits = 32 - n.trailing_zeros();
        let rev = (0..n)
            .map(|i| ((i as u32).reverse_bits() >> bits) as usize)
            .collect();
        let (cos, sin) = (0..n / 2)
            .map(|k| {
                let a = -2.0 * PI * (k as f64) / (n as f64);
                (a.cos(), a.sin())
            })
            .unzip();
        Self { n, rev, cos, sin }
    }

    /// Forward transform in place (`X[k] = Σ x[j] · e^(−2πi·jk/n)`).
    ///
    /// # Panics
    /// If either slice is shorter than `base + (n − 1) · stride + 1`.
    pub fn forward(&self, re: &mut [f64], im: &mut [f64], base: usize, stride: usize) {
        let n = self.n;
        let end = base + (n - 1) * stride + 1;
        assert!(re.len() >= end && im.len() >= end, "FFT slice too short");
        for i in 0..n {
            let j = self.rev[i];
            if j > i {
                re.swap(base + i * stride, base + j * stride);
                im.swap(base + i * stride, base + j * stride);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            for start in (base..base + n * stride).step_by(len * stride) {
                for k in 0..half {
                    let (wr, wi) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k * stride, start + (k + half) * stride);
                    let (xr, xi) = (re[b], im[b]);
                    let tr = xr * wr - xi * wi;
                    let ti = xr * wi + xi * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len *= 2;
        }
    }

    /// Inverse transform in place, scaled by `1 / n`.
    ///
    /// # Panics
    /// As [`Self::forward`].
    pub fn inverse(&self, re: &mut [f64], im: &mut [f64], base: usize, stride: usize) {
        for i in 0..self.n {
            im[base + i * stride] = -im[base + i * stride];
        }
        self.forward(re, im, base, stride);
        let scale = 1.0 / (self.n as f64);
        for i in 0..self.n {
            let at = base + i * stride;
            re[at] *= scale;
            im[at] = -im[at] * scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        f64::from(((*seed >> 11) & 0xFFFF_FFFF) as u32) / 4294967295.0
    }

    /// Definition of the DFT, O(n²), for comparison.
    fn naive_dft(re: &[f64], im: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let n = re.len();
        (0..n)
            .map(|k| {
                let mut sr = 0.0;
                let mut si = 0.0;
                for j in 0..n {
                    let a = -2.0 * PI * ((k * j) % n) as f64 / n as f64;
                    sr += re[j] * a.cos() - im[j] * a.sin();
                    si += re[j] * a.sin() + im[j] * a.cos();
                }
                (sr, si)
            })
            .unzip()
    }

    #[test]
    fn matches_the_definition() {
        let mut seed = 11u64;
        for n in [2usize, 8, 64, 256] {
            let re: Vec<f64> = (0..n).map(|_| lcg(&mut seed) - 0.5).collect();
            let im: Vec<f64> = (0..n).map(|_| lcg(&mut seed) - 0.5).collect();
            let mut gre = re.clone();
            let mut gim = im.clone();
            Fft::new(n).forward(&mut gre, &mut gim, 0, 1);
            let (wr, wi) = naive_dft(&re, &im);
            for k in 0..n {
                assert!((gre[k] - wr[k]).abs() < 1e-9, "n={n} re[{k}]");
                assert!((gim[k] - wi[k]).abs() < 1e-9, "n={n} im[{k}]");
            }
        }
    }

    #[test]
    fn round_trip_including_strided_layout() {
        let n = 16;
        let fft = Fft::new(n);
        // Two interleaved sequences of 16 points each, stride 2.
        let mut re: Vec<f64> = (0..2 * n).map(|i| ((i * 37) % 101) as f64 - 50.0).collect();
        let mut im: Vec<f64> = (0..2 * n).map(|i| ((i * 53) % 97) as f64 - 48.0).collect();
        let (want_re, want_im) = (re.clone(), im.clone());
        for base in [0, 1] {
            fft.forward(&mut re, &mut im, base, 2);
            fft.inverse(&mut re, &mut im, base, 2);
        }
        for i in 0..2 * n {
            assert!((re[i] - want_re[i]).abs() < 1e-9);
            assert!((im[i] - want_im[i]).abs() < 1e-9);
        }
    }

    #[test]
    fn impulse_is_flat_and_tone_is_two_peaks() {
        let n = 32;
        let fft = Fft::new(n);
        let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
        re[0] = 1.0;
        fft.forward(&mut re, &mut im, 0, 1);
        assert!(re.iter().all(|&v| v == 1.0));
        assert!(im.iter().all(|&v| v == 0.0));

        let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
        for (x, v) in re.iter_mut().enumerate() {
            *v = (2.0 * PI * 5.0 * x as f64 / n as f64).cos();
        }
        fft.forward(&mut re, &mut im, 0, 1);
        assert!((re[5] - n as f64 / 2.0).abs() < 1e-9);
        assert!((re[n - 5] - n as f64 / 2.0).abs() < 1e-9);
        assert!(re
            .iter()
            .enumerate()
            .all(|(k, &v)| k == 5 || k == n - 5 || v.abs() < 1e-9));
    }
}
