//! # VeilMark for the browser
//!
//! Thin wasm-bindgen layer over [`veilmark_core`]. The page owns the pixels
//! (`ImageData`), the library returns watermarked pixels; `extract*` is
//! exported for in-browser verification too.
//!
//! ```js
//! import init, { VeilMark } from './pkg/veilmark_wasm.js';
//! await init();
//! const wm = new VeilMark(blockSeed, payloadSeed);
//! const out = wm.embedRgba(imageData.data, imageData.width, imageData.height,
//!                          new TextEncoder().encode('id-0000001'));
//! ```
//!
//! For the *screen* watermark — an id hidden in a whole page rather than in
//! one image — the page repeats [`screenTileRgba`](crate::screen_tile_rgba) over
//! the viewport, and a screenshot is read back with
//! [`screenProbeRgba`](crate::screen_probe_rgba) (or
//! [`screenExtractRgba`](crate::screen_extract_rgba) when a miss should throw).
//!
//! Errors surface as `Error` objects whose message starts with a stable
//! code (`E_NOT_DETECTED`, `E_IMAGE_TOO_SMALL`, …) followed by a colon and
//! the human-readable text.

#![forbid(unsafe_code)]

use veilmark_core::screen::{ScreenProbe, ScreenReader};
use veilmark_core::{Keys, Strength, Watermarker};
use wasm_bindgen::prelude::*;

/// Formats a core error as `CODE: message`.
fn js_err(e: veilmark_core::Error) -> JsError {
    JsError::new(&format!("{}: {}", e.code(), e))
}

/// Browser entry point.
#[wasm_bindgen]
pub struct VeilMark {
    inner: Watermarker,
}

#[wasm_bindgen]
impl VeilMark {
    /// Creates an engine with the `standard` strength preset.
    ///
    /// # Errors
    /// Never for this preset; kept `Result` for API symmetry.
    #[wasm_bindgen(constructor)]
    pub fn new(block_seed: u32, payload_seed: u32) -> Result<VeilMark, JsError> {
        Self::with_strength(
            block_seed,
            payload_seed,
            Strength::STANDARD.d1,
            Strength::STANDARD.d2,
        )
    }

    /// Creates an engine with custom QIM steps `d1`, `d2` (`0 < d2 <= d1`; embedding additionally needs `d1 >= 8`, `d2 >= 4`).
    ///
    /// # Errors
    /// `E_STRENGTH` if the steps are invalid.
    #[wasm_bindgen(js_name = withStrength)]
    pub fn with_strength(
        block_seed: u32,
        payload_seed: u32,
        d1: f64,
        d2: f64,
    ) -> Result<VeilMark, JsError> {
        let inner = Watermarker::new(
            Keys::new(block_seed, payload_seed),
            Strength::new(d1, d2).map_err(js_err)?,
        )
        .map_err(js_err)?;
        Ok(Self { inner })
    }

    /// Embeds `payload` (1..=256 bytes) into an RGBA8 buffer; returns a new
    /// watermarked buffer. Alpha is preserved.
    ///
    /// # Errors
    /// Dimension, buffer-length, payload-size or capacity errors.
    #[wasm_bindgen(js_name = embedRgba)]
    pub fn embed_rgba(
        &self,
        rgba: &[u8],
        w: u32,
        h: u32,
        payload: &[u8],
    ) -> Result<Vec<u8>, JsError> {
        self.inner.embed_rgba(rgba, w, h, payload).map_err(js_err)
    }

    /// Embeds into the buffer in place (no output allocation).
    ///
    /// # Errors
    /// As [`Self::embed_rgba`].
    #[wasm_bindgen(js_name = embedRgbaInPlace)]
    pub fn embed_rgba_in_place(
        &self,
        rgba: &mut [u8],
        w: u32,
        h: u32,
        payload: &[u8],
    ) -> Result<(), JsError> {
        self.inner
            .embed_rgba_in_place(rgba, w, h, payload)
            .map_err(js_err)
    }

    /// Embeds `payload` into an RGB8 buffer; returns a new watermarked buffer.
    ///
    /// # Errors
    /// As [`Self::embed_rgba`].
    #[wasm_bindgen(js_name = embedRgb)]
    pub fn embed_rgb(
        &self,
        rgb: &[u8],
        w: u32,
        h: u32,
        payload: &[u8],
    ) -> Result<Vec<u8>, JsError> {
        let mut out = rgb.to_vec();
        self.inner
            .embed_rgb_in_place(&mut out, w, h, payload)
            .map_err(js_err)?;
        Ok(out)
    }

