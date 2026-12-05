//! The blind reader: the deficit map is folded modulo the tile period, the
//! pilot chips lock the tile origin, and the data chips are soft-decoded
//! into the envelope. When the period is unknown it is searched for on the
//! densest part of the screenshot and polished on the whole image.

use crate::conv;
use crate::error::{Error, Result};
use crate::fft::Fft;
use crate::keys::Keys;

use super::deficit::{self, Deficit};
use super::{
    ScreenLayout, ScreenProbe, ScreenReport, CHIPS_PER_SIDE, CHIP_PX, CODED_BITS, MAX_TILE_PX,
    MIN_TILE_PX, NO_BIT, TILE_PX,
};

const PLANE: usize = TILE_PX * TILE_PX;
/// Pixels a chip is read over: the inner 6×6, clear of its borders.
const CHIP_INNER: usize = CHIP_PX - 2;

/// Tile periods of the common device pixel ratios (1, 1.25, 1.5, 1.75, 2,
/// 2.5, 3): tried on the whole image before anything is searched.
const NATIVE_TILE_PX: [f32; 7] = [256.0, 320.0, 384.0, 448.0, 512.0, 640.0, 768.0];
/// A period this close to a tile is folded without resampling.
const NATIVE_TOLERANCE: f32 = 0.05;
/// Side of the region the period search folds, in image pixels: four tiles
/// when the period is a tile or less.
const SEARCH_SIDE: usize = 1024;
/// Same for large periods (`4 × period`, up to this).
const SEARCH_SIDE_MAX: f64 = 2048.0;
/// Multiplicative step of the coarse sweep over [`MIN_TILE_PX..=MAX_TILE_PX`].
const COARSE_STEP: f32 = 1.008;
/// Coarse periods the fine sweep refines.
const FINE_TOP: usize = 3;
/// Half-width (px) and step (px) of the fine sweep around a coarse period.
const FINE_HALF: f32 = 2.5;
const FINE_STEP: f32 = 0.25;
/// Step (px) of the final polish on the whole image, and how many steps
/// of it are taken on either side of a candidate.
const POLISH_STEP: f32 = 0.05;
const POLISH_STEPS: i32 = 5;
/// Distinct periods the decoder is finally tried on.
const MAX_DECODE_TRIES: usize = 6;
/// Candidates closer than this (px) are the same period.
const SAME_PERIOD: f32 = 0.2;
/// Below this many observed pixels a fold carries nothing.
const MIN_FOLD_PIXELS: usize = 1000;

/// Reads the screen watermark back from screenshots.
///
/// Holds the key-derived chip layout and the pilot spectrum. Create one
/// with the keys the tile was built with, then call
/// [`Self::extract_rgba`] when the screenshot's scale is unknown or
/// [`Self::extract_rgba_at`] when the tile period is known.
pub struct ScreenReader {
    layout: ScreenLayout,
    /// Forward spectrum of the pilot plane, interleaved real / imaginary.
    pilot_fft: Vec<f64>,
    fft: Fft,
}

impl ScreenReader {
    /// Creates a reader for `keys`.
    #[must_use]
    pub fn new(keys: Keys) -> Self {
        let layout = ScreenLayout::new(keys);
        let mut re = vec![0f64; PLANE];
        for (chip, (&pilot, &dark)) in layout.is_pilot.iter().zip(&layout.pilot_dark).enumerate() {
            if !pilot {
                continue;
            }
            let (cy, cx) = (chip / CHIPS_PER_SIDE, chip % CHIPS_PER_SIDE);
            let value = if dark { 1.0 } else { -1.0 };
            for y in cy * CHIP_PX..cy * CHIP_PX + CHIP_PX {
                re[y * TILE_PX + cx * CHIP_PX..y * TILE_PX + (cx + 1) * CHIP_PX].fill(value);
            }
        }
        let mut im = vec![0f64; PLANE];
        let fft = Fft::new(TILE_PX);
        for y in 0..TILE_PX {
            fft.forward(&mut re, &mut im, y * TILE_PX, 1);
        }
        for x in 0..TILE_PX {
            fft.forward(&mut re, &mut im, x, TILE_PX);
        }
        let mut pilot_fft = Vec::with_capacity(2 * PLANE);
        for (r, i) in re.iter().zip(&im) {
            pilot_fft.push(*r);
            pilot_fft.push(*i);
        }
        Self {
            layout,
            pilot_fft,
            fft,
        }
    }

