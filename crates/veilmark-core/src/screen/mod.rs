//! # Screen watermark
//!
//! [`Watermarker`](crate::Watermarker) embeds a payload *into* an image. The
//! screen watermark marks a *page*: a web page repeats one 256×256 tile over
//! the whole viewport as an overlay that is hard to see on a flat, light
//! page, and anyone holding the keys can read the payload back from a
//! screenshot of it. The id can still be read after the screenshot is
//! cropped, downscaled or JPEG-compressed.
//!
//! ## The tile
//!
//! A tile is a `32×32` grid of 8-px chips on white. A chip is either white
//! or one luma level darker, in all three channels:
//!
//! * **256 pilot chips** (25 %) carry a key-derived pattern that lets the
//!   reader find the tile grid in a screenshot of unknown crop and scale.
//! * **768 data chips** each repeat one of the 124 coded bits of the
//!   envelope of a 4-byte id: `magic | payload | CRC-16`, convolutionally
//!   coded like every other VeilMark watermark. The envelope is much
//!   smaller than an image watermark's on purpose — a tile repeats about
//!   thirty times over a page, and every bit that leaves the envelope puts
//!   six chips behind each coded bit instead of three. That is what
//!   keeps a screenshot readable even after it was both downscaled and
//!   JPEG-compressed.
//! * The tile is split into four 128-px cells on a checkerboard, and the two
//!   cells of one diagonal (key-chosen) have their background one level
//!   darker. Inside a cell every step is one level; a two-level step only
//!   occurs where a cell border meets a chip of the opposite kind (0.2 % of
//!   neighbouring pixel pairs).
//!
//! The tinted cells are what let the tile survive JPEG compression of a
//! white page. The luma quantiser of some qualities (58–60, 65–67) maps
//! white and "one darker" to the same value — but never at the same time
//! as "one darker" and "two darker".
//!
//! A payload is an id, not text: up to four bytes. Four bytes hold a
//! big-endian number, or eight decimal digits packed two per byte (what
//! `packScreenId` does in the web package). A shorter payload is padded
//! with zero bytes to four, and the reader always returns four bytes.
//!
//! ## Reading
//!
//! The reader never sees the page, only the screenshot. It measures every
//! pixel's deficit against the mean of its flat neighbourhood (text,
//! borders and dark areas are skipped), folds that map modulo the tile
//! period — searching for the period when it is unknown — cross-correlates
//! the fold with the pilot pattern to find the tile origin, and
//! soft-decodes the data chips. The envelope's CRC gates the result, so an
//! unwatermarked screenshot yields [`Error::NotDetected`], never garbage.
//!
//! ```
//! use veilmark_core::{screen_tile_rgba, Keys, ScreenReader};
//! # fn main() -> veilmark_core::Result<()> {
//! let keys = Keys::new(20261204, 7);
//! // An id packed as two decimal digits per byte.
//! let tile = screen_tile_rgba(&[0x12, 0x34, 0x56], keys)?;
//!
//! // The page as a screenshot shows it: the tile repeated over 1024×768.
//! let (w, h) = (1024usize, 768);
//! let mut shot = vec![255u8; w * h * 4];
//! for (i, px) in shot.chunks_exact_mut(4).enumerate() {
//!     let (x, y) = (i % w % 256, i / w % 256);
//!     px.copy_from_slice(&tile[(y * 256 + x) * 4..(y * 256 + x) * 4 + 4]);
//! }
//! let reader = ScreenReader::new(keys);
//! assert_eq!(reader.extract_rgba(&shot, 1024, 768)?.payload, [0x12, 0x34, 0x56, 0]);
//! # Ok(())
//! # }
//! ```
//!
//! Reading searches hundreds of candidate periods; [`ScreenReader`] is
//! shared by the CLI (`veilmark screen-extract`) and the wasm package
//! (`screenProbeRgba` / `screenExtractRgba`, ADR-0005).