    /// Convenience: embeds a UTF-8 string.
    ///
    /// # Errors
    /// As [`Self::embed_rgba`].
    #[wasm_bindgen(js_name = embedText)]
    pub fn embed_text(&self, rgba: &[u8], w: u32, h: u32, text: &str) -> Result<Vec<u8>, JsError> {
        self.inner
            .embed_rgba(rgba, w, h, text.as_bytes())
            .map_err(js_err)
    }

    /// Extracts the payload from an RGBA8 image (all classes tried).
    ///
    /// # Errors
    /// `E_NOT_DETECTED` if nothing validates; dimension errors.
    #[wasm_bindgen(js_name = extractRgba)]
    pub fn extract_rgba(&self, rgba: &[u8], w: u32, h: u32) -> Result<Extracted, JsError> {
        Ok(Extracted {
            report: self.inner.extract_rgba(rgba, w, h).map_err(js_err)?,
        })
    }

    /// Same as [`Self::extract_rgba`] for RGB8 input.
    ///
    /// # Errors
    /// As [`Self::extract_rgba`].
    #[wasm_bindgen(js_name = extractRgb)]
    pub fn extract_rgb(&self, rgb: &[u8], w: u32, h: u32) -> Result<Extracted, JsError> {
        Ok(Extracted {
            report: self.inner.extract_rgb(rgb, w, h).map_err(js_err)?,
        })
    }

    /// Damaged-image read: the strongest class even if its CRC fails.
    ///
    /// Check [`Extracted::crc_ok`]: `false` means the bytes are a hint, not
    /// a verified watermark (a clean image also returns bytes here).
    ///
    /// # Errors
    /// `E_IMAGE_TOO_SMALL` if no class fits; dimension errors.
    #[wasm_bindgen(js_name = extractRgbaBestEffort)]
    pub fn extract_rgba_best_effort(
        &self,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<Extracted, JsError> {
        Ok(Extracted {
            report: self
                .inner
                .extract_best_effort_rgba(rgba, w, h)
                .map_err(js_err)?,
        })
    }

    /// [`Self::extract_rgba_best_effort`] for RGB8 input.
    ///
    /// # Errors
    /// As [`Self::extract_rgba_best_effort`].
    #[wasm_bindgen(js_name = extractRgbBestEffort)]
    pub fn extract_rgb_best_effort(
        &self,
        rgb: &[u8],
        w: u32,
        h: u32,
    ) -> Result<Extracted, JsError> {
        Ok(Extracted {
            report: self
                .inner
                .extract_best_effort_rgb(rgb, w, h)
                .map_err(js_err)?,
        })
    }

    /// Per-block soft metric (diagnostics; length = `capacity(w, h)`).
    ///
    /// # Errors
    /// Dimension errors.
    #[wasm_bindgen(js_name = blockSoft)]
    pub fn block_soft(&self, rgba: &[u8], w: u32, h: u32) -> Result<Vec<f32>, JsError> {
        self.inner.block_soft_rgba(rgba, w, h).map_err(js_err)
    }
}

/// Successful extraction.
#[wasm_bindgen]
pub struct Extracted {
    report: veilmark_core::ExtractReport,
}

#[wasm_bindgen]
impl Extracted {
    /// The embedded bytes.
    #[wasm_bindgen(getter)]
    pub fn payload(&self) -> Vec<u8> {
        self.report.payload.clone()
    }

    /// Lower-case hex of the payload.
    #[wasm_bindgen(getter, js_name = payloadHex)]
    pub fn payload_hex(&self) -> String {
        self.report.payload_hex()
    }

    /// The payload as text if it is valid UTF-8.
    #[wasm_bindgen(getter)]
    pub fn text(&self) -> Option<String> {
        self.report.text()
    }

    /// Payload class that decoded, as its byte capacity (8…256).
    #[wasm_bindgen(getter, js_name = classBytes)]
    pub fn class_bytes(&self) -> u32 {
        self.report.class.payload_bytes() as u32
    }

    /// Estimated coded-bit error rate before decoding (0 = pristine).
    #[wasm_bindgen(getter, js_name = ber)]
    pub fn ber(&self) -> f32 {
        self.report.ber_estimate
    }

    /// Mean `|soft metric|` in `[0, 1]`.
    #[wasm_bindgen(getter)]
    pub fn confidence(&self) -> f32 {
        self.report.confidence
    }