    /// The keys in use.
    #[must_use]
    pub const fn keys(&self) -> Keys {
        self.layout.keys()
    }

    /// The chip layout in use.
    #[must_use]
    pub fn layout(&self) -> &ScreenLayout {
        &self.layout
    }

    // ---------------------------------------------------------------- extract

    /// Reads the payload from an RGB8 screenshot of unknown scale.
    ///
    /// # Errors
    /// Dimension, buffer or size errors; [`Error::NotDetected`] when no
    /// envelope validates (not watermarked, wrong keys, or destroyed).
    pub fn extract_rgb(&self, rgb: &[u8], w: u32, h: u32) -> Result<ScreenReport> {
        verified(self.probe_rgb(rgb, w, h, None)?)
    }

    /// Reads the payload from an RGBA8 screenshot of unknown scale.
    ///
    /// # Errors
    /// See [`Self::extract_rgb`].
    pub fn extract_rgba(&self, rgba: &[u8], w: u32, h: u32) -> Result<ScreenReport> {
        verified(self.probe_rgba(rgba, w, h, None)?)
    }

    /// [`Self::extract_rgb`] for a screenshot whose tile period is known —
    /// `256 × scale` in image pixels, `384` for a page captured at 1.5×
    /// and not resized afterwards. Skips the period search, which makes the
    /// read faster and a little more reliable.
    ///
    /// # Errors
    /// As [`Self::extract_rgb`], plus [`Error::InvalidTilePeriod`].
    pub fn extract_rgb_at(&self, rgb: &[u8], w: u32, h: u32, tile_px: f32) -> Result<ScreenReport> {
        verified(self.probe_rgb(rgb, w, h, Some(tile_px))?)
    }

    /// [`Self::extract_rgba`] for a known tile period.
    ///
    /// # Errors
    /// See [`Self::extract_rgb_at`].
    pub fn extract_rgba_at(
        &self,
        rgba: &[u8],
        w: u32,
        h: u32,
        tile_px: f32,
    ) -> Result<ScreenReport> {
        verified(self.probe_rgba(rgba, w, h, Some(tile_px))?)
    }

    // ---------------------------------------------------------------- probe

    /// [`Self::extract_rgb`] without the error on a miss: the probe carries
    /// the diagnostics of the search either way.
    ///
    /// # Errors
    /// Dimension, buffer, size or period errors only.
    pub fn probe_rgb_at(&self, rgb: &[u8], w: u32, h: u32, tile_px: f32) -> Result<ScreenProbe> {
        self.probe(rgb, w, h, 3, Some(tile_px))
    }

    /// [`Self::extract_rgba`] without the error on a miss.
    ///
    /// # Errors
    /// See [`Self::probe_rgb_at`].
    pub fn probe_rgba_at(&self, rgba: &[u8], w: u32, h: u32, tile_px: f32) -> Result<ScreenProbe> {
        self.probe(rgba, w, h, 4, Some(tile_px))
    }

    /// [`Self::extract_rgb`] without the error on a miss, for an unknown
    /// period: the probe carries the diagnostics of the search either way.
    ///
    /// # Errors
    /// Dimension or buffer errors only.
    pub fn probe_rgb(
        &self,
        rgb: &[u8],
        w: u32,
        h: u32,
        tile_px: Option<f32>,
    ) -> Result<ScreenProbe> {
        self.probe(rgb, w, h, 3, tile_px)
    }

    /// [`Self::probe_rgb`] for an RGBA8 screenshot.
    ///
    /// # Errors
    /// See [`Self::probe_rgb`].
    pub fn probe_rgba(
        &self,
        rgba: &[u8],
        w: u32,
        h: u32,
        tile_px: Option<f32>,
    ) -> Result<ScreenProbe> {
        self.probe(rgba, w, h, 4, tile_px)
    }

