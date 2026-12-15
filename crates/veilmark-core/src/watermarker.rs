//! The embed / extract pipeline: planes → DWT → per-block dithered QIM on
//! the two largest singular values → inverse, with the coded envelope spread
//! over all blocks and decoded by soft Viterbi + CRC.

use std::cell::RefCell;
use std::sync::Arc;

use crate::color;
use crate::conv;
use crate::dims::Dims;
use crate::error::{Error, Result};
use crate::keys::Keys;
use crate::payload::{self, PayloadClass};
use crate::qim;
use crate::rng::Mt19937;
use crate::svd;
use crate::{dct, dwt};

/// QIM lattice steps for the two largest singular values of each block.
///
/// Larger steps are more robust and more visible. `STANDARD` (36/20) is the
/// original algorithm's default: ≈40 dB PSNR on natural images.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strength {
    /// Step for `s0` (dominant singular value).
    pub d1: f64,
    /// Step for `s1`.
    pub d2: f64,
}

impl Strength {
    /// Subtle: ≈42 dB PSNR, survives JPEG ≥ 38.
    pub const LIGHT: Strength = Strength { d1: 28.0, d2: 16.0 };
    /// Default: ≈40 dB PSNR, survives JPEG ≥ 32.
    pub const STANDARD: Strength = Strength { d1: 36.0, d2: 20.0 };
    /// Conspicuous on flat areas, extra margin against re-compression.
    pub const STRONG: Strength = Strength { d1: 48.0, d2: 28.0 };

    /// Custom steps; both finite, positive, `d2 ≤ d1`.
    ///
    /// Embedding additionally requires `d1 ≥ 8` and `d2 ≥ 4` (checked by
    /// `embed_*`): below that the lattice is smaller than the 8-bit rounding
    /// noise and the watermark could not be read back. Reading accepts any
    /// positive steps, so images watermarked by older builds still decode.
    ///
    /// # Errors
    /// [`Error::InvalidStrength`] otherwise.
    pub fn new(d1: f64, d2: f64) -> Result<Self> {
        if !d1.is_finite() || !d2.is_finite() || d1 <= 0.0 || d2 <= 0.0 || d2 > d1 {
            return Err(Error::InvalidStrength(format!(
                "need finite values with 0 < d2 <= d1, got d1={d1}, d2={d2}"
            )));
        }
        Ok(Self { d1, d2 })
    }

    /// Parses `"light" | "standard" | "strong" | "d1,d2"`.
    ///
    /// # Errors
    /// [`Error::InvalidStrength`] for anything else.
    pub fn parse(spec: &str) -> Result<Self> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "light" => Ok(Self::LIGHT),
            "standard" | "default" => Ok(Self::STANDARD),
            "strong" => Ok(Self::STRONG),
            other => {
                if let Some((a, b)) = other.split_once(',') {
                    let d1: f64 = a
                        .trim()
                        .parse()
                        .map_err(|_| Error::InvalidStrength(spec.into()))?;
                    let d2: f64 = b
                        .trim()
                        .parse()
                        .map_err(|_| Error::InvalidStrength(spec.into()))?;
                    Self::new(d1, d2)
                } else {
                    Err(Error::InvalidStrength(format!("unknown preset '{spec}'")))
                }
            }
        }
    }

    /// Preset name if this is one of the constants, else `"custom"`.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match *self {
            Self::LIGHT => "light",
            Self::STANDARD => "standard",
            Self::STRONG => "strong",
            _ => "custom",
        }
    }
}

/// Result of a successful extraction.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractReport {
    /// The embedded bytes. On a verified read this is exactly the `len`
    /// declared in the envelope. On a best-effort read it is the declared
    /// length when the header survived the damage, otherwise the full class
    /// size (zero-padded garbage).
    pub payload: Vec<u8>,
    /// Payload class that decoded. On a best-effort read this is only
    /// meaningful when the header survived; otherwise it is the fallback
    /// candidate and carries no information.
    pub class: PayloadClass,
    /// Fraction of coded bits whose hard decision disagreed with the decoded
    /// codeword — a proxy for how noisy the channel was (0.0 = pristine).
    pub ber_estimate: f32,
    /// Mean `|soft metric|` over the coded bits, in `[0, 1]` (1.0 = every
    /// block sat exactly on a lattice point).
    pub confidence: f32,
    /// Whether the envelope's magic, version, length and CRC all validated.
    /// `false` only for [`Watermarker::extract_best_effort_rgba`]-style
    /// reads: the bytes are then the nearest valid codeword, **not** a
    /// verified watermark — treat them as a hint, never as evidence.
    pub crc_ok: bool,
}

impl ExtractReport {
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

/// Per-block secret parameters derived from `Keys::block_seed`.
#[derive(Debug)]
struct BlockParams {
    shuffle: Vec<[u8; 16]>,
    delta0: Vec<f64>,
    delta1: Vec<f64>,
}

impl BlockParams {
    fn generate(block_num: usize, keys: &Keys, strength: &Strength, dither: bool) -> Self {
        let mut rng = Mt19937::new(keys.block_seed);
        let mut shuffle = Vec::with_capacity(block_num);
        let mut delta0 = Vec::with_capacity(block_num);
        let mut delta1 = Vec::with_capacity(block_num);
        for _ in 0..block_num {
            shuffle.push(rng.shuffle16());
            // The two dither draws always happen, so the stream layout is the
            // same whether or not dithering is applied (A/B experiments).
            let u0 = rng.next_f64();
            let u1 = rng.next_f64();
            delta0.push(if dither { u0 * strength.d1 } else { 0.0 });
            delta1.push(if dither { u1 * strength.d2 } else { 0.0 });
        }
        Self {
            shuffle,
            delta0,
            delta1,
        }
    }
}

/// The watermark engine. Cheap to clone-free; holds the keys, the lattice
/// steps and a one-entry cache of per-block parameters for the last image
/// size, so repeated embeds of same-sized frames skip the PRNG work.
#[derive(Debug)]
pub struct Watermarker {
    keys: Keys,
    strength: Strength,
    dither: bool,
    brightness_retry: bool,
    cache: RefCell<Option<(usize, bool, Arc<BlockParams>)>>,
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    bands: Option<usize>,
}

impl Watermarker {
    /// Creates an engine. Embedder and extractor must use identical keys
    /// and strength.
    ///
    /// # Errors
    /// [`Error::InvalidStrength`] if the steps are not finite/positive.
    pub fn new(keys: Keys, strength: Strength) -> Result<Self> {
        Strength::new(strength.d1, strength.d2)?;
        Ok(Self {
            keys,
            strength,
            dither: true,
            brightness_retry: true,
            cache: RefCell::new(None),
            #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
            bands: None,
        })
    }

    /// The keys in use.
    #[must_use]
    pub const fn keys(&self) -> Keys {
        self.keys
    }

    /// The lattice steps in use.
    #[must_use]
    pub const fn strength(&self) -> Strength {
        self.strength
    }

    /// Whether per-block dithering is applied.
    #[must_use]
    pub const fn dither(&self) -> bool {
        self.dither
    }

    /// Fixes the number of block-row bands processed in parallel (`1` =
    /// sequential). Tests use it to prove both paths are bit-identical;
    /// production code leaves it automatic.
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    #[must_use]
    pub fn set_bands(mut self, bands: usize) -> Self {
        self.bands = Some(bands.max(1));
        self
    }

    /// Enables or disables the secret dither. **Both ends must agree**: an
    /// undithered image is a different format. Intended for measurements
    /// and regression tests; leave it on in production.
    #[must_use]
    pub fn with_dither(mut self, on: bool) -> Self {
        self.dither = on;
        self
    }