    /// Whether the envelope validated. `false` only for a best-effort read:
    /// the bytes are then a hint, not a verified watermark.
    #[wasm_bindgen(getter, js_name = crcOk)]
    pub fn crc_ok(&self) -> bool {
        self.report.crc_ok
    }
}

/// Per-channel capacity in coded bits; `0` for invalid dimensions.
#[wasm_bindgen(js_name = capacity)]
#[must_use]
pub fn capacity(w: u32, h: u32) -> u32 {
    veilmark_core::capacity(w, h).map_or(0, |c| c.min(u32::MAX as usize) as u32)
}

/// Largest payload in bytes that fits; `0` if even 8 bytes do not.
#[wasm_bindgen(js_name = maxPayloadLen)]
#[must_use]
pub fn max_payload_len(w: u32, h: u32) -> u32 {
    veilmark_core::max_payload_len(w, h)
        .unwrap_or(0)
        .min(u32::MAX as usize) as u32
}

/// Smallest `(width, height)` that can carry `payload_len` bytes, or an
/// empty array if the length is invalid.
#[wasm_bindgen(js_name = minImageSize)]
#[must_use]
pub fn min_image_size(payload_len: u32) -> Vec<u32> {
    veilmark_core::min_image_for_payload(payload_len as usize)
        .map_or_else(|_| Vec::new(), |(w, h)| vec![w, h])
}

/// QIM steps of a named preset: `"light" | "standard" | "strong"`.
/// Returns `[d1, d2]` or an empty array.
#[wasm_bindgen(js_name = presetSteps)]
#[must_use]
pub fn preset_steps(name: &str) -> Vec<f64> {
    Strength::parse(name).map_or_else(|_| Vec::new(), |s| vec![s.d1, s.d2])
}

/// Crate version.
#[wasm_bindgen(js_name = version)]
#[must_use]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Renders the *screen* watermark tile: an opaque, grey 256×256 RGBA8 image
/// that a web page repeats over its whole viewport (`background-size:
/// 256px`, `mix-blend-mode: multiply`) to mark every screenshot of the
/// page. `payload` is 1..=4 bytes — an id, zero-padded to four when it
/// is shorter; `block_seed` and `payload_seed` are the keys it is read
/// back with.
///
/// Read a screenshot back with [`screen_probe_rgba`] — the same reader as the
/// CLI's `veilmark screen-extract`.
///
/// # Errors
/// `E_PAYLOAD` for an empty payload or more than 4 bytes.
#[wasm_bindgen(js_name = screenTileRgba)]
pub fn screen_tile_rgba(
    payload: &[u8],
    block_seed: u32,
    payload_seed: u32,
) -> Result<Vec<u8>, JsError> {
    veilmark_core::screen_tile_rgba(payload, Keys::new(block_seed, payload_seed)).map_err(js_err)
}

/// One screen-watermark read: the payload when an envelope validated, and
/// the search diagnostics either way.
///
/// Returned by [`screen_probe_rgba`] and [`screen_extract_rgba`]; the web
/// package copies it into a plain object and calls `free()`.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ScreenReadJs {
    detected: bool,
    payload: Vec<u8>,
    payload_hex: String,
    text: Option<String>,
    tile_px: Option<f32>,
    /// `[x, y]` when detected, empty otherwise.
    origin: Vec<u32>,
    pilot_z: f32,
    flat_coverage: f32,
    ber_estimate: Option<f32>,
    confidence: f32,
    tried: Vec<f32>,
}

impl ScreenReadJs {
    fn from_probe(probe: ScreenProbe) -> Self {
        let (payload, payload_hex, text, tile_px, origin, ber_estimate) = match &probe.report {
            Some(report) => (
                report.payload.clone(),
                report.payload_hex(),
                report.text(),
                Some(report.tile_px),
                vec![report.origin.0, report.origin.1],
                Some(report.ber_estimate),
            ),
            None => (
                Vec::new(),
                String::new(),
                None,
                // No fold happened at all: report no period rather than a
                // measurement of zero.
                (!probe.tried.is_empty()).then_some(probe.tile_px),
                Vec::new(),
                None,
            ),
        };
        Self {
            detected: probe.report.is_some(),
            payload,
            payload_hex,
            text,
            tile_px,
            origin,
            pilot_z: probe.pilot_z,
            flat_coverage: probe.flat_coverage,
            ber_estimate,
            confidence: probe.confidence,
            tried: probe.tried,
        }
    }
}

