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
//! all repeats and, per block, the three planes on coloured blocks or luma
//! only on neutral ones (the chroma gate), and a CRC check gates the result
//! — so an unwatermarked or destroyed image yields [`Error::NotDetected`],
//! never garbage.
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
//! let marked = wm.embed_rgba(&rgba, w, h, b"id-0000001")?;
//! let report = wm.extract_rgba(&marked, w, h)?;
//! assert_eq!(report.payload, b"id-0000001");
//! # Ok(())
//! # }
//! ```
//!
//! ## Screen watermark
//!
//! [`screen_tile_rgba`] renders a second, independent format: a 256×256 tile
//! that a web page repeats over its whole viewport, one to two grey levels
//! deep, holding a four-byte id. Every screenshot of that page then carries
//! the id. [`ScreenReader`] reads it back from a screenshot without knowing
//! the crop or the scale, and a CRC check gates the result the same way.
//! Both ship in the wasm package: the tile builder since 0.2.0, the reader
//! since 0.3.0. The format is specified in `docs/format.md`, Part II.
//!
//! ```
//! use veilmark_core::{screen_tile_rgba, Keys, ScreenReader};
//! # fn main() -> veilmark_core::Result<()> {
//! let keys = Keys::new(1234, 5678);
//! // 256×256 RGBA of levels 253–255, opaque: the page tiles it with CSS.
//! let tile = screen_tile_rgba(&[0x00, 0x12, 0x34, 0x56], keys)?;
//! // The tile alone is a one-tile "screenshot" of a white page.
//! let report = ScreenReader::new(keys).extract_rgba(&tile, 256, 256)?;
//! assert_eq!(report.payload_hex(), "00123456");
//! # Ok(())
//! # }
//! ```
//!
//! The module layout mirrors the pipeline: [`color`], [`dwt`], [`dct`],
//! [`svd`] and [`qim`] implement the transform chain; [`rng`] derives every
//! secret per-block parameter; [`crc`], [`conv`] and [`payload`] implement the
//! coded envelope; [`watermarker`] ties everything together. [`image`] holds
//! dependency-free bitmap helpers used by the recovery and attack tooling.
//! [`screen`] is the screen watermark: its key-derived chip layout and
//! envelope, the tile renderer and the screenshot reader.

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
mod fft;
pub mod image;
pub mod keys;
pub mod payload;
pub mod qim;
pub mod rng;
pub mod screen;
pub mod svd;
pub mod watermarker;

pub use dims::{capacity, Dims};
pub use error::{Error, Result};
pub use keys::Keys;
pub use payload::PayloadClass;
pub use screen::{screen_tile_rgba, ScreenReader};
pub use watermarker::{
    max_payload_len, min_image_for_payload, ExtractReport, Strength, Watermarker,
};