mod deficit;
mod reader;
#[cfg(test)]
mod tests;

use crate::conv;
use crate::crc::crc16;
use crate::error::{Error, Result};
use crate::keys::Keys;
use crate::payload::{bits_to_bytes, bytes_to_bits};
use crate::rng::Mt19937;

pub use reader::ScreenReader;

/// Side of the watermark tile, in CSS pixels (and in image pixels on a 1×
/// display).
pub const TILE_PX: usize = 256;
/// Side of a chip, in tile pixels.
pub const CHIP_PX: usize = 8;
/// Chips along a tile side.
pub const CHIPS_PER_SIDE: usize = 32;
/// Chips per tile.
pub const CHIP_COUNT: usize = CHIPS_PER_SIDE * CHIPS_PER_SIDE;
/// Pilot chips per tile.
pub const PILOT_CHIPS: usize = 256;
/// Data chips per tile.
pub const DATA_CHIPS: usize = CHIP_COUNT - PILOT_CHIPS;
/// Side of the four background cells, in tile pixels.
pub const CELL_PX: usize = 128;
/// Largest payload a screen tile carries, in bytes.
pub const MAX_PAYLOAD_BYTES: usize = 4;
/// Sync byte of the screen envelope: ASCII "V". With the CRC it makes a
/// false read vanishingly rare; an incompatible future format takes
/// another value.
pub const MAGIC: u8 = 0x56;
/// Screen envelope size before coding, in bits: `magic | payload | CRC-16`.
pub const INFO_BITS: usize = 8 + 8 * MAX_PAYLOAD_BYTES + 16;
/// Coded bits the data chips repeat: `2 × (INFO_BITS + tail)`. Six data
/// chips repeat each coded bit, the first twenty-four get a seventh.
pub const CODED_BITS: usize = 2 * (INFO_BITS + conv::TAIL);
/// Smallest tile period the reader accepts, in image pixels.
pub const MIN_TILE_PX: f32 = 96.0;
/// Largest tile period the reader accepts, in image pixels.
pub const MAX_TILE_PX: f32 = 768.0;
/// Largest screenshot the reader accepts, in pixels (16 777 216 ≈ 4096²):
/// its working planes take 16 bytes per pixel.
pub const MAX_SCREEN_PIXELS: u64 = 1 << 24;

/// Marks pilot chips in [`ScreenLayout::coded_bit`].
const NO_BIT: u16 = u16::MAX;

/// Key-derived chip layout of the screen tile.
///
/// Which chips are pilots and which of them are dark, which data chips are
/// inverted, which coded bit each data chip repeats, and which diagonal of
/// background cells is tinted all follow from [`Keys`]. One layout carries
/// every payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenLayout {
    keys: Keys,
    is_pilot: [bool; CHIP_COUNT],
    pilot_dark: [bool; CHIP_COUNT],
    inverted: [bool; CHIP_COUNT],
    /// Index of the coded bit a data chip repeats (`0..CODED_BITS`), or
    /// [`NO_BIT`] for a pilot chip.
    coded_bit: [u16; CHIP_COUNT],
    /// Background cells that are one level darker, in reading order:
    /// top-left, top-right, bottom-left, bottom-right.
    tinted: [bool; 4],
}

