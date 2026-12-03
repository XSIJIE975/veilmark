//! MT19937 — the deterministic generator behind every secret parameter.
//!
//! The sequence is part of the watermark *format*: embedder and extractor
//! must derive identical shuffle tables and dither offsets from
//! [`Keys::block_seed`](crate::Keys::block_seed), and identical coded-bit
//! permutations from [`Keys::payload_seed`](crate::Keys::payload_seed).
//! Changing any draw order here changes the format.

/// A 32-bit-seeded MT19937 generator.
#[derive(Debug, Clone)]
pub struct Mt19937 {
    state: [u32; N],
    index: usize,
}

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908_b0df;
const UPPER: u32 = 0x8000_0000;
const LOWER: u32 = 0x7fff_ffff;

impl Mt19937 {
    /// Creates a generator from a 32-bit seed (the classic `init_genrand`).
    #[must_use]
    pub fn new(seed: u32) -> Self {
        let mut state = [0u32; N];
        state[0] = seed;
        for i in 1..N {
            state[i] = 1812433253u32
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self { state, index: N }
    }

    fn twist(&mut self) {
        for i in 0..N {
            let y = (self.state[i] & UPPER) | (self.state[(i + 1) % N] & LOWER);
            self.state[i] =
                self.state[(i + M) % N] ^ (y >> 1) ^ if y & 1 != 0 { MATRIX_A } else { 0 };
        }
        self.index = 0;
    }

    /// Next raw 32-bit output.
    #[must_use]
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// Uniform in `[0, 1)` with 53 bits of resolution (two 32-bit draws).
    #[must_use]
    pub fn next_f64(&mut self) -> f64 {
        let a = f64::from(self.next_u32() >> 5);
        let b = f64::from(self.next_u32() >> 6);
        (a * 67108864.0 + b) / 9007199254740992.0
    }

    /// Uniform in `[0, scale)`.
    #[must_use]
    pub fn next_below(&mut self, scale: f64) -> f64 {
        self.next_f64() * scale
    }

    /// Uniform integer in `[0, max]` (inclusive), by rejection sampling on
    /// a power-of-two mask. Draws `max == 0` consume nothing.
    #[must_use]
    pub fn interval_inclusive(&mut self, max: u32) -> u32 {
        if max == 0 {
            return 0;
        }
        let mut mask = max;
        mask |= mask >> 1;
        mask |= mask >> 2;
        mask |= mask >> 4;
        mask |= mask >> 8;
        mask |= mask >> 16;
        loop {
            let v = self.next_u32() & mask;
            if v <= max {
                return v;
            }
        }
    }

    /// Fisher–Yates permutation of `0..n` run from the top down.
    /// `perm[k]` is the original index that ends up at position `k`.
    #[must_use]
    pub fn shuffle_perm(&mut self, n: usize) -> Vec<usize> {
        let mut p: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = self.interval_inclusive(i as u32) as usize;
            p.swap(i, j);
        }
        p
    }

    /// A pseudo-random permutation of `0..16`, by sorting 16 random doubles
    /// (ties are impossible in practice; the sort is stable on index).
    #[must_use]
    pub fn shuffle16(&mut self) -> [u8; 16] {
        let mut vals = [0f64; 16];
        for v in &mut vals {
            *v = self.next_f64();
        }
        let mut idx: [usize; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        idx.sort_by(|&a, &b| {
            vals[a]
                .partial_cmp(&vals[b])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut out = [0u8; 16];
        for (k, &i) in idx.iter().enumerate() {
            out[k] = i as u8;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference values produced by numpy's legacy `RandomState(5678)`.
    #[test]
    fn matches_reference_doubles() {
        let mut r = Mt19937::new(5678);
        let expect = [
            0.4893269800108977,
            0.05933244265166393,
            0.36620242558825944,
            0.5188654396289326,
        ];
        for e in expect {
            assert!((r.next_f64() - e).abs() < 1e-16);
        }
    }

    // Reference permutations from `numpy.random.RandomState(seed).shuffle(arange(n))`.
    #[test]
    fn matches_reference_shuffles() {
        let mut r = Mt19937::new(5678);
        assert_eq!(r.shuffle_perm(10), vec![0, 1, 8, 3, 5, 9, 2, 6, 7, 4]);
        let mut r = Mt19937::new(1);
        assert_eq!(
            r.shuffle_perm(16),
            vec![3, 13, 7, 2, 6, 10, 4, 1, 14, 0, 15, 9, 8, 12, 11, 5]
        );
        let mut r = Mt19937::new(1234);
        assert_eq!(
            r.shuffle_perm(16),
            vec![13, 11, 0, 12, 14, 2, 10, 7, 1, 9, 8, 4, 5, 6, 3, 15]
        );
    }

    #[test]
    fn shuffle_of_zero_or_one_is_identity_without_draws() {
        let mut a = Mt19937::new(7);
        assert!(a.shuffle_perm(0).is_empty());
        assert!(a.shuffle_perm(1) == vec![0]);
        let mut b = Mt19937::new(7);
        assert_eq!(a.next_u32(), b.next_u32());
    }

    #[test]
    fn shuffle16_is_a_permutation() {
        let mut r = Mt19937::new(99);
        for _ in 0..100 {
            let s = r.shuffle16();
            let mut sorted = s;
            sorted.sort_unstable();
            assert_eq!(
                sorted,
                [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
            );
        }
    }

    #[test]
    fn interval_is_inclusive_and_in_range() {
        let mut r = Mt19937::new(3);
        let mut seen_max = false;
        for _ in 0..10_000 {
            let v = r.interval_inclusive(5);
            assert!(v <= 5);
            seen_max |= v == 5;
        }
        assert!(seen_max);
    }

    #[test]
    fn below_stays_in_range() {
        let mut r = Mt19937::new(3);
        for _ in 0..10_000 {
            let v = r.next_below(36.0);
            assert!((0.0..36.0).contains(&v));
        }
    }
}
