//! # VeilMark attacks
//!
//! Pure-Rust re-implementation of the attack simulation in blind_watermark's
//! `att.py`, expressed as *generators* for robustness testing: every function
//! takes a watermarked bitmap and returns the attacked bitmap, so the CLI's
//! `attack` and `robustness` sub-commands can run "embed → attack → extract"
//! loops without Python or external image tools.
//!
//! Two layers are provided:
//!
//! * Individual attacks ([`jpeg`], [`resize`], [`crop`], [`crop_pad_back`],
//!   [`brightness`], [`grayscale`], [`salt_pepper`], [`occlude`], [`rotate`])
//!   as plain functions on [`Rgb8`](veilmark_core::image::Rgb8), plus the
//!   [`rgba_to_rgb`] helper.
//! * A textual spec, [`Attack`], parsed with [`Attack::parse`] and applied
//!   with [`Attack::apply`]: `jpeg:30`, `resize:0.6`, `crop:0.1`,
//!   `cropv:0.1` / `croph:0.1` (one axis only, padded back), `cropshift:1`,
//!   `brightness:0.8`, `gray`, `salt:0.01`, `occlude:0.15`, `rotate:45`.
//!
//! Every randomised attack is driven by an explicit seed, so a robustness run
//! is reproducible. Nothing panics on bad input: degenerate parameters (NaN
//! scales, out-of-range qualities) are clamped or treated as the identity and
//! flagged with `debug_assert!` in debug builds.
//!
//! ```
//! use veilmark_attacks::{Attack, jpeg, rotate, salt_pepper};
//! use veilmark_core::image::Rgb8;
//!
//! let img = Rgb8::filled(64, 48, [120, 40, 200]);
//! let reencoded = jpeg(&img, 30);                        // same size, lossy
//! let peppered = salt_pepper(&img, 0.05, 7, [0, 0, 0]); // deterministic
//! let tilted = rotate(&img, 45.0, [255; 3]);             // white margins
//!
//! let attack = Attack::parse("jpeg:30").unwrap();
//! let (name, attacked) = attack.apply(&img);
//! assert_eq!(name, "jpeg:30");
//! assert_eq!(attacked.w, 64);
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod convert;
mod jpeg;
mod noise;
mod spatial;
mod spec;

pub use convert::rgba_to_rgb;
pub use jpeg::jpeg;
pub use noise::{occlude, salt_pepper};
pub use spatial::{brightness, crop, crop_h, crop_pad_back, crop_v, grayscale, resize, rotate};
pub use spec::Attack;

#[cfg(test)]
mod tests;