#[wasm_bindgen]
impl ScreenReadJs {
    /// Whether a payload passed the CRC check.
    #[wasm_bindgen(getter)]
    pub fn detected(&self) -> bool {
        self.detected
    }

    /// The four payload bytes, zero-padded; empty when not detected.
    #[wasm_bindgen(getter)]
    pub fn payload(&self) -> Vec<u8> {
        self.payload.clone()
    }

    /// Lower-case hex of the payload; `""` when not detected.
    #[wasm_bindgen(getter, js_name = payloadHex)]
    pub fn payload_hex(&self) -> String {
        self.payload_hex.clone()
    }

    /// The payload as UTF-8 text, when it is valid UTF-8.
    #[wasm_bindgen(getter)]
    pub fn text(&self) -> Option<String> {
        self.text.clone()
    }

    /// The tile period the payload was read at, in image pixels; `undefined`
    /// when nothing was folded at all.
    #[wasm_bindgen(getter, js_name = tilePx)]
    pub fn tile_px(&self) -> Option<f32> {
        self.tile_px
    }

    /// `[x, y]`: where the screenshot's top-left pixel sits in the tile,
    /// in tile pixels; empty when not detected.
    #[wasm_bindgen(getter)]
    pub fn origin(&self) -> Vec<u32> {
        self.origin.clone()
    }

    /// Peak pilot-correlation z-score: well above 8 when clean, about 4
    /// when damaged.
    #[wasm_bindgen(getter, js_name = pilotZ)]
    pub fn pilot_z(&self) -> f32 {
        self.pilot_z
    }

    /// Fraction of the screenshot that was flat and light enough to read.
    #[wasm_bindgen(getter, js_name = flatCoverage)]
    pub fn flat_coverage(&self) -> f32 {
        self.flat_coverage
    }

    /// Fraction of coded bits whose hard decision disagreed with the decoded
    /// codeword; `undefined` when not detected.
    #[wasm_bindgen(getter, js_name = berEstimate)]
    pub fn ber_estimate(&self) -> Option<f32> {
        self.ber_estimate
    }

    /// Mean `|soft metric|` over the coded bits, in `[0, 1]`.
    #[wasm_bindgen(getter)]
    pub fn confidence(&self) -> f32 {
        self.confidence
    }

    /// Every tile period that was folded, in image pixels, in order.
    #[wasm_bindgen(getter)]
    pub fn tried(&self) -> Vec<f32> {
        self.tried.clone()
    }
}

/// Reads the screen watermark back from an RGBA8 screenshot. `tile_px` is
/// the tile period in image pixels (`256 × scale`) when it is known; omit it
/// to search (common device pixel ratios first, then the full range).
///
/// A miss is **not** an error: check [`ScreenReadJs::detected`] and the
/// diagnostics. Only dimension, buffer-length, size and period errors throw.
///
/// This is a synchronous wasm call that cannot be interrupted from inside:
/// keep the page responsive by calling it in a Web Worker, and cancel by
/// terminating the worker.
///
/// # Errors
/// `E_EMPTY_IMAGE`, `E_IMAGE_TOO_LARGE`, `E_BUFFER_LENGTH`, `E_TILE_PERIOD`.
#[wasm_bindgen(js_name = screenProbeRgba)]
pub fn screen_probe_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
    block_seed: u32,
    payload_seed: u32,
    tile_px: Option<f32>,
) -> Result<ScreenReadJs, JsError> {
    let reader = ScreenReader::new(Keys::new(block_seed, payload_seed));
    let probe = reader
        .probe_rgba(rgba, width, height, tile_px)
        .map_err(js_err)?;
    Ok(ScreenReadJs::from_probe(probe))
}

/// [`screen_probe_rgba`] that throws `E_NOT_DETECTED` on a miss, like
/// `extractRgba` does for an image.
///
/// # Errors
/// As [`screen_probe_rgba`], plus `E_NOT_DETECTED` when no envelope
/// validates.
#[wasm_bindgen(js_name = screenExtractRgba)]
pub fn screen_extract_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
    block_seed: u32,
    payload_seed: u32,
    tile_px: Option<f32>,
) -> Result<ScreenReadJs, JsError> {
    let read = screen_probe_rgba(rgba, width, height, block_seed, payload_seed, tile_px)?;
    if !read.detected {
        return Err(js_err(veilmark_core::Error::NotDetected {
            best_margin: Some(read.confidence),
        }));
    }
    Ok(read)
}

/// Installs the panic hook once so traps carry a message in the console.
#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}