    /// Enables or disables the brightness-inverse retry on a failed verified
    /// read (default on). The retry only runs on mostly neutral images and
    /// only when the scale scan sees a coherent peak; turn it off for
    /// measurements that isolate the plain QIM decoder, such as the JPEG
    /// sweep and the undithered comparison twin.
    #[must_use]
    pub fn with_brightness_retry(mut self, on: bool) -> Self {
        self.brightness_retry = on;
        self
    }

    // ------------------------------------------------------------------ embed

    /// Embeds `payload` (1..=256 bytes) into an RGBA8 image and returns the
    /// watermarked copy. Alpha is passed through untouched.
    ///
    /// # Errors
    /// Invalid dimensions, buffer length, payload size, or an image too small
    /// for the smallest payload class.
    pub fn embed_rgba(&self, rgba: &[u8], w: u32, h: u32, payload: &[u8]) -> Result<Vec<u8>> {
        let mut out = rgba.to_vec();
        self.embed_rgba_in_place(&mut out, w, h, payload)?;
        Ok(out)
    }

    /// Embeds `payload` into an RGBA8 image in place (alpha untouched).
    ///
    /// # Errors
    /// See [`Self::embed_rgba`].
    pub fn embed_rgba_in_place(
        &self,
        rgba: &mut [u8],
        w: u32,
        h: u32,
        payload: &[u8],
    ) -> Result<()> {
        self.embed_into(rgba, w, h, payload, 4)
    }

    /// Embeds `payload` into an RGB8 image in place.
    ///
    /// # Errors
    /// See [`Self::embed_rgba`].
    pub fn embed_rgb_in_place(&self, rgb: &mut [u8], w: u32, h: u32, payload: &[u8]) -> Result<()> {
        self.embed_into(rgb, w, h, payload, 3)
    }

    fn embed_into(
        &self,
        buf: &mut [u8],
        w: u32,
        h: u32,
        payload: &[u8],
        stride: usize,
    ) -> Result<()> {
        // Steps below 8/4 sit under the 8-bit rounding noise: the lattice
        // would be written but never read back. Reading stays permissive so
        // images watermarked by older builds with custom steps still decode.
        if self.strength.d1 < 8.0 || self.strength.d2 < 4.0 {
            return Err(Error::InvalidStrength(format!(
                "embedding needs d1 >= 8 and d2 >= 4, got d1={}, d2={}",
                self.strength.d1, self.strength.d2
            )));
        }
        let dims = Dims::new(w, h)?;
        let expected = if stride == 4 {
            dims.rgba_len()
        } else {
            dims.rgb_len()
        };
        if buf.len() != expected {
            return Err(Error::BufferLengthMismatch {
                expected,
                actual: buf.len(),
            });
        }
        let class = PayloadClass::for_len(payload.len()).ok_or(Error::PayloadInvalid {
            len: payload.len(),
            max: payload::MAX_PAYLOAD_BYTES,
        })?;
        let info = payload::build_info_bits(payload, class);
        let coded = conv::encode(&info);
        if coded.len() > dims.block_num {
            // Distinguish "this image cannot hold any payload" from "this
            // image cannot hold *that much*": the latter names the real limit.
            if dims.block_num < PayloadClass::S8.coded_bits() {
                return Err(Error::ImageTooSmall {
                    w,
                    h,
                    min_blocks: PayloadClass::S8.coded_bits(),
                    blocks: dims.block_num,
                });
            }
            let max = PayloadClass::ALL
                .iter()
                .rev()
                .find(|c| c.coded_bits() <= dims.block_num)
                .map_or(0, |c| c.payload_bytes());
            return Err(Error::PayloadTooLarge {
                len: payload.len(),
                max,
            });
        }
        // Interleave the coded bits with the payload permutation, then repeat
        // them over every LL block (coded bit j lives in blocks j, j+N, …).
        let perm = Mt19937::new(self.keys.payload_seed).shuffle_perm(coded.len());
        let bits: Vec<bool> = (0..coded.len()).map(|k| coded[perm[k]] == 1).collect();

        let params = self.params(dims.block_num);
        let mut planes = build_planes(buf, &dims, stride);
        let (pw, ph) = (dims.pad_w as usize, dims.pad_h as usize);
        let mut bands: [_; 3] = std::array::from_fn(|i| dwt::dwt2_full(&planes[i], pw, ph));
        let chroma = chroma_mask_ll(&bands[1].0, &bands[2].0, &dims);
        embed_ll(
            &mut bands[0].0,
            &dims,
            &bits,
            &params,
            &self.strength,
            self.bands(),
            None,
        );
        embed_ll(
            &mut bands[1].0,
            &dims,
            &bits,
            &params,
            &self.strength,
            self.bands(),
            Some(&chroma),
        );
        embed_ll(
            &mut bands[2].0,
            &dims,
            &bits,
            &params,
            &self.strength,
            self.bands(),
            Some(&chroma),
        );
        for i in 0..3 {
            let (ll, lh, hl, hh) = &bands[i];
            planes[i] = dwt::idwt2(ll, lh, hl, hh, pw, ph);
        }
        write_planes(&planes, &dims, stride, buf);
        Ok(())
    }

    // ---------------------------------------------------------------- extract

    /// Tries every payload class that fits and returns the first envelope
    /// whose CRC validates.
    ///
    /// # Errors
    /// [`Error::NotDetected`] when no class validates (unwatermarked image,
    /// wrong keys/strength, or watermark destroyed), or dimension errors.
    pub fn extract_rgba(&self, rgba: &[u8], w: u32, h: u32) -> Result<ExtractReport> {
        self.extract_from(rgba, w, h, 4)
    }

    /// Same as [`Self::extract_rgba`] for an RGB8 image.
    ///
    /// # Errors
    /// See [`Self::extract_rgba`].
    pub fn extract_rgb(&self, rgb: &[u8], w: u32, h: u32) -> Result<ExtractReport> {
        self.extract_from(rgb, w, h, 3)
    }

    /// Best-effort read for damaged images: returns the payload of the class
    /// with the strongest signal even when the CRC does **not** validate, with
    /// [`ExtractReport::crc_ok`] set accordingly.
    ///
    /// This is the "let the user threshold the soft values themselves" mode
    /// of the original project. It is a hint, not evidence: a clean image
    /// also yields bytes here (`crc_ok == false`).
    ///
    /// # Errors
    /// Dimension errors, or [`Error::NotDetected`] when no class even fits
    /// the image.
    pub fn extract_best_effort_rgba(&self, rgba: &[u8], w: u32, h: u32) -> Result<ExtractReport> {
        self.extract_from_mode(rgba, w, h, 4, true)
    }

    /// [`Self::extract_best_effort_rgba`] for an RGB8 image.
    ///
    /// # Errors
    /// See [`Self::extract_best_effort_rgba`].
    pub fn extract_best_effort_rgb(&self, rgb: &[u8], w: u32, h: u32) -> Result<ExtractReport> {
        self.extract_from_mode(rgb, w, h, 3, true)
    }

    /// Per-LL-block soft metric (mean over the channels read: three for a
    /// coloured block, luma only for a neutral one), in `[-0.5, 0.5]`;
    /// positive blocks read as 1. Diagnostics only.
    ///
    /// # Errors
    /// Dimension errors.
    pub fn block_soft_rgba(&self, rgba: &[u8], w: u32, h: u32) -> Result<Vec<f32>> {
        let dims = Dims::new(w, h)?;
        if rgba.len() != dims.rgba_len() {
            return Err(Error::BufferLengthMismatch {
                expected: dims.rgba_len(),
                actual: rgba.len(),
            });
        }
        let planes = build_planes(rgba, &dims, 4);
        let params = self.params(dims.block_num);
        Ok(block_soft(
            &planes,
            &dims,
            &params,
            &self.strength,
            self.bands(),
        ))
    }