impl ScreenLayout {
    /// The layout `keys` select.
    #[must_use]
    pub fn new(keys: Keys) -> Self {
        // Pilot chips first, then the pilot pattern, then the inversions —
        // in that draw order, so the stream layout is part of the format.
        let mut rng = Mt19937::new(keys.block_seed);
        let order = rng.shuffle_perm(CHIP_COUNT);
        let mut is_pilot = [false; CHIP_COUNT];
        for &chip in &order[..PILOT_CHIPS] {
            is_pilot[chip] = true;
        }
        let mut pilot_dark = [false; CHIP_COUNT];
        for dark in &mut pilot_dark {
            *dark = rng.next_f64() < 0.5;
        }
        let mut inverted = [false; CHIP_COUNT];
        for inv in &mut inverted {
            *inv = rng.next_f64() < 0.5;
        }
        let mut coded_bit = [NO_BIT; CHIP_COUNT];
        for (k, &chip) in order[PILOT_CHIPS..].iter().enumerate() {
            coded_bit[chip] = k as u16;
        }
        // The payload seed picks the tinted diagonal and interleaves the
        // coded bits over the data chips.
        let mut rng = Mt19937::new(keys.payload_seed);
        let diagonal = rng.interval_inclusive(1) as usize;
        let perm = rng.shuffle_perm(CODED_BITS);
        for bit in &mut coded_bit {
            if *bit != NO_BIT {
                *bit = perm[*bit as usize % CODED_BITS] as u16;
            }
        }
        let mut tinted = [false; 4];
        for cell in [diagonal, 3 - diagonal] {
            tinted[cell] = true;
        }
        Self {
            keys,
            is_pilot,
            pilot_dark,
            inverted,
            coded_bit,
            tinted,
        }
    }

    /// The keys in use.
    #[must_use]
    pub const fn keys(&self) -> Keys {
        self.keys
    }

    /// Whether chip `chip` (row-major: `y / 8 * 32 + x / 8`) is a pilot.
    #[must_use]
    pub fn is_pilot(&self, chip: usize) -> bool {
        self.is_pilot[chip]
    }

    /// The background cells that are one level darker, in reading order:
    /// top-left, top-right, bottom-left, bottom-right.
    #[must_use]
    pub fn tinted_cells(&self) -> [bool; 4] {
        self.tinted
    }

    /// Renders the tile carrying `payload` (1..=[`MAX_PAYLOAD_BYTES`] bytes)
    /// as a 256×256 RGBA8 bitmap (opaque; grey pixels).
    ///
    /// # Errors
    /// [`Error::PayloadInvalid`] for an empty payload or more than
    /// [`MAX_PAYLOAD_BYTES`] bytes.
    pub fn tile_rgba(&self, payload: &[u8]) -> Result<Vec<u8>> {
        let len = payload.len();
        if len == 0 || len > MAX_PAYLOAD_BYTES {
            return Err(Error::PayloadInvalid {
                len,
                max: MAX_PAYLOAD_BYTES,
            });
        }
        let coded = conv::encode(&build_info_bits(payload));
        let mut out = Vec::with_capacity(TILE_PX * TILE_PX * 4);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let chip = y / CHIP_PX * CHIPS_PER_SIDE + x / CHIP_PX;
                let dark = if self.is_pilot[chip] {
                    self.pilot_dark[chip]
                } else {
                    (coded[self.coded_bit[chip] as usize] == 1) != self.inverted[chip]
                };
                let tinted = self.tinted[y / CELL_PX * 2 + x / CELL_PX];
                let value = 255 - u8::from(dark) - u8::from(tinted);
                out.extend_from_slice(&[value, value, value, 255]);
            }
        }
        Ok(out)
    }
}

/// Renders the screen tile of `keys` carrying `payload` (1..=4 bytes) as a
/// 256×256 RGBA8 bitmap. See [`ScreenLayout::tile_rgba`].
///
/// # Errors
/// As [`ScreenLayout::tile_rgba`].
pub fn screen_tile_rgba(payload: &[u8], keys: Keys) -> Result<Vec<u8>> {
    ScreenLayout::new(keys).tile_rgba(payload)
}

/// Serialises `payload` into the screen envelope's [`INFO_BITS`] bits (MSB-first
/// within every field and byte): `magic | payload, zero-padded | CRC-16`.
fn build_info_bits(payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(INFO_BITS / 8);
    bytes.push(MAGIC);
    bytes.extend_from_slice(payload);
    bytes.resize(1 + MAX_PAYLOAD_BYTES, 0);
    let crc = crc16(&bytes);
    bytes.extend_from_slice(&crc.to_be_bytes());
    bytes_to_bits(&bytes)
}