    fn probe(
        &self,
        buf: &[u8],
        w: u32,
        h: u32,
        stride: usize,
        tile_px: Option<f32>,
    ) -> Result<ScreenProbe> {
        let (w, h) = super::validate(buf, w, h, stride, tile_px)?;
        let deficit = deficit::deficit_map(buf, w, h, stride);
        let readable = deficit.weight.iter().filter(|&&v| v > 0.0).count();
        let mut search = Search {
            best_z: f32::NEG_INFINITY,
            best_t: 0.0,
            confidence: 0.0,
            flat_coverage: readable as f32 / (w * h) as f32,
            tried: Vec::new(),
        };
        // Nothing to fold: every fold would hold less than a tile's worth
        // of pixels, whatever the period.
        if readable < MIN_FOLD_PIXELS {
            search.best_z = -1.0;
            return Ok(search.done(None));
        }
        let mut s = Scratch::new();
        let full = Window {
            x0: 0,
            y0: 0,
            w,
            h,
            stride: w,
        };
        let try_fold = |s: &mut Scratch, win: Window, t: f32, search: &mut Search| {
            let lock = self.lock(s, &deficit, win, t);
            search.saw(lock.z, t);
            let decoded = self.decode(s, lock)?;
            if decoded.confidence() > search.confidence {
                search.confidence = decoded.confidence();
            }
            decoded.report(lock, t, search.flat_coverage)
        };

        // 1. The given period, else the common device pixel ratios — folded
        //    over the whole image, no search.
        let first: Vec<f32> = tile_px.map_or_else(|| NATIVE_TILE_PX.to_vec(), |t| vec![t]);
        for t in first {
            if let Some(report) = try_fold(&mut s, full, t, &mut search) {
                return Ok(search.done(Some(report)));
            }
        }
        if tile_px.is_some() {
            return Ok(search.done(None));
        }

        // 2. Sweep the period on the densest part of the screenshot.
        let (cx, cy) = {
            let (x0, y0) = densest_window(&deficit.weight, w, h);
            (x0 + SEARCH_SIDE.min(w) / 2, y0 + SEARCH_SIDE.min(h) / 2)
        };
        let mut coarse = Vec::new();
        let mut t = MIN_TILE_PX;
        while t <= MAX_TILE_PX {
            let lock = self.lock(&mut s, &deficit, around(w, h, cx, cy, search_side(t)), t);
            coarse.push((lock.z, t));
            search.saw(lock.z, t);
            t *= COARSE_STEP;
        }
        coarse.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut fine = Vec::new();
        for &(_, t0) in coarse.iter().take(FINE_TOP) {
            let mut t = (t0 - FINE_HALF).max(MIN_TILE_PX);
            let stop = (t0 + FINE_HALF).min(MAX_TILE_PX);
            while t <= stop + 1e-3 {
                let lock = self.lock(&mut s, &deficit, around(w, h, cx, cy, search_side(t)), t);
                fine.push((lock.z, t));
                search.saw(lock.z, t);
                t += FINE_STEP;
            }
        }
        fine.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut candidates: Vec<f32> = Vec::new();
        for (_, t) in fine {
            if candidates.iter().all(|&c| (c - t).abs() > SAME_PERIOD) {
                candidates.push(t);
                if candidates.len() == MAX_DECODE_TRIES {
                    break;
                }
            }
        }

        // 3. Polish each candidate on the whole image; decode every step.
        for t in candidates {
            for k in -POLISH_STEPS..=POLISH_STEPS {
                let t = (t + k as f32 * POLISH_STEP).clamp(MIN_TILE_PX, MAX_TILE_PX);
                if let Some(report) = try_fold(&mut s, full, t, &mut search) {
                    return Ok(search.done(Some(report)));
                }
            }
        }
        Ok(search.done(None))
    }

    // ---------------------------------------------------------------- internals

