//! # VeilMark core
//!
//! Blind image watermarking in pure Rust: a payload of up to 256 bytes is
//! spread over the low-frequency sub-band of an image so that it survives
//! JPEG re-compression, brightness changes, noise, occlusion and (after
//! geometric recovery) cropping and scaling. Extraction needs only the
//! watermarked image and the same keys — never the original.
//!
//! ## Pipeline
//!
//! ```text
//! RGB ─► YUV ─► pad to even ─► Haar DWT (LL) ─► 4×4 blocks ─► orthonormal DCT
//!     ─► per-block shuffle ─► SVD ─► dithered QIM on s0 (d1) and s1 (d2)
//!     ─► inverse SVD/DCT/DWT ─► YUV ─► RGB
//! ```
//!
//! Each block carries one coded bit; the bit stream is the payload envelope
//! (`magic | version | len | payload | CRC-16`) passed through a rate-½
//! convolutional code and a key-derived permutation. Decoding is
//! soft-decision Viterbi on the per-block QIM phase metrics, averaged over
//! all repeats and channels, and a CRC check gates the result — so an
//! unwatermarked or destroyed image yields [`Error::NotDetected`], never
//! garbage.
//!
//! ## Usage
//!
//! ```
//! use veilmark_core::{Keys, Strength, Watermarker};
//! # fn main() -> veilmark_core::Result<()> {
//! let wm = Watermarker::new(Keys::new(1234, 5678), Strength::STANDARD)?;
//! let (w, h) = (320u32, 240u32);
//! let rgba: Vec<u8> = (0..(w * h * 4) as usize).map(|i| (i * 7 % 251) as u8).collect();
//!
//! let marked = wm.embed_rgba(&rgba, w, h, b"user-10086")?;
//! let report = wm.extract_rgba(&marked, w, h)?;
//! assert_eq!(report.payload, b"user-10086");
//! # Ok(())
//! # }
//! ```
//!
//! The module layout mirrors the pipeline: [`color`], [`dwt`], [`dct`],
//! [`svd`] and [`qim`] implement the transform chain; [`rng`] derives every
//! secret per-block parameter; [`crc`], [`conv`] and [`payload`] implement the
//! coded envelope; [`watermarker`] ties everything together. [`image`] holds
//! dependency-free bitmap helpers used by the recovery and attack tooling.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
// Narrow casts in the numeric kernels are deliberate and reviewed by hand;
// CI enforces the default clippy set.

pub mod color;
pub mod conv;
pub mod crc;
pub mod dct;
pub mod dims;
pub mod dwt;
pub mod error;
pub mod image;
pub mod keys;
pub mod payload;
pub mod qim;
pub mod rng;
pub mod svd;
pub mod watermarker;

pub use dims::{capacity, Dims};
pub use error::{Error, Result};
pub use keys::Keys;
pub use payload::PayloadClass;
pub use watermarker::{
    max_payload_len, min_image_for_payload, ExtractReport, Strength, Watermarker,
};