    fn extract_from(&self, buf: &[u8], w: u32, h: u32, stride: usize) -> Result<ExtractReport> {
        self.extract_from_mode(buf, w, h, stride, false)
    }

    fn extract_from_mode(
        &self,
        buf: &[u8],
        w: u32,
        h: u32,
        stride: usize,
        best_effort: bool,
    ) -> Result<ExtractReport> {
        let dims = Dims::new(w, h)?;
        let expected = if stride == 4 {
            dims.rgba_len()
        } else {
            dims.rgb_len()
        };
        if buf.len() != expected {
            return Err(Error::BufferLengthMismatch {
                expected,
                actual: buf.len(),
            });
        }
        let planes = build_planes(buf, &dims, stride);
        let params = self.params(dims.block_num);
        let soft = block_soft(&planes, &dims, &params, &self.strength, self.bands());
        match self.decode_mode(&soft, &dims, best_effort) {
            Ok(report) => Ok(report),
            Err(Error::NotDetected { best_margin })
                if self.brightness_retry
                    && !best_effort
                    && best_margin.unwrap_or(0.0) >= SCALE_MIN_MARGIN
                    && mostly_neutral(&planes, &dims) =>
            {
                if let Some(report) = self.extract_with_brightness_scales(&planes, &dims, &params) {
                    return Ok(report);
                }
                Err(Error::NotDetected { best_margin })
            }
            Err(e) => Err(e),
        }
    }