    /// Folds `win` of the deficit map modulo a tile period of `t` image px
    /// into one tile, and cross-correlates the fold with the pilot pattern.
    fn lock(&self, s: &mut Scratch, d: &Deficit, win: Window, t: f32) -> Lock {
        let scale = TILE_PX as f64 / f64::from(t);
        // The window at tile scale (`tw × th`), laid out in a plane of at
        // least one tile. A region screenshot can be thinner than a tile: the
        // rest of the plane stays empty — the scale is never stretched to
        // fill it.
        let tw = ((win.w as f64 * scale).round() as usize).max(1);
        let th = ((win.h as f64 * scale).round() as usize).max(1);
        let nw = tw.max(TILE_PX);
        let nh = th.max(TILE_PX);
        if (t - TILE_PX as f32).abs() <= NATIVE_TOLERANCE {
            s.snum.clear();
            s.snum.resize(nw * nh, 0.0);
            s.sden.clear();
            s.sden.resize(nw * nh, 0.0);
            for y in 0..win.h {
                let src = (win.y0 + y) * win.stride + win.x0;
                let (drow, wrow) = (&d.deficit[src..src + win.w], &d.weight[src..src + win.w]);
                let (dst_n, dst_d) = (
                    &mut s.snum[y * nw..y * nw + win.w],
                    &mut s.sden[y * nw..y * nw + win.w],
                );
                for ((n, wt), (&v, &w)) in dst_n.iter_mut().zip(dst_d).zip(drow.iter().zip(wrow)) {
                    *n = v * w;
                    *wt = w;
                }
            }
        } else {
            // Weighted numerator and denominator are resampled together, so
            // masked pixels never bleed into the ones that are read.
            let num_row = |y: usize, out: &mut [f32]| {
                let base = (win.y0 + y) * win.stride + win.x0;
                for (o, (v, w)) in out
                    .iter_mut()
                    .zip(d.deficit[base..].iter().zip(&d.weight[base..]))
                {
                    *o = v * w;
                }
            };
            let den_row = |y: usize, out: &mut [f32]| {
                out.copy_from_slice(&d.weight[(win.y0 + y) * win.stride + win.x0..][..win.w]);
            };
            s.snum.clear();
            s.snum.resize(nw * nh, 0.0);
            s.sden.clear();
            s.sden.resize(nw * nh, 0.0);
            lay_out(
                &num_row,
                win,
                (tw, th),
                nw,
                &mut s.mid,
                &mut s.tmp,
                &mut s.snum,
            );
            lay_out(
                &den_row,
                win,
                (tw, th),
                nw,
                &mut s.mid,
                &mut s.tmp,
                &mut s.sden,
            );
        }

        // Fold modulo one tile: every tile adds to the tile's top-left.
        s.num.fill(0.0);
        s.den.fill(0.0);
        for ty in (0..nh).step_by(TILE_PX) {
            let rows = (nh - ty).min(TILE_PX);
            for tx in (0..nw).step_by(TILE_PX) {
                let cols = (nw - tx).min(TILE_PX);
                for (y, out_row) in s.num.chunks_exact_mut(TILE_PX).take(rows).enumerate() {
                    let src = (ty + y) * nw + tx;
                    let (num_s, den_s) = (&s.snum[src..src + cols], &s.sden[src..src + cols]);
                    for ((n, d), (&v, &w)) in out_row[..cols]
                        .iter_mut()
                        .zip(&mut s.den[y * TILE_PX..y * TILE_PX + cols])
                        .zip(num_s.iter().zip(den_s))
                    {
                        *n += f64::from(v);
                        *d += f64::from(w);
                    }
                }
            }
        }

        // Mean deficit per pixel, with the tile's mean removed.
        let mut seen = 0usize;
        let mut mean = 0f64;
        for i in 0..PLANE {
            if s.den[i] > 0.0 {
                seen += 1;
                let a = s.num[i] / s.den[i].max(1e-9);
                s.a[i] = a;
                mean += a;
            } else {
                s.a[i] = 0.0;
            }
        }
        if seen < MIN_FOLD_PIXELS {
            return Lock::EMPTY;
        }
        mean /= seen as f64;
        for i in 0..PLANE {
            if s.den[i] > 0.0 {
                s.a[i] -= mean;
            }
        }

        // Circular cross-correlation with the pilot plane.
        s.re.copy_from_slice(&s.a);
        s.im.fill(0.0);
        for y in 0..TILE_PX {
            self.fft.forward(&mut s.re, &mut s.im, y * TILE_PX, 1);
        }
        for x in 0..TILE_PX {
            self.fft.forward(&mut s.re, &mut s.im, x, TILE_PX);
        }
        for ((r, i), pilot) in
            s.re.iter_mut()
                .zip(&mut s.im)
                .zip(self.pilot_fft.chunks_exact(2))
        {
            let (a, b) = (*r, *i);
            (*r, *i) = (a * pilot[0] + b * pilot[1], b * pilot[0] - a * pilot[1]);
        }
        for y in 0..TILE_PX {
            self.fft.inverse(&mut s.re, &mut s.im, y * TILE_PX, 1);
        }
        for x in 0..TILE_PX {
            self.fft.inverse(&mut s.re, &mut s.im, x, TILE_PX);
        }
        let (mut sum, mut sum_sq, mut peak, mut at) = (0f64, 0f64, f64::NEG_INFINITY, 0usize);
        for (i, &c) in s.re.iter().enumerate() {
            sum += c;
            sum_sq += c * c;
            if c > peak {
                (peak, at) = (c, i);
            }
        }
        let mean = sum / PLANE as f64;
        let var = (sum_sq / PLANE as f64 - mean * mean).max(1e-12);
        Lock {
            z: ((peak - mean) / var.sqrt()) as f32,
            ix: at % TILE_PX,
            iy: at / TILE_PX,
        }
    }

