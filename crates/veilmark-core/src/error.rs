//! Typed errors shared by every entry point.
//!
//! Every variant carries a stable [`Error::code`] so that wasm callers can
//! branch on the message prefix without parsing prose.

use std::fmt;

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while embedding or extracting.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// `w` or `h` was zero.
    EmptyImage,
    /// The image exceeds the supported pixel count (see [`crate::dims::MAX_PIXELS`]).
    ImageTooLarge {
        /// Pixel count of the requested image.
        pixels: u64,
        /// Largest accepted pixel count.
        max: u64,
    },
    /// The buffer does not hold `w * h * bytes_per_pixel` bytes.
    BufferLengthMismatch {
        /// Expected length in bytes.
        expected: usize,
        /// Actual length in bytes.
        actual: usize,
    },
    /// The image has fewer 4×4 LL blocks than the payload needs.
    ImageTooSmall {
        /// Image width.
        w: u32,
        /// Image height.
        h: u32,
        /// Blocks required by the smallest payload class.
        min_blocks: usize,
        /// Blocks the image actually provides.
        blocks: usize,
    },
    /// The payload is empty or longer than the largest class.
    PayloadInvalid {
        /// Payload length in bytes.
        len: usize,
        /// Largest accepted payload in bytes.
        max: usize,
    },
    /// The payload fits no class that this image can carry.
    PayloadTooLarge {
        /// Payload length in bytes.
        len: usize,
        /// Largest payload this image can carry, in bytes.
        max: usize,
    },
    /// `d1`/`d2` must be finite and `d2 <= d1`.
    InvalidStrength(String),
    /// The tile period handed to the screen reader is not finite or lies
    /// outside the range it searches.
    InvalidTilePeriod {
        /// The rejected period, in image pixels.
        tile_px: f32,
        /// Smallest accepted period, in image pixels.
        min: f32,
        /// Largest accepted period, in image pixels.
        max: f32,
    },
    /// No payload class passed the CRC check: the image is not watermarked
    /// with these keys/strength, or the watermark was destroyed.
    NotDetected {
        /// Largest mean `|soft metric|` over the attempted classes, in
        /// `[0, 1]` — the signal margin. Clean images give ≲ 0.2; a damaged
        /// or wrongly keyed watermark usually ≥ 0.4.
        best_margin: Option<f32>,
    },
}

impl Error {
    /// Stable machine-readable code (the first token of the message).
    pub fn code(&self) -> &'static str {
        match self {
            Error::EmptyImage => "E_EMPTY_IMAGE",
            Error::ImageTooLarge { .. } => "E_IMAGE_TOO_LARGE",
            Error::BufferLengthMismatch { .. } => "E_BUFFER_LENGTH",
            Error::ImageTooSmall { .. } => "E_IMAGE_TOO_SMALL",
            Error::PayloadInvalid { .. } | Error::PayloadTooLarge { .. } => "E_PAYLOAD",
            Error::InvalidStrength(_) => "E_STRENGTH",
            Error::InvalidTilePeriod { .. } => "E_TILE_PERIOD",
            Error::NotDetected { .. } => "E_NOT_DETECTED",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::EmptyImage => write!(f, "image width and height must be non-zero"),
            Error::ImageTooLarge { pixels, max } => {
                write!(f, "image has {pixels} pixels, more than the supported maximum {max}")
            }
            Error::BufferLengthMismatch { expected, actual } => {
                write!(f, "buffer holds {actual} bytes, expected {expected}")
            }
            Error::ImageTooSmall { w, h, min_blocks, blocks } => write!(
                f,
                "image {w}x{h} provides {blocks} LL blocks; the smallest payload needs {min_blocks} \
                 (minimum image about {}x{} px)",
                DimsApprox::min_width(*min_blocks),
                DimsApprox::min_height(*min_blocks)
            ),
            Error::PayloadInvalid { len, max } => {
                write!(f, "payload of {len} bytes is empty or longer than the {max}-byte maximum")
            }
            Error::PayloadTooLarge { len, max } => {
                write!(f, "payload of {len} bytes exceeds the {max}-byte capacity of this image")
            }
            Error::InvalidStrength(msg) => write!(f, "invalid strength: {msg}"),
            Error::InvalidTilePeriod { tile_px, min, max } => write!(
                f,
                "tile period {tile_px} px is outside the supported range {min}..={max} px"
            ),
            Error::NotDetected { best_margin } => match best_margin {
                Some(m) => write!(
                    f,
                    "no valid watermark detected (signal margin {m:.2}); \
                     unwatermarked image, wrong keys/strength, or watermark destroyed"
                ),
                None => write!(f, "no valid watermark detected"),
            },
        }
    }
}

impl std::error::Error for Error {}

/// Local helper that avoids depending on [`crate::dims`] from `Display`.
struct DimsApprox;
impl DimsApprox {
    fn min_width(blocks: usize) -> usize {
        let bw = (blocks as f64).sqrt().ceil() as usize;
        8 * bw.max(1)
    }
    fn min_height(blocks: usize) -> usize {
        let bw = (blocks as f64).sqrt().ceil() as usize;
        let bh = blocks.div_ceil(bw);
        8 * bh.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_distinct_and_prefixed() {
        let errors = [
            Error::EmptyImage,
            Error::ImageTooLarge { pixels: 1, max: 0 },
            Error::BufferLengthMismatch {
                expected: 1,
                actual: 0,
            },
            Error::ImageTooSmall {
                w: 1,
                h: 1,
                min_blocks: 2,
                blocks: 0,
            },
            Error::PayloadInvalid { len: 0, max: 8 },
            Error::InvalidStrength("x".into()),
            Error::InvalidTilePeriod {
                tile_px: f32::NAN,
                min: 96.0,
                max: 768.0,
            },
            Error::NotDetected { best_margin: None },
        ];
        let mut codes: Vec<&str> = errors.iter().map(Error::code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len());
        assert!(codes.iter().all(|c| c.starts_with("E_")));
    }
}
