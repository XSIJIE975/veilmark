//! Rate-½ convolutional code (constraint length 7, generators 133/171) with
//! soft-decision Viterbi decoding.
//!
//! Six zero tail bits terminate the trellis so the decoder can trace back
//! from the all-zero state. Inputs are bits (`0`/`1`); the decoder takes one
//! signed metric per coded bit — positive favours 1 — which is exactly what
//! the per-block QIM phase averages provide.

/// Constraint length.
pub const CONSTRAINT: usize = 7;
/// Number of memory elements (`K − 1`), also the tail length.
pub const TAIL: usize = CONSTRAINT - 1;
/// Generator polynomial 0 (octal 133).
pub const G0: u8 = 0o133;
/// Generator polynomial 1 (octal 171).
pub const G1: u8 = 0o171;

const STATES: usize = 1 << TAIL;

#[inline]
fn parity7(w: u8, g: u8) -> u8 {
    ((w & g).count_ones() & 1) as u8
}

/// One encoder step: feed `u` into `reg`, return the two coded bits.
#[inline]
fn step(reg: &mut u8, u: u8) -> (u8, u8) {
    let w = ((*reg << 1) | (u & 1)) & 0x7f;
    *reg = w & 0x3f;
    (parity7(w, G0), parity7(w, G1))
}

/// Encodes `info` (bits) into `2 · (len + 6)` coded bits.
#[must_use]
pub fn encode(info: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 * (info.len() + TAIL));
    let mut reg = 0u8;
    for &u in info {
        let (c0, c1) = step(&mut reg, u);
        out.push(c0);
        out.push(c1);
    }
    for _ in 0..TAIL {
        let (c0, c1) = step(&mut reg, 0);
        out.push(c0);
        out.push(c1);
    }
    out
}

/// Re-encodes `info` and returns the coded bits that differ from the hard
/// decision (`metric > 0`) of `soft` — an estimate of the channel's coded-bit
/// error rate.
#[must_use]
pub fn hard_mismatches(info: &[u8], soft: &[f32]) -> usize {
    encode(info)
        .iter()
        .zip(soft)
        .filter(|(&c, &m)| ((m > 0.0) as u8) != c)
        .count()
}

/// Soft-decision Viterbi decoder. `soft` holds one metric per coded bit
/// (positive → 1). Returns the `soft.len() / 2 − 6` information bits.
#[must_use]
pub fn decode_soft(soft: &[f32]) -> Vec<u8> {
    let steps = soft.len() / 2;
    if steps <= TAIL {
        return Vec::new();
    }
    let mut metric = vec![f32::NEG_INFINITY; STATES];
    metric[0] = 0.0;
    let mut pred = vec![[0u8; STATES]; steps];

    for (t, pair) in soft.chunks_exact(2).enumerate() {
        let (m0, m1) = (pair[0], pair[1]);
        let mut next = [f32::NEG_INFINITY; STATES];
        for (s, &base) in metric.iter().enumerate() {
            if base == f32::NEG_INFINITY {
                continue;
            }
            for u in 0..2u8 {
                let w = (((s as u8) << 1) | u) & 0x7f;
                let bm = if parity7(w, G0) == 1 { m0 } else { -m0 }
                    + if parity7(w, G1) == 1 { m1 } else { -m1 };
                let ns = (w & 0x3f) as usize;
                let cand = base + bm;
                if cand > next[ns] {
                    next[ns] = cand;
                    pred[t][ns] = s as u8;
                }
            }
        }
        metric.copy_from_slice(&next);
    }

    let mut best = 0usize;
    for s in 1..STATES {
        if metric[s] > metric[best] {
            best = s;
        }
    }
    let mut bits = vec![0u8; steps];
    let mut st = best;
    for t in (0..steps).rev() {
        bits[t] = (st & 1) as u8;
        st = pred[t][st] as usize;
    }
    bits.truncate(steps - TAIL);
    bits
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

    fn bits(seed: &mut u64, n: usize) -> Vec<u8> {
        (0..n).map(|_| (lcg(seed) < 0.5) as u8).collect()
    }

    fn to_soft(coded: &[u8]) -> Vec<f32> {
        coded
            .iter()
            .map(|&c| if c == 1 { 0.5f32 } else { -0.5f32 })
            .collect()
    }

    #[test]
    fn clean_roundtrip() {
        let mut seed = 1u64;
        for n in [1usize, 7, 100, 312, 2104] {
            let info = bits(&mut seed, n);
            let coded = encode(&info);
            assert_eq!(coded.len(), 2 * (n + TAIL));
            assert_eq!(decode_soft(&to_soft(&coded)), info);
        }
    }

    #[test]
    fn survives_random_errors() {
        // Rate-½ K=7 with soft inputs corrects a few percent of scattered
        // errors comfortably; this pins the floor the robustness tests rely on.
        let mut seed = 2u64;
        let info = bits(&mut seed, 312);
        let coded = encode(&info);
        let mut max_ok = 0usize;
        for n_err in [0usize, 5, 10, 20, 30, 40, 50, 60, 70, 80, 100] {
            let mut soft = to_soft(&coded);
            let len = soft.len();
            for k in 0..n_err {
                soft[k * len / n_err.max(1) % len] *= -1.0;
            }
            if decode_soft(&soft) == info {
                max_ok = n_err;
            }
        }
        assert!(
            max_ok >= 30,
            "only corrected {max_ok} of {} coded bits",
            coded.len()
        );
        assert_eq!(hard_mismatches(&info, &to_soft(&coded)), 0);
    }

    #[test]
    fn uncorrectable_noise_is_flagged_by_mismatch_count() {
        let mut seed = 3u64;
        let info = bits(&mut seed, 100);
        let coded = encode(&info);
        let mut soft = to_soft(&coded);
        for s in &mut soft {
            *s = -*s; // every bit flipped
        }
        let decoded = decode_soft(&soft);
        assert_ne!(decoded, info);
        assert!(hard_mismatches(&decoded, &soft) > 0);
    }

    #[test]
    fn degenerate_inputs() {
        assert!(decode_soft(&[]).is_empty());
        assert!(decode_soft(&[0.1, 0.2]).is_empty());
        // 7 steps = 1 information bit + 6 tail bits.
        assert_eq!(decode_soft(&[0.0; 14]).len(), 1);
    }

    #[test]
    fn tail_returns_to_zero_state() {
        let mut reg = 0u8;
        for &u in &[1u8, 1, 0, 1] {
            step(&mut reg, u);
        }
        for _ in 0..TAIL {
            step(&mut reg, 0);
        }
        assert_eq!(reg, 0);
    }
}