    /// Soft-decodes the data chips of the fold in `s`, aligned by `lock`.
    fn decode(&self, s: &Scratch, lock: Lock) -> Option<Decoded> {
        if lock.z < 0.0 {
            return None;
        }
        let mut num = [0f64; CODED_BITS];
        let mut den = [0f64; CODED_BITS];
        for (chip, &bit) in self.layout.coded_bit.iter().enumerate() {
            if bit == NO_BIT {
                continue;
            }
            let (cy, cx) = (chip / CHIPS_PER_SIDE, chip % CHIPS_PER_SIDE);
            let (mut sum_a, mut sum_d) = (0f64, 0f64);
            for y in 1..CHIP_INNER + 1 {
                let row = ((cy * CHIP_PX + y + lock.iy) % TILE_PX) * TILE_PX;
                for x in 1..CHIP_INNER + 1 {
                    let col = (cx * CHIP_PX + x + lock.ix) % TILE_PX;
                    sum_a += s.a[row + col];
                    sum_d += s.den[row + col];
                }
            }
            // With mean deficit `bv` and mean weight `bw` of the chip, the
            // data chips of a coded bit are combined as Σ sign·bv·bw / Σ bw
            // (sign −1 where the chip is inverted), positive reading as 1.
            let sign = if self.layout.inverted[chip] {
                -1.0
            } else {
                1.0
            };
            num[bit as usize] += sign * sum_a * sum_d;
            den[bit as usize] += sum_d;
        }
        let pixels = (CHIP_INNER * CHIP_INNER) as f64;
        let mut soft = [0f32; CODED_BITS];
        for (k, sft) in soft.iter_mut().enumerate() {
            *sft = if den[k] > 1e-9 {
                (num[k] / pixels / den[k]) as f32
            } else {
                0.0
            };
        }
        Some(Decoded {
            info: conv::decode_soft(&soft),
            soft,
        })
    }
}

fn verified(probe: ScreenProbe) -> Result<ScreenReport> {
    probe.report.ok_or(Error::NotDetected {
        best_margin: Some(probe.confidence),
    })
}

/// Viterbi output of one fold, with the metrics it was fed.
struct Decoded {
    info: Vec<u8>,
    soft: [f32; CODED_BITS],
}

impl Decoded {
    /// Mean `|soft metric|` over the coded bits, in `[0, 1]`.
    fn confidence(&self) -> f32 {
        (self.soft.iter().map(|v| v.abs()).sum::<f32>() / CODED_BITS as f32).clamp(0.0, 1.0)
    }

    /// The report, when the decoded envelope validates.
    fn report(&self, lock: Lock, t: f32, flat_coverage: f32) -> Option<ScreenReport> {
        Some(ScreenReport {
            payload: super::parse_info_bits(&self.info)?,
            tile_px: t,
            // The tile origin sits `ix`/`iy` into the fold, so the image's
            // top-left corner sits that far before it, inside the tile.
            origin: (
                (TILE_PX - lock.ix) as u32 % TILE_PX as u32,
                (TILE_PX - lock.iy) as u32 % TILE_PX as u32,
            ),
            pilot_z: lock.z,
            flat_coverage,
            ber_estimate: conv::hard_mismatches(&self.info, &self.soft) as f32 / CODED_BITS as f32,
            confidence: self.confidence(),
        })
    }
}

/// A rectangle of the deficit planes, folded as one screenshot.
#[derive(Clone, Copy)]
struct Window {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    stride: usize,
}

/// Where the pilot pattern landed in a fold, and how clearly.
#[derive(Clone, Copy)]
struct Lock {
    /// `(peak − mean) / std` of the correlation map; `−1` for an empty fold.
    z: f32,
    /// Column and row of the tile origin in the fold.
    ix: usize,
    iy: usize,
}

impl Lock {
    const EMPTY: Lock = Lock {
        z: -1.0,
        ix: 0,
        iy: 0,
    };
}