    /// Second pass for a mostly neutral image whose plain read failed: try
    /// inverse brightness factors on the luma plane. A global brightness
    /// change multiplies every DCT coefficient — and therefore both singular
    /// values of every block — by the same factor, so the singular values are
    /// computed once and the phase metrics for a candidate factor are cheap.
    fn extract_with_brightness_scales(
        &self,
        planes: &[Vec<f32>; 3],
        dims: &Dims,
        params: &BlockParams,
    ) -> Option<ExtractReport> {
        let sv = y_singular_values(planes, dims, params);
        let mut scored: Vec<(f32, f32)> = Vec::new();
        let mut beta = SCALE_MIN;
        while beta <= SCALE_MAX {
            scored.push((scale_score(&sv, params, &self.strength, beta), beta));
            beta *= SCALE_STEP;
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        // A real brightness-shifted watermark peaks at a mean |soft| of
        // ≈ 0.34–0.40; an unwatermarked or compression-destroyed image stays
        // near the random-phase floor (≈ 0.20–0.23). Only scan further when
        // the peak clears that gap.
        if scored[0].0 < SCALE_MIN_SCORE {
            return None;
        }
        let mut tried: Vec<f32> = Vec::new();
        for &(_, beta) in &scored {
            if tried.len() == SCALE_CANDIDATES {
                break;
            }
            if tried.iter().any(|&t| (t - beta).abs() < 0.01) {
                continue;
            }
            tried.push(beta);
            let soft = soft_from_singular(&sv, params, &self.strength, beta);
            if let Ok(report) = self.decode_mode(&soft, dims, false) {
                return Some(report);
            }
        }
        None
    }

    /// Diagnostics: the de-interleaved, repeat-averaged soft metric of every
    /// coded bit of `class` (length `class.coded_bits()`, values in
    /// `[-1, 1]`, positive reads as 1). Lets a caller compute a coded-bit
    /// error rate against a known payload without decoding.
    ///
    /// # Errors
    /// Dimension or capacity errors.
    pub fn coded_metrics_rgba(
        &self,
        rgba: &[u8],
        w: u32,
        h: u32,
        class: PayloadClass,
    ) -> Result<Vec<f32>> {
        self.coded_metrics(rgba, w, h, class, 4)
    }

    /// [`Self::coded_metrics_rgba`] for an RGB8 buffer.
    ///
    /// # Errors
    /// Dimension or capacity errors.
    pub fn coded_metrics_rgb(
        &self,
        rgb: &[u8],
        w: u32,
        h: u32,
        class: PayloadClass,
    ) -> Result<Vec<f32>> {
        self.coded_metrics(rgb, w, h, class, 3)
    }

    fn coded_metrics(
        &self,
        buf: &[u8],
        w: u32,
        h: u32,
        class: PayloadClass,
        stride: usize,
    ) -> Result<Vec<f32>> {
        let dims = Dims::new(w, h)?;
        let expected = if stride == 4 {
            dims.rgba_len()
        } else {
            dims.rgb_len()
        };
        if buf.len() != expected {
            return Err(Error::BufferLengthMismatch {
                expected,
                actual: buf.len(),
            });
        }
        if class.coded_bits() > dims.block_num {
            return Err(Error::ImageTooSmall {
                w,
                h,
                min_blocks: class.coded_bits(),
                blocks: dims.block_num,
            });
        }
        let planes = build_planes(buf, &dims, stride);
        let params = self.params(dims.block_num);
        let soft = block_soft(&planes, &dims, &params, &self.strength, self.bands());
        Ok(self.metrics_for_class(&soft, class))
    }

    /// Averages the repeats of each coded bit of `class` and undoes the
    /// payload permutation. Values in `[-1, 1]`.
    fn metrics_for_class(&self, soft: &[f32], class: PayloadClass) -> Vec<f32> {
        let n = class.coded_bits();
        let mut m = vec![0f32; n];
        let mut cnt = vec![0f32; n];
        for (i, &v) in soft.iter().enumerate() {
            m[i % n] += v;
            cnt[i % n] += 1.0;
        }
        for (mj, c) in m.iter_mut().zip(&cnt) {
            *mj *= 2.0 / c;
        }
        let perm = Mt19937::new(self.keys.payload_seed).shuffle_perm(n);
        let mut coded = vec![0f32; n];
        for (k, &p) in perm.iter().enumerate() {
            coded[p] = m[k];
        }
        coded
    }

    fn decode_mode(&self, soft: &[f32], dims: &Dims, best_effort: bool) -> Result<ExtractReport> {
        let smallest = PayloadClass::S8;
        if dims.block_num < smallest.coded_bits() {
            return Err(Error::ImageTooSmall {
                w: dims.w,
                h: dims.h,
                min_blocks: smallest.coded_bits(),
                blocks: dims.block_num,
            });
        }
        let mut best_margin: Option<f32> = None;
        // Best-effort candidate, ranked by (header looks valid, mean |soft|).
        let mut best: Option<((bool, f32), ExtractReport)> = None;
        for class in PayloadClass::ALL {
            let n = class.coded_bits();
            if n > dims.block_num {
                continue;
            }
            let coded = self.metrics_for_class(soft, class);
            let confidence = coded.iter().map(|s| s.abs()).sum::<f32>() / n as f32;
            let info = conv::decode_soft(&coded);
            let ber = conv::hard_mismatches(&info, &coded) as f32 / n as f32;
            match payload::parse_info_bits(&info) {
                Ok((bytes, parsed)) => {
                    debug_assert_eq!(parsed, class);
                    return Ok(ExtractReport {
                        payload: bytes,
                        class,
                        ber_estimate: ber,
                        confidence,
                        crc_ok: true,
                    });
                }
                Err(_) => {
                    best_margin = Some(best_margin.map_or(confidence, |b: f32| b.max(confidence)));
                    if best_effort {
                        // A wrong class still produces *some* header, but a
                        // valid magic+version+length is ≈2⁻¹⁶ likely by
                        // chance, so it ranks far above the mean |soft|,
                        // which is not comparable across classes.
                        let header = payload::peek_header(&info);
                        let score = (header.is_some(), confidence);
                        let better = match &best {
                            Some((b_score, _)) => score > *b_score,
                            None => true,
                        };
                        if better {
                            // Honour the declared length when the header is
                            // plausible, so the hint is not zero-padded to the
                            // class size; otherwise fall back to class bytes.
                            let bytes = payload::bits_to_bytes(&info);
                            let len = header.map_or(class.payload_bytes(), |(len, _)| len);
                            let payload = bytes[5..5 + len].to_vec();
                            best = Some((
                                score,
                                ExtractReport {
                                    payload,
                                    class,
                                    ber_estimate: ber,
                                    confidence,
                                    crc_ok: false,
                                },
                            ));
                        }
                    }
                }
            }
        }
        match (best_effort, best) {
            (true, Some((_, report))) => Ok(report),
            _ => Err(Error::NotDetected { best_margin }),
        }
    }

    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    fn bands(&self) -> usize {
        self.bands.unwrap_or(0)
    }

    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    fn bands(&self) -> usize {
        1
    }

    fn params(&self, block_num: usize) -> Arc<BlockParams> {
        if let Some((n, d, p)) = self.cache.borrow().as_ref() {
            if *n == block_num && *d == self.dither {
                return Arc::clone(p);
            }
        }
        let p = Arc::new(BlockParams::generate(
            block_num,
            &self.keys,
            &self.strength,
            self.dither,
        ));
        *self.cache.borrow_mut() = Some((block_num, self.dither, Arc::clone(&p)));
        p
    }
}

/// Largest payload (in bytes) that fits a `w`×`h` image; `0` if even the
/// smallest class does not fit.
///
/// # Errors
/// Dimension errors.
pub fn max_payload_len(w: u32, h: u32) -> Result<usize> {
    let dims = Dims::new(w, h)?;
    Ok(PayloadClass::ALL
        .iter()
        .rev()
        .find(|c| c.coded_bits() <= dims.block_num)
        .map_or(0, |c| c.payload_bytes()))
}

/// Smallest image (width, height) that can carry `payload_len` bytes.
///
/// # Errors
/// [`Error::PayloadInvalid`] if `payload_len` is 0 or above 256.
pub fn min_image_for_payload(payload_len: usize) -> Result<(u32, u32)> {
    let class = PayloadClass::for_len(payload_len).ok_or(Error::PayloadInvalid {
        len: payload_len,
        max: payload::MAX_PAYLOAD_BYTES,
    })?;
    Ok(Dims::min_image_for_blocks(class.coded_bits()))
}

// --------------------------------------------------------------------------
// planes
// --------------------------------------------------------------------------

/// Chroma-energy threshold in LL space for the per-block chroma gate.
///
/// A neutral block has U = V = 127.5, so its LL samples are all 255 and the
/// energy below is 0. The energy is the largest `|LL − 255|` over the
/// block's 16 samples of both chroma planes. Blocks above the threshold are
/// coloured and carry the watermark in U and V as well as Y; neutral blocks
/// carry it in Y only, so greyscale and white-background content gets no
/// chroma noise. The same threshold is used to read the blocks back: a
/// block that was skipped stays neutral, a block that was embedded is
/// pushed above the threshold by the watermark itself.
const CHROMA_THRESHOLD: f32 = 12.0;

/// Per-block chroma gate: `true` = the block carries the watermark in U/V.
fn chroma_mask_ll(llu: &[f32], llv: &[f32], dims: &Dims) -> Vec<bool> {
    let (ca_w, bw, bh) = (dims.ca_w as usize, dims.bw as usize, dims.bh as usize);
    let mut mask = vec![false; dims.block_num];
    for by in 0..bh {
        for bx in 0..bw {
            let base = by * 4 * ca_w + bx * 4;
            let mut energy = 0f32;
            for r in 0..4 {
                let row = base + r * ca_w;
                for c in 0..4 {
                    energy = energy
                        .max((llu[row + c] - 255.0).abs())
                        .max((llv[row + c] - 255.0).abs());
                }
            }
            mask[by * bw + bx] = energy > CHROMA_THRESHOLD;
        }
    }
    mask
}

/// Smallest direct-read signal margin worth a brightness-scale retry. A
/// global brightness change leaves the phases coherent (margin ≳ 0.2);
/// compression damage at the failure edge drops it lower.
const SCALE_MIN_MARGIN: f32 = 0.2;
/// Smallest scale-scan peak worth decoding: a brightness-shifted watermark
/// reaches ≈ 0.34–0.40, random phases stay near 0.20–0.23.
const SCALE_MIN_SCORE: f32 = 0.30;
/// Range and ratio of the brightness-inverse search: 0.4 % steps, because
/// the dominant flat blocks alias every ~2 % in scale.
const SCALE_MIN: f32 = 0.5;
const SCALE_MAX: f32 = 2.0;
const SCALE_STEP: f32 = 1.004;
/// Distinct scale candidates decoded after the score scan.
const SCALE_CANDIDATES: usize = 8;

/// Whether at least half the blocks are neutral (the chroma gate is off).
/// Only such images can lose brightness robustness to the luma-only read.
fn mostly_neutral(planes: &[Vec<f32>; 3], dims: &Dims) -> bool {
    let (pw, ph) = (dims.pad_w as usize, dims.pad_h as usize);
    let llu = dwt::dwt2_ll(&planes[1], pw, ph);
    let llv = dwt::dwt2_ll(&planes[2], pw, ph);
    let coloured = chroma_mask_ll(&llu, &llv, dims)
        .iter()
        .filter(|&&c| c)
        .count();
    coloured * 2 <= dims.block_num
}

/// Singular values `(s0, s1)` of the shuffled DCT of every luma block.
fn y_singular_values(planes: &[Vec<f32>; 3], dims: &Dims, params: &BlockParams) -> Vec<(f32, f32)> {
    let (pw, ph) = (dims.pad_w as usize, dims.pad_h as usize);
    let ll = dwt::dwt2_ll(&planes[0], pw, ph);
    let (ca_w, bw, bh) = (dims.ca_w as usize, dims.bw as usize, dims.bh as usize);
    let mut out = vec![(0f32, 0f32); dims.block_num];
    for by in 0..bh {
        for bx in 0..bw {
            let base = by * 4 * ca_w + bx * 4;
            let mut block = [0f32; 16];
            for r in 0..4 {
                let row = base + r * ca_w;
                block[r * 4..r * 4 + 4].copy_from_slice(&ll[row..row + 4]);
            }
            let i = by * bw + bx;
            let dct = dct::dct4(&block);
            let shuf = &params.shuffle[i];
            let mut a = [0f64; 16];
            for (j, a_j) in a.iter_mut().enumerate() {
                *a_j = dct[shuf[j] as usize];
            }
            let (s0, s1) = svd::svd_top2_values(&a);
            out[i] = (s0 as f32, s1 as f32);
        }
    }
    out
}

/// Mean `|soft|` over the luma blocks at brightness factor `beta`: peaks
/// where the scaled singular values sit on the QIM lattice.
fn scale_score(sv: &[(f32, f32)], params: &BlockParams, st: &Strength, beta: f32) -> f32 {
    let mut sum = 0f64;
    let beta = f64::from(beta);
    for (i, &(s0, s1)) in sv.iter().enumerate() {
        let m0 = qim::soft_metric(qim::extract_frac(
            f64::from(s0) * beta,
            st.d1,
            params.delta0[i],
        ));
        let m1 = qim::soft_metric(qim::extract_frac(
            f64::from(s1) * beta,
            st.d2,
            params.delta1[i],
        ));
        sum += (0.75 * m0 + 0.25 * m1).abs();
    }
    (sum / sv.len() as f64) as f32
}

/// Soft metric of every block from its singular values scaled by `beta`.
fn soft_from_singular(
    sv: &[(f32, f32)],
    params: &BlockParams,
    st: &Strength,
    beta: f32,
) -> Vec<f32> {
    let beta = f64::from(beta);
    sv.iter()
        .enumerate()
        .map(|(i, &(s0, s1))| {
            let m0 = qim::soft_metric(qim::extract_frac(
                f64::from(s0) * beta,
                st.d1,
                params.delta0[i],
            ));
            let m1 = qim::soft_metric(qim::extract_frac(
                f64::from(s1) * beta,
                st.d2,
                params.delta1[i],
            ));
            (0.75 * m0 + 0.25 * m1) as f32
        })
        .collect()
}

/// Splits an interleaved buffer into padded Y, U and V planes. Odd sizes are
/// padded by replicating the last column/row (no artificial black edge).
fn build_planes(src: &[u8], dims: &Dims, stride: usize) -> [Vec<f32>; 3] {
    let (w, h, pw, ph) = (
        dims.w as usize,
        dims.h as usize,
        dims.pad_w as usize,
        dims.pad_h as usize,
    );
    let n = pw * ph;
    let mut y = vec![0f32; n];
    let mut u = vec![127.5f32; n];
    let mut v = vec![127.5f32; n];
    for row in 0..h {
        for col in 0..w {
            let si = (row * w + col) * stride;
            let (yy, uu, vv) = color::rgb_to_yuv(
                f32::from(src[si]),
                f32::from(src[si + 1]),
                f32::from(src[si + 2]),
            );
            let di = row * pw + col;
            y[di] = yy;
            u[di] = uu;
            v[di] = vv;
        }
        if pw > w {
            let (s, d) = (row * pw + w - 1, row * pw + w);
            y[d] = y[s];
            u[d] = u[s];
            v[d] = v[s];
        }
    }
    if ph > h {
        let (s, d) = ((h - 1) * pw, h * pw);
        y.copy_within(s..s + pw, d);
        u.copy_within(s..s + pw, d);
        v.copy_within(s..s + pw, d);
    }
    [y, u, v]
}

fn write_planes(planes: &[Vec<f32>; 3], dims: &Dims, stride: usize, dst: &mut [u8]) {
    let (w, h, pw) = (dims.w as usize, dims.h as usize, dims.pad_w as usize);
    for row in 0..h {
        for col in 0..w {
            let i = row * pw + col;
            let (r, g, b) = color::yuv_to_rgb(planes[0][i], planes[1][i], planes[2][i]);
            let o = (row * w + col) * stride;
            dst[o] = color::round_u8(r);
            dst[o + 1] = color::round_u8(g);
            dst[o + 2] = color::round_u8(b);
        }
    }
}

// --------------------------------------------------------------------------
// per-block transforms
// --------------------------------------------------------------------------

/// Where a block lives: band-relative coordinates for addressing the
/// slice, plus the absolute index for its secret parameters.
#[derive(Clone, Copy)]
struct BlockPos {
    bx: usize,
    by: usize,
    i: usize,
}

fn embed_block_at(
    ll: &mut [f32],
    ca_w: usize,
    pos: BlockPos,
    bits: &[bool],
    params: &BlockParams,
    st: &Strength,
) {
    let base = pos.by * 4 * ca_w + pos.bx * 4;
    let mut block = [0f32; 16];
    for r in 0..4 {
        let row = base + r * ca_w;
        block[r * 4..r * 4 + 4].copy_from_slice(&ll[row..row + 4]);
    }
    let bit = bits[pos.i % bits.len()];
    embed_block(&mut block, params, pos.i, st, bit);
    for r in 0..4 {
        let row = base + r * ca_w;
        ll[row..row + 4].copy_from_slice(&block[r * 4..r * 4 + 4]);
    }
}

/// DCT → shuffle → SVD → dithered QIM on s0/s1 → inverse.
fn embed_block(block: &mut [f32; 16], params: &BlockParams, i: usize, st: &Strength, bit: bool) {
    let (shuf, d1, d2, delta0, delta1) = (
        &params.shuffle[i],
        st.d1,
        st.d2,
        params.delta0[i],
        params.delta1[i],
    );
    let dct = dct::dct4(block);
    let mut a = [0f64; 16];
    for (j, a_j) in a.iter_mut().enumerate() {
        *a_j = dct[shuf[j] as usize];
    }
    let sv = svd::svd_top2(&a);
    // A DC-dominated block of mean luma m has DC = 8m in LL space. Near white
    // there is no headroom upwards: keep the new singular values at or below
    // the current s0 (cap = s0 + (255 − luma)·8, i.e. one level per 8 units).
    let luma = dct[0] / 8.0;
    let cap = if luma > 236.0 {
        Some(sv.s0 + (255.0 - luma) * 8.0)
    } else {
        None
    };
    let s0 = if luma < 4.0 {
        qim::embed_value_lowest(sv.s0, d1, delta0, bit)
    } else {
        qim::embed_value_capped(sv.s0, d1, delta0, bit, cap)
    };
    let s1 = if luma < 4.0 {
        qim::embed_value_lowest(sv.s1, d2, delta1, bit)
    } else {
        qim::embed_value_capped(sv.s1, d2, delta1, bit, cap)
    };
    let (ds0, ds1) = (s0 - sv.s0, s1 - sv.s1);
    for r in 0..4 {
        for c in 0..4 {
            a[r * 4 + c] += ds0 * sv.u0[r] * sv.v0[c] + ds1 * sv.u1[r] * sv.v1[c];
        }
    }
    let mut dct2 = [0f64; 16];
    for (j, a_j) in a.iter().enumerate() {
        dct2[shuf[j] as usize] = *a_j;
    }
    *block = dct::idct4(&dct2);
}

/// DCT → shuffle → singular values → phase metrics of both lattices,
/// weighted ¾ (s0) + ¼ (s1).
fn extract_block(block: &[f32; 16], params: &BlockParams, i: usize, st: &Strength) -> f32 {
    let (shuf, d1, d2, delta0, delta1) = (
        &params.shuffle[i],
        st.d1,
        st.d2,
        params.delta0[i],
        params.delta1[i],
    );
    let dct = dct::dct4(block);
    let mut a = [0f64; 16];
    for (j, a_j) in a.iter_mut().enumerate() {
        *a_j = dct[shuf[j] as usize];
    }
    let (s0, s1) = svd::svd_top2_values(&a);
    let m0 = qim::soft_metric(qim::extract_frac(s0, d1, delta0));
    let m1 = qim::soft_metric(qim::extract_frac(s1, d2, delta1));
    (0.75 * m0 + 0.25 * m1) as f32
}

fn extract_block_at(
    ll: &[f32],
    ca_w: usize,
    bx: usize,
    by: usize,
    params: &BlockParams,
    st: &Strength,
    i: usize,
) -> f32 {
    let base = by * 4 * ca_w + bx * 4;
    let mut block = [0f32; 16];
    for r in 0..4 {
        let row = base + r * ca_w;
        block[r * 4..r * 4 + 4].copy_from_slice(&ll[row..row + 4]);
    }
    extract_block(&block, params, i, st)
}

// --------------------------------------------------------------------------
// block loops (sequential, or banded across native threads)
// --------------------------------------------------------------------------

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn select_bands(bands: usize, block_num: usize) -> Option<usize> {
    if bands > 0 {
        return (bands > 1).then_some(bands);
    }
    if block_num < 8192 {
        return None;
    }
    let n = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(16);
    (n > 1).then_some(n)
}

fn embed_ll(
    ll: &mut [f32],
    dims: &Dims,
    bits: &[bool],
    params: &BlockParams,
    st: &Strength,
    bands: usize,
    mask: Option<&[bool]>,
) {
    let (ca_w, bw) = (dims.ca_w as usize, dims.bw as usize);
    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    let _ = bands;
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    if let Some(threads) = select_bands(bands, dims.block_num) {
        let bh = dims.bh as usize;
        let bands = threads.min(bh);
        let rows_per_band = bh.div_ceil(bands);
        let ca_rows = rows_per_band * 4;
        std::thread::scope(|s| {
            for (bi, band) in ll.chunks_mut(ca_rows * ca_w).enumerate() {
                let band_bh = band.len() / ca_w / 4;
                let by0 = bi * rows_per_band;
                s.spawn(move || {
                    for by in 0..band_bh {
                        for bx in 0..bw {
                            let i = (by0 + by) * bw + bx;
                            if mask.is_none_or(|m| m[i]) {
                                embed_block_at(
                                    band,
                                    ca_w,
                                    BlockPos { bx, by, i },
                                    bits,
                                    params,
                                    st,
                                );
                            }
                        }
                    }
                });
            }
        });
        return;
    }
    let bh = dims.bh as usize;
    for by in 0..bh {
        for bx in 0..bw {
            let i = by * bw + bx;
            if mask.is_none_or(|m| m[i]) {
                embed_block_at(ll, ca_w, BlockPos { bx, by, i }, bits, params, st);
            }
        }
    }
}

fn block_soft(
    planes: &[Vec<f32>; 3],
    dims: &Dims,
    params: &BlockParams,
    st: &Strength,
    bands: usize,
) -> Vec<f32> {
    let pw = dims.pad_w as usize;
    let ph = dims.pad_h as usize;
    let lls: [Vec<f32>; 3] = std::array::from_fn(|i| dwt::dwt2_ll(&planes[i], pw, ph));
    let chroma = chroma_mask_ll(&lls[1], &lls[2], dims);
    let mut y = vec![0f32; dims.block_num];
    accumulate_ll(&lls[0], dims, params, st, &mut y, bands);
    if !chroma.iter().any(|&c| c) {
        return y;
    }
    let mut u = vec![0f32; dims.block_num];
    accumulate_ll(&lls[1], dims, params, st, &mut u, bands);
    let mut v = vec![0f32; dims.block_num];
    accumulate_ll(&lls[2], dims, params, st, &mut v, bands);
    let mut acc = vec![0f32; dims.block_num];
    for i in 0..dims.block_num {
        acc[i] = if chroma[i] {
            (y[i] + u[i] + v[i]) / 3.0
        } else {
            y[i]
        };
    }
    acc
}

fn accumulate_ll(
    ll: &[f32],
    dims: &Dims,
    params: &BlockParams,
    st: &Strength,
    acc: &mut [f32],
    bands: usize,
) {
    let (ca_w, bw) = (dims.ca_w as usize, dims.bw as usize);
    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    let _ = bands;
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    if let Some(threads) = select_bands(bands, dims.block_num) {
        let bh = dims.bh as usize;
        let bands = threads.min(bh);
        let rows_per_band = bh.div_ceil(bands);
        let blocks_per_band = rows_per_band * bw;
        std::thread::scope(|s| {
            for (bi, band) in acc.chunks_mut(blocks_per_band).enumerate() {
                let band_bh = band.len() / bw;
                let by0 = bi * rows_per_band;
                s.spawn(move || {
                    for by in 0..band_bh {
                        for bx in 0..bw {
                            band[by * bw + bx] += extract_block_at(
                                ll,
                                ca_w,
                                bx,
                                by0 + by,
                                params,
                                st,
                                (by0 + by) * bw + bx,
                            );
                        }
                    }
                });
            }
        });
        return;
    }
    let bh = dims.bh as usize;
    for by in 0..bh {
        for bx in 0..bw {
            acc[by * bw + bx] += extract_block_at(ll, ca_w, bx, by, params, st, by * bw + bx);
        }
    }
}

// --------------------------------------------------------------------------
// tests
// --------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_image(w: u32, h: u32) -> Vec<u8> {
        crate::image::document_like(w, h).data
    }