/// Validates [`INFO_BITS`] envelope bits and returns the four payload bytes.
fn parse_info_bits(bits: &[u8]) -> Option<Vec<u8>> {
    if bits.len() != INFO_BITS {
        return None;
    }
    let bytes = bits_to_bytes(bits);
    let (body, crc) = bytes.split_at(bytes.len() - 2);
    (body[0] == MAGIC && crc16(body) == u16::from_be_bytes([crc[0], crc[1]]))
        .then(|| body[1..].to_vec())
}

/// Result of a successful screen read.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenReport {
    /// The embedded bytes, zero-padded to [`MAX_PAYLOAD_BYTES`].
    pub payload: Vec<u8>,
    /// Tile period the payload was read at, in image pixels (`256 × scale`
    /// of the screenshot).
    pub tile_px: f32,
    /// Position of the screenshot's top-left pixel inside the watermark
    /// tile, in tile pixels (`0..256` each). `256 × scale` of this is the
    /// crop offset from the page's tile origin.
    pub origin: (u32, u32),
    /// Peak z-score of the pilot correlation (`(peak − mean) / std`).
    /// A clean lock is well above 8; a damaged one can decode from about 4.
    pub pilot_z: f32,
    /// Fraction of the screenshot the reader could use: flat and light.
    pub flat_coverage: f32,
    /// Fraction of coded bits whose hard decision disagreed with the decoded
    /// codeword — a proxy for how noisy the screenshot was (0.0 = pristine).
    pub ber_estimate: f32,
    /// Mean `|soft metric|` over the coded bits, in `[0, 1]`.
    pub confidence: f32,
}

impl ScreenReport {
    /// The payload as UTF-8 text, if it is valid UTF-8.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        std::str::from_utf8(&self.payload).ok().map(str::to_owned)
    }

    /// Lower-case hexadecimal rendering of the payload.
    #[must_use]
    pub fn payload_hex(&self) -> String {
        self.payload.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// A read that does not fail on a miss: what was searched, and what — if
/// anything — decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenProbe {
    /// The payload, when an envelope validated.
    pub report: Option<ScreenReport>,
    /// Largest pilot z-score over every period that was folded, and …
    pub pilot_z: f32,
    /// … the period it was measured at, in image pixels.
    pub tile_px: f32,
    /// Largest mean `|soft metric|` over every fold that was decoded, in
    /// `[0, 1]` (≲ 0.2 on an unwatermarked screenshot).
    pub confidence: f32,
    /// Fraction of the screenshot that is flat and light enough to read.
    pub flat_coverage: f32,
    /// Every period that was folded, in image pixels, in order.
    pub tried: Vec<f32>,
}

/// Checks a screenshot buffer and an optional tile period.
fn validate(
    buf: &[u8],
    w: u32,
    h: u32,
    stride: usize,
    tile_px: Option<f32>,
) -> Result<(usize, usize)> {
    if w == 0 || h == 0 {
        return Err(Error::EmptyImage);
    }
    let pixels = u64::from(w) * u64::from(h);
    if pixels > MAX_SCREEN_PIXELS {
        return Err(Error::ImageTooLarge {
            pixels,
            max: MAX_SCREEN_PIXELS,
        });
    }
    let expected = (w as usize) * (h as usize) * stride;
    if buf.len() != expected {
        return Err(Error::BufferLengthMismatch {
            expected,
            actual: buf.len(),
        });
    }
    if let Some(t) = tile_px {
        if !(MIN_TILE_PX..=MAX_TILE_PX).contains(&t) {
            return Err(Error::InvalidTilePeriod {
                tile_px: t,
                min: MIN_TILE_PX,
                max: MAX_TILE_PX,
            });
        }
    }
    Ok((w as usize, h as usize))
}