/// Reusable working memory of the folds.
struct Scratch {
    /// Resampled numerator `deficit · weight` and denominator `weight`.
    snum: Vec<f32>,
    sden: Vec<f32>,
    mid: Vec<f32>,
    /// A resampled window, before it is laid out in `snum` / `sden`.
    tmp: Vec<f32>,
    /// Folded numerator and denominator over one tile.
    num: Vec<f64>,
    den: Vec<f64>,
    /// Mean-removed fold and the FFT buffers.
    a: Vec<f64>,
    re: Vec<f64>,
    im: Vec<f64>,
}

impl Scratch {
    fn new() -> Self {
        Self {
            snum: Vec::new(),
            sden: Vec::new(),
            mid: Vec::new(),
            tmp: Vec::new(),
            num: vec![0f64; PLANE],
            den: vec![0f64; PLANE],
            a: vec![0f64; PLANE],
            re: vec![0f64; PLANE],
            im: vec![0f64; PLANE],
        }
    }
}

/// What a search has seen so far, for the probe it ends in.
struct Search {
    best_z: f32,
    best_t: f32,
    confidence: f32,
    flat_coverage: f32,
    tried: Vec<f32>,
}

impl Search {
    fn saw(&mut self, z: f32, t: f32) {
        self.tried.push(t);
        if z > self.best_z {
            (self.best_z, self.best_t) = (z, t);
        }
    }

    fn done(self, report: Option<ScreenReport>) -> ScreenProbe {
        let (pilot_z, tile_px, confidence, flat_coverage) = match &report {
            Some(r) => (r.pilot_z, r.tile_px, r.confidence, r.flat_coverage),
            None => (
                self.best_z,
                self.best_t,
                self.confidence,
                self.flat_coverage,
            ),
        };
        ScreenProbe {
            report,
            pilot_z,
            tile_px,
            confidence,
            flat_coverage,
            tried: self.tried,
        }
    }
}

/// Side of the search window for a tile period: small periods are folded
/// from a proportional crop so that every fold holds about four tiles.
fn search_side(t: f32) -> usize {
    let t = f64::from(t);
    let side = if t <= TILE_PX as f64 {
        f64::from(SEARCH_SIDE as u32) * t / TILE_PX as f64
    } else {
        (4.0 * t).clamp(f64::from(SEARCH_SIDE as u32), SEARCH_SIDE_MAX)
    };
    (side.round() as usize).max(1)
}

/// The `side × side` window centred on (`cx`, `cy`), kept inside the image.
fn around(w: usize, h: usize, cx: usize, cy: usize, side: usize) -> Window {
    let (ww, wh) = (side.min(w), side.min(h));
    Window {
        x0: cx.saturating_sub(ww / 2).min(w - ww),
        y0: cy.saturating_sub(wh / 2).min(h - wh),
        w: ww,
        h: wh,
        stride: w,
    }
}

/// Centre of the square that holds the most flat weight: the densest band
/// of rows, then the densest band of columns inside it.
fn densest_window(weight: &[f32], w: usize, h: usize) -> (usize, usize) {
    let row_sum: Vec<f64> = (0..h)
        .map(|y| weight[y * w..y * w + w].iter().map(|v| f64::from(*v)).sum())
        .collect();
    let side_h = SEARCH_SIDE.min(h);
    let y0 = best_band(&row_sum, side_h);
    let mut col_sum = vec![0f64; w];
    for y in y0..y0 + side_h {
        for (c, &v) in col_sum.iter_mut().zip(&weight[y * w..y * w + w]) {
            *c += f64::from(v);
        }
    }
    (best_band(&col_sum, SEARCH_SIDE.min(w)), y0)
}

/// Start of the `side` consecutive values with the largest sum.
fn best_band(values: &[f64], side: usize) -> usize {
    let side = side.min(values.len());
    let mut sum: f64 = values[..side].iter().sum();
    let (mut best, mut best_at) = (sum, 0);
    for start in 1..=values.len() - side {
        sum += values[start + side - 1] - values[start - 1];
        if sum > best {
            (best, best_at) = (sum, start);
        }
    }
    best_at
}

// --------------------------------------------------------------------------
// resampling
// --------------------------------------------------------------------------

/// Largest number of input samples one output sample is averaged over, per
/// axis (the reader never shrinks by more than 3×).
const MAX_TAPS: usize = 4;