    fn keys() -> Keys {
        Keys::new(1234, 5678)
    }

    #[test]
    fn roundtrip_rgba_and_rgb() {
        let img = synth_image(320, 240);
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        for payload in [
            &b"id:0001"[..],
            b"id-0000001|id-0001|id-0000002",
            &[0u8; 64][..],
        ] {
            let marked = wm.embed_rgba(&img, 320, 240, payload).unwrap();
            assert_eq!(marked.len(), img.len());
            // alpha untouched
            assert!(marked.chunks_exact(4).all(|p| p[3] == 255));
            let r = wm.extract_rgba(&marked, 320, 240).unwrap();
            assert_eq!(r.payload, payload);
            assert_eq!(r.class, PayloadClass::for_len(payload.len()).unwrap());
            assert_eq!(r.ber_estimate, 0.0);
            assert!(r.confidence > 0.49, "{}", r.confidence);
        }
        let mut rgb: Vec<u8> = img
            .chunks_exact(4)
            .flat_map(|p| p[..3].iter().copied())
            .collect();
        wm.embed_rgb_in_place(&mut rgb, 320, 240, b"rgb").unwrap();
        assert_eq!(wm.extract_rgb(&rgb, 320, 240).unwrap().payload, b"rgb");
    }

    #[test]
    fn in_place_matches_copy_and_keeps_alpha() {
        let mut img = synth_image(160, 120);
        for (i, a) in img.chunks_exact_mut(4).enumerate() {
            a[3] = (i % 7) as u8;
        }
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let copy = wm.embed_rgba(&img, 160, 120, b"inplace").unwrap();
        wm.embed_rgba_in_place(&mut img, 160, 120, b"inplace")
            .unwrap();
        assert_eq!(img, copy);
    }

