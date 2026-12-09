//! Keys.
//!
//! Both values are **seeds**, not passwords: they select pseudo-random
//! permutations and dither offsets. Anyone who can read the client bundle
//! can read them — see the security model in `docs/security-model.md`.

/// The pair of 32-bit seeds that parameterises the watermark.
///
/// * `block_seed` derives, per LL block, the shuffle of the 16 DCT
///   coefficients and the two QIM dither offsets.
/// * `payload_seed` derives the permutation that interleaves the coded bits
///   across the image.
///
/// Embedder and extractor must agree on both. [`crate::Strength`] is not a
/// key: a different setting may still decode, with lower confidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Keys {
    /// Seed for the per-block parameters.
    pub block_seed: u32,
    /// Seed for the coded-bit permutation.
    pub payload_seed: u32,
}

impl Keys {
    /// Creates a key pair.
    #[must_use]
    pub const fn new(block_seed: u32, payload_seed: u32) -> Self {
        Self {
            block_seed,
            payload_seed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_plain_values() {
        let k = Keys::new(1, 2);
        assert_eq!((k.block_seed, k.payload_seed), (1, 2));
        assert_eq!(k, Keys::new(1, 2));
        assert_ne!(k, Keys::new(2, 1));
    }
}