/// How one axis of a resampling maps input samples onto output samples.
struct Axis {
    starts: Vec<usize>,
    weights: Vec<[f32; MAX_TAPS]>,
    counts: Vec<u8>,
}

impl Axis {
    /// Maps `n` input samples onto `m` output samples: exact area averaging
    /// when shrinking, bilinear interpolation when enlarging. Either way the
    /// weights of an output sample sum to 1.
    fn new(n: usize, m: usize) -> Self {
        let ratio = n as f64 / m as f64;
        let mut starts = Vec::with_capacity(m);
        let mut weights = Vec::with_capacity(m);
        let mut counts = Vec::with_capacity(m);
        for d in 0..m {
            let mut ws = [0f32; MAX_TAPS];
            if n >= m {
                // Output sample d covers d·ratio .. (d + 1)·ratio of the input.
                let s0 = d as f64 * ratio;
                let s1 = s0 + ratio;
                starts.push(s0.floor() as usize);
                let mut count = 0usize;
                for i in starts[d].min(n - 1)..(s1.ceil() as usize).min(n) {
                    let w = ((i + 1) as f64).min(s1) - (i as f64).max(s0);
                    if w > 0.0 {
                        let k = count.min(MAX_TAPS - 1);
                        ws[k] += (w / ratio) as f32;
                        count = (count + 1).min(MAX_TAPS);
                    }
                }
                counts.push(count as u8);
            } else if n == 1 {
                starts.push(0);
                ws[0] = 1.0;
                counts.push(1);
            } else {
                // Input sample i covers i .. i + 1, so its centre is at
                // i + 0.5; output centre d + 0.5 lies at (d + 0.5)·ratio.
                let sf = (d as f64 + 0.5) * ratio - 0.5;
                let i0 = sf.floor().clamp(0.0, (n - 2) as f64) as usize;
                starts.push(i0);
                ws[0] = 1.0 - (sf - i0 as f64).clamp(0.0, 1.0) as f32;
                ws[1] = 1.0 - ws[0];
                counts.push(2);
            }
            weights.push(ws);
        }
        Self {
            starts,
            weights,
            counts,
        }
    }
}

/// Resamples `sw × sh` samples, one row at a time from `row`, to `dw × dh`.
/// Resamples `win` to tile scale (`tw × th`) and lays it out at the top-left
/// of the `nw`-strided plane `out`, whose remaining rows and columns stay 0.
fn lay_out(
    row: &impl Fn(usize, &mut [f32]),
    win: Window,
    (tw, th): (usize, usize),
    nw: usize,
    mid: &mut Vec<f32>,
    tmp: &mut Vec<f32>,
    out: &mut [f32],
) {
    resample(row, win.w, win.h, tw, th, mid, tmp);
    for (o, src) in out.chunks_exact_mut(nw).zip(tmp.chunks_exact(tw)).take(th) {
        o[..tw].copy_from_slice(src);
    }
}

fn resample(
    row: &impl Fn(usize, &mut [f32]),
    sw: usize,
    sh: usize,
    dw: usize,
    dh: usize,
    mid: &mut Vec<f32>,
    out: &mut Vec<f32>,
) {
    let (tx, ty) = (Axis::new(sw, dw), Axis::new(sh, dh));
    mid.clear();
    mid.resize(sh * dw, 0.0);
    out.clear();
    out.resize(dw * dh, 0.0);
    let mut src = vec![0f32; sw];
    for y in 0..sh {
        row(y, &mut src);
        gather(&src, 1, 0, &tx, mid, y * dw, 1);
    }
    for x in 0..dw {
        gather(mid, dw, x, &ty, out, x, dw);
    }
}

/// Writes `Σ_k weights[d][k] · src[in_base + in_stride · (starts[d] + k)]`
/// to `out[out_base + out_stride · d]` for every output sample `d`.
fn gather(
    src: &[f32],
    in_stride: usize,
    in_base: usize,
    axis: &Axis,
    out: &mut [f32],
    out_base: usize,
    out_stride: usize,
) {
    for (d, &count) in axis.counts.iter().enumerate() {
        let at = in_base + axis.starts[d] * in_stride;
        let mut acc = 0f32;
        for k in 0..usize::from(count) {
            acc += axis.weights[d][k] * src[at + k * in_stride];
        }
        out[out_base + d * out_stride] = acc;
    }
}