    #[test]
    fn odd_sizes_and_minimum_images() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        for (w, h) in [(8u32, 252u32), (9, 9), (127, 131), (321, 241), (641, 481)] {
            let img = synth_image(w, h);
            let blocks = Dims::new(w, h).unwrap().block_num;
            let max = max_payload_len(w, h).unwrap();
            if blocks >= PayloadClass::S8.coded_bits() {
                let marked = wm.embed_rgba(&img, w, h, b"x").unwrap();
                assert_eq!(
                    wm.extract_rgba(&marked, w, h).unwrap().payload,
                    b"x",
                    "{w}x{h}"
                );
            } else {
                assert!(matches!(
                    wm.embed_rgba(&img, w, h, b"x"),
                    Err(Error::ImageTooSmall { .. })
                ));
                assert!(matches!(
                    wm.extract_rgba(&img, w, h),
                    Err(Error::ImageTooSmall { .. })
                ));
            }
            let _ = max;
        }
    }

    #[test]
    fn best_effort_reads_signal_without_the_crc_gate() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let (w, h) = (320u32, 240u32);
        let img = synth_image(w, h);
        let payload = vec![b'x'; 16];
        let marked = wm.embed_rgba(&img, w, h, &payload).unwrap();

        // CRC passes: best-effort and verified reads agree, and say so.
        let verified = wm.extract_rgba(&marked, w, h).unwrap();
        let best = wm.extract_best_effort_rgba(&marked, w, h).unwrap();
        assert_eq!(best, verified);
        assert!(best.crc_ok);
        assert_eq!(best.payload, payload);

        // Salt noise at 20 %: the CRC fails, yet a best-effort read still
        // returns the nearest codeword, flagged. Which class it names depends
        // on how much of the envelope header survived — with this much noise
        // the header is gone, so the fallback is the largest class and its
        // class/length carry no information (that is what `crc_ok = false`
        // means). `payload::peek_header` is unit-tested separately.
        let mut salted = marked.clone();
        let mut state = 0x1234_5678_9abc_def0_u64;
        for px in salted.chunks_exact_mut(4) {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            if (state >> 33) % 1000 < 200 {
                px[..3].copy_from_slice(&[(state >> 24) as u8; 3]);
            }
        }
        assert!(matches!(
            wm.extract_rgba(&salted, w, h),
            Err(Error::NotDetected { .. })
        ));
        let hint = wm.extract_best_effort_rgba(&salted, w, h).unwrap();
        assert!(!hint.crc_ok, "a damaged image must not look verified");
        assert!(!hint.payload.is_empty());

        // Overwrite the top 80 % with white: the header dies with the CRC,
        // so the fallback is the largest class — its class and length carry
        // no information, which is exactly why the flag exists.
        let mut wiped = marked.clone();
        for px in wiped.chunks_exact_mut(4).take((w * h * 4 / 5) as usize) {
            px[..3].copy_from_slice(&[255; 3]);
        }
        let guess = wm.extract_best_effort_rgba(&wiped, w, h).unwrap();
        assert!(!guess.crc_ok);
        assert_eq!(guess.payload.len(), guess.class.payload_bytes());

        // A clean image also yields bytes — that is the point of the flag.
        let clean = wm.extract_best_effort_rgba(&img, w, h).unwrap();
        assert!(!clean.crc_ok);
        assert!(!clean.payload.is_empty());
    }

    #[test]
    fn rejects_bad_inputs() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let img = synth_image(64, 64);
        assert_eq!(wm.embed_rgba(&img, 0, 64, b"x"), Err(Error::EmptyImage));
        assert!(matches!(
            wm.embed_rgba(&img, 63, 64, b"x"),
            Err(Error::BufferLengthMismatch { .. })
        ));
        assert!(matches!(
            wm.embed_rgba(&img, 64, 64, b""),
            Err(Error::PayloadInvalid { len: 0, .. })
        ));
        assert!(matches!(
            wm.embed_rgba(&img, 64, 64, &[0u8; 257]),
            Err(Error::PayloadInvalid { len: 257, .. })
        ));
        // 64×64 → 64 blocks < 252 coded bits of the smallest class
        assert!(matches!(
            wm.embed_rgba(&img, 64, 64, b"x"),
            Err(Error::ImageTooSmall { blocks: 64, .. })
        ));
        assert!(matches!(
            wm.extract_rgba(&img, 64, 64),
            Err(Error::ImageTooSmall { .. })
        ));
        // 320×240 holds 64 bytes; more is a payload problem, not an image problem.
        let img = synth_image(320, 240);
        assert_eq!(
            wm.embed_rgba(&img, 320, 240, &[7u8; 65]),
            Err(Error::PayloadTooLarge { len: 65, max: 64 })
        );
        assert_eq!(
            wm.embed_rgba(&img, 320, 240, &[7u8; 64]).unwrap().len(),
            img.len()
        );
        assert!(matches!(
            wm.block_soft_rgba(&img, 32, 64),
            Err(Error::BufferLengthMismatch { .. })
        ));
    }

    #[test]
    fn clean_image_is_not_detected() {
        let img = synth_image(320, 240);
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        assert!(matches!(
            wm.extract_rgba(&img, 320, 240),
            Err(Error::NotDetected { .. })
        ));
    }

    #[test]
    fn wrong_keys_strength_or_dither_is_not_detected() {
        let img = synth_image(320, 240);
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let marked = wm.embed_rgba(&img, 320, 240, b"secret").unwrap();
        assert!(matches!(
            Watermarker::new(Keys::new(1235, 5678), Strength::STANDARD)
                .unwrap()
                .extract_rgba(&marked, 320, 240),
            Err(Error::NotDetected { .. })
        ));
        assert!(matches!(
            Watermarker::new(Keys::new(1234, 5679), Strength::STANDARD)
                .unwrap()
                .extract_rgba(&marked, 320, 240),
            Err(Error::NotDetected { .. })
        ));
        // A different strength is not a different key: the signal survives at
        // a clearly reduced confidence (documented — strength is not secret).
        let wrong_strength = Watermarker::new(keys(), Strength::STRONG)
            .unwrap()
            .extract_rgba(&marked, 320, 240);
        assert!(
            wrong_strength.as_ref().is_ok_and(|r| r.confidence < 0.4) || wrong_strength.is_err(),
            "{wrong_strength:?}"
        );
        let undithered = Watermarker::new(keys(), Strength::STANDARD)
            .unwrap()
            .with_dither(false);
        let marked_plain = undithered.embed_rgba(&img, 320, 240, b"secret").unwrap();
        assert_eq!(
            undithered
                .extract_rgba(&marked_plain, 320, 240)
                .unwrap()
                .payload,
            b"secret"
        );
        assert!(matches!(
            wm.extract_rgba(&marked_plain, 320, 240),
            Err(Error::NotDetected { .. })
        ));
        assert!(matches!(
            undithered.extract_rgba(&marked, 320, 240),
            Err(Error::NotDetected { .. })
        ));
    }

    #[test]
    fn strength_presets_and_custom() {
        assert_eq!(Strength::parse("standard").unwrap(), Strength::STANDARD);
        assert_eq!(Strength::parse("LIGHT").unwrap(), Strength::LIGHT);
        assert_eq!(Strength::parse("strong").unwrap(), Strength::STRONG);
        let c = Strength::parse("40, 25").unwrap();
        assert_eq!((c.d1, c.d2), (40.0, 25.0));
        assert!(Strength::parse("heavy").is_err());
        assert!(Strength::parse("20, 30").is_err());
        assert!(Strength::parse("0, 1").is_err());
        // Below 8/4 the lattice is smaller than 8-bit rounding noise, so the
        // embed is refused — but the steps stay constructible for reading.
        let tiny = Strength::new(4.0, 2.0).unwrap();
        let wm_tiny = Watermarker::new(keys(), tiny).unwrap();
        let img = synth_image(320, 240);
        assert!(matches!(
            wm_tiny.embed_rgba(&img, 320, 240, b"x"),
            Err(Error::InvalidStrength(_))
        ));
        // Reading with the same steps is not an error (older images).
        assert!(matches!(
            wm_tiny.extract_rgba(&img, 320, 240),
            Err(Error::NotDetected { .. })
        ));
        assert!(Strength::parse("a, b").is_err());
        assert!(Watermarker::new(
            keys(),
            Strength {
                d1: f64::NAN,
                d2: 1.0
            }
        )
        .is_err());
        assert_eq!(Strength::STANDARD.name(), "standard");
        assert_eq!(c.name(), "custom");
    }

    #[test]
    fn payload_class_helpers() {
        assert_eq!(max_payload_len(320, 240).unwrap(), 64); // 1200 blocks ≥ 1148
        assert_eq!(max_payload_len(640, 480).unwrap(), 256);
        assert_eq!(max_payload_len(64, 64).unwrap(), 0);
        assert_eq!(min_image_for_payload(8).unwrap(), (128, 128));
        assert!(min_image_for_payload(0).is_err());
    }

    #[test]
    fn flat_and_dark_images_still_carry_a_payload() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        for fill in [0u8, 1, 128, 255] {
            let img = vec![fill; 320 * 240 * 4];
            let marked = wm.embed_rgba(&img, 320, 240, b"flat").unwrap();
            let r = wm.extract_rgba(&marked, 320, 240);
            eprintln!("fill {fill}: {r:?}");
            assert_eq!(r.unwrap().payload, b"flat", "fill {fill}");
            // Dark blocks: embedded singular values must stay non-negative,
            // so the output can only get brighter by a few levels.
            let max_delta = marked
                .chunks_exact(4)
                .zip(img.chunks_exact(4))
                .map(|(a, b)| i32::from(a[0]) - i32::from(b[0]))
                .max()
                .unwrap();
            assert!(max_delta <= 16, "fill {fill}: {max_delta}");
        }
    }

    /// Converts an RGBA image to greyscale with the given luma weights.
    fn to_grayscale(img: &[u8], weights: [f64; 3]) -> Vec<u8> {
        img.chunks_exact(4)
            .flat_map(|p| {
                let y = (weights[0] * f64::from(p[0])
                    + weights[1] * f64::from(p[1])
                    + weights[2] * f64::from(p[2]))
                .round_ties_even() as u8;
                [y, y, y, p[3]]
            })
            .collect()
    }

    #[test]
    fn greyscale_conversion_still_decodes() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let img = synth_image(320, 240);
        let marked = wm.embed_rgba(&img, 320, 240, b"grey").unwrap();
        for weights in [[0.299, 0.587, 0.114], [0.2126, 0.7152, 0.0722]] {
            let grey = to_grayscale(&marked, weights);
            let r = wm.extract_rgba(&grey, 320, 240).unwrap();
            assert_eq!(r.payload, b"grey");
            // All three planes were read before the fix; the luma plane
            // alone restores the confidence to the colour level when the
            // greyscale conversion uses the same BT.601 luma as the core.
            if weights[0] == 0.299 {
                assert!(r.confidence > 0.6, "confidence {}", r.confidence);
            }
        }
    }

    #[test]
    fn greyscale_source_images_still_round_trip() {
        // A greyscale source is neutral: the format skips its chroma planes,
        // so the watermarked copy stays neutral and reads from Y alone.
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let grey: Vec<u8> = (0..(320 * 240))
            .flat_map(|i| {
                let y = ((i * 37) % 256) as u8;
                [y, y, y, 255]
            })
            .collect();
        let marked = wm.embed_rgba(&grey, 320, 240, b"grey-src").unwrap();
        assert!(marked.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]));
        let r = wm.extract_rgba(&marked, 320, 240).unwrap();
        assert_eq!(r.payload, b"grey-src");
    }

    #[test]
    fn chroma_mask_separates_neutral_from_coloured_blocks() {
        let dims = Dims::new(8, 8).unwrap();
        let neutral = vec![255f32; 16];
        assert!(!chroma_mask_ll(&neutral, &neutral, &dims)[0]);
        // A coloured block has U/V LL samples away from the neutral 255.
        let mut coloured = neutral.clone();
        coloured[0] = 255.0 + CHROMA_THRESHOLD + 1.0;
        assert!(chroma_mask_ll(&coloured, &neutral, &dims)[0]);
        let mut edge = neutral.clone();
        edge[0] = 255.0 + CHROMA_THRESHOLD;
        assert!(!chroma_mask_ll(&edge, &neutral, &dims)[0]);
    }

    #[test]
    fn neutral_images_get_no_chroma_noise() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let grey = vec![128u8; 320 * 240 * 4];
        let marked = wm.embed_rgba(&grey, 320, 240, b"grey").unwrap();
        assert!(
            marked.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]),
            "a neutral image must stay neutral"
        );
        let r = wm.extract_rgba(&marked, 320, 240).unwrap();
        assert_eq!(r.payload, b"grey");
        assert!(r.confidence > 0.7, "confidence {}", r.confidence);
    }

    #[test]
    fn brightness_scale_fallback_recovers_a_darkened_neutral_image() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let grey: Vec<u8> = (0..(320 * 240))
            .flat_map(|i| {
                let y = ((i * 37) % 256) as u8;
                [y, y, y, 255]
            })
            .collect();
        let marked = wm.embed_rgba(&grey, 320, 240, b"dark").unwrap();
        for ratio in [0.7f64, 0.9] {
            let darkened: Vec<u8> = marked
                .chunks_exact(4)
                .flat_map(|p| {
                    let s =
                        |c: u8| (f64::from(c) * ratio).round_ties_even().clamp(0.0, 255.0) as u8;
                    [s(p[0]), s(p[1]), s(p[2]), p[3]]
                })
                .collect();
            let r = wm
                .extract_rgba(&darkened, 320, 240)
                .unwrap_or_else(|e| panic!("ratio {ratio}: {e}"));
            assert_eq!(r.payload, b"dark", "ratio {ratio}");
        }
    }

    #[test]
    fn brightness_retry_can_be_disabled_for_measurements() {
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let grey: Vec<u8> = (0..(640 * 480))
            .flat_map(|i| {
                let y = ((i * 37) % 256) as u8;
                [y, y, y, 255]
            })
            .collect();
        let marked = wm.embed_rgba(&grey, 640, 480, b"dark").unwrap();
        let darkened: Vec<u8> = marked
            .chunks_exact(4)
            .flat_map(|p| {
                let s = |c: u8| (f64::from(c) * 0.7).round_ties_even().clamp(0.0, 255.0) as u8;
                [s(p[0]), s(p[1]), s(p[2]), p[3]]
            })
            .collect();
        assert!(wm.extract_rgba(&darkened, 640, 480).is_ok());
        let off = Watermarker::new(keys(), Strength::STANDARD)
            .unwrap()
            .with_brightness_retry(false);
        assert!(matches!(
            off.extract_rgba(&darkened, 640, 480),
            Err(Error::NotDetected { .. })
        ));
    }

    #[test]
    fn all_payload_sizes_roundtrip() {
        let img = synth_image(640, 480);
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        for n in [1usize, 8, 9, 16, 17, 32, 33, 64, 65, 128, 129, 256] {
            let payload: Vec<u8> = (0..n).map(|i| (i * 7 + 3) as u8).collect();
            let marked = wm.embed_rgba(&img, 640, 480, &payload).unwrap();
            let r = wm.extract_rgba(&marked, 640, 480).unwrap();
            assert_eq!(r.payload, payload, "n={n}");
        }
    }

    #[test]
    fn text_and_hex_helpers() {
        let img = synth_image(320, 240);
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let marked = wm
            .embed_rgba(&img, 320, 240, "编号-00001".as_bytes())
            .unwrap();
        let r = wm.extract_rgba(&marked, 320, 240).unwrap();
        assert_eq!(r.text().as_deref(), Some("编号-00001"));
        assert_eq!(r.payload_hex(), "e7bc96e58fb72d3030303031");
    }

    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    #[test]
    fn parallel_bands_are_bit_identical_to_sequential() {
        let img = synth_image(1024, 768); // 12 288 blocks ≥ 8 192 → heuristic would parallelise
        let seq = Watermarker::new(keys(), Strength::STANDARD)
            .unwrap()
            .set_bands(1);
        let par = Watermarker::new(keys(), Strength::STANDARD)
            .unwrap()
            .set_bands(8);
        let a = seq.embed_rgba(&img, 1024, 768, b"bands").unwrap();
        let b = par.embed_rgba(&img, 1024, 768, b"bands").unwrap();
        assert_eq!(a, b);
        let sa = seq
            .coded_metrics_rgba(&a, 1024, 768, PayloadClass::S16)
            .unwrap();
        let sb = par
            .coded_metrics_rgba(&a, 1024, 768, PayloadClass::S16)
            .unwrap();
        assert_eq!(sa, sb);
        assert_eq!(par.extract_rgba(&b, 1024, 768).unwrap().payload, b"bands");
    }

    #[test]
    fn visual_quality_is_high() {
        let img = synth_image(320, 240);
        let wm = Watermarker::new(keys(), Strength::STANDARD).unwrap();
        let marked = wm.embed_rgba(&img, 320, 240, b"quality").unwrap();
        let mse: f64 = img
            .iter()
            .zip(&marked)
            .enumerate()
            .filter(|(i, _)| i % 4 != 3)
            .map(|(_, (a, b))| f64::from(*a as i16 - *b as i16).powi(2))
            .sum::<f64>()
            / f64::from(320 * 240 * 3);
        let psnr = 10.0 * (255.0f64 * 255.0 / mse).log10();
        assert!(psnr > 36.0, "psnr {psnr:.2} dB");
    }
}
