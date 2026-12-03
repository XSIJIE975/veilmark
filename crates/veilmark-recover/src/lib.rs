//! # VeilMark recover
//!
//! Undo crop-and-rescale attacks by locating the attacked image inside the
//! original with multi-scale template matching, then rebuilding the original
//! canvas so the watermark's block grid lines up again. This is a pure-Rust,
//! dependency-free rewrite of `blind_watermark`'s `recover.py`
//! (`estimate_crop_parameters` + `recover_crop`), which uses OpenCV's
//! `matchTemplate` with `TM_CCOEFF_NORMED`.
//!
//! ## How it works
//!
//! [`estimate_crop`] treats the attacked image as a template and searches the
//! original for the placement `(x, y, w, h)` that maximises the zero-mean
//! normalised cross-correlation between the original and the attacked image
//! resampled to `w × h`. Window means and variances come from integral
//! images, so a placement costs one dot product.
//!
//! The search is coarse-to-fine over a ≤4-level 2× pyramid of both images
//! (short side of the coarsest original level ≥ 48 px). The coarsest level
//! scans ≥ 40 scales over the whole `[scale_min, scale_max]` range × every
//! position; each finer level only re-scans ±3 px around the previous optimum
//! and 7 scales within ±1 previous step; a final full-resolution pass steps
//! the template width by 1 px (`best_w ± 3`, height ± 2 px around the height
//! the width implies) with ±2 px positions. A result scoring below 0.6 is
//! re-searched from a finer level, because a coarse level cannot discriminate
//! content finer than its own resolution. The result is a pixel-accurate
//! placement (≤ 1 px), which [`restore`] uses to rebuild an
//! `original_w × original_h` canvas.
//!
//! Only uniform scaling is modelled (as in `blind_watermark`): no rotation,
//! perspective or non-uniform stretch.
//!
//! ## Usage
//!
//! ```
//! use veilmark_core::image::{Gray8, Rgb8};
//! use veilmark_core::rng::Mt19937;
//! use veilmark_recover::estimate_and_restore;
//!
//! // A photo-like texture: smooth random structure plus fine noise.
//! let (w, h) = (120u32, 96u32);
//! let mut rng = Mt19937::new(1);
//! let mut cells = Gray8::filled(w / 16 + 2, h / 16 + 2, [0]);
//! for y in 0..cells.h {
//!     for x in 0..cells.w {
//!         cells.set(x as i64, y as i64, [rng.next_u32() as u8]);
//!     }
//! }
//! let smooth = cells.resize_bilinear(w, h);
//! let mut original = Rgb8::filled(w, h, [0; 3]);
//! for (i, v) in smooth.data.iter().enumerate() {
//!     let v = (i32::from(*v) + rng.interval_inclusive(20) as i32 - 10).clamp(0, 255) as u8;
//!     original.data[i * 3..i * 3 + 3].copy_from_slice(&[v; 3]);
//! }
//! // Crop (20, 12, 80, 60) and shrink it to 60 %.
//! let attacked = original.crop(20, 12, 80, 60, [0; 3]).resize_area(48, 36);
//!
//! let (est, restored) = estimate_and_restore(&original, &attacked, 0.5, 2.0);
//! assert!(est.x.abs_diff(20) <= 1 && est.y.abs_diff(12) <= 1);
//! assert!(est.w.abs_diff(80) <= 1 && est.h.abs_diff(60) <= 1);
//! assert!(est.score >= 0.9);
//! assert_eq!((restored.w, restored.h), (w, h));
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod ncc;

use ncc::{best_over_scales, best_with_size, template_dims, Level, Match, PosWindow};
use veilmark_core::image::{Gray8, Rgb8};

/// Maximum number of pyramid levels, counting the full-resolution one.
const MAX_LEVELS: usize = 4;
/// Smallest short side of the coarsest *original* level.
const MIN_COARSE_SIDE: u32 = 48;
/// Smallest short side of the coarsest *attacked* level; keeps the coarse
/// scale scan meaningful.
const MIN_COARSE_TEMPLATE_SIDE: u32 = 16;
/// Fewest scales sampled on the coarsest level.
const MIN_COARSE_SCALES: usize = 40;
/// Most scales sampled on the coarsest level.
const MAX_COARSE_SCALES: usize = 80;
/// Coarse-scan budget (multiply-adds); a small template inside a large image
/// gets one more pyramid level while it is exceeded.
const COARSE_BUDGET: f64 = 3e8;
/// A full search scoring below this is not trusted: the search is redone
/// from a finer level.
const RETRY_MIN_SCORE: f64 = 0.6;
/// Largest coarse scan (multiply-adds) such a retry may cost.
const RETRY_BUDGET: f64 = 2e9;
/// Half-width (px) of the position window when refining one level up.
const REFINE_POS_RADIUS: i64 = 3;
/// Half-width (px) of the position window in the final full-resolution pass.
const FINAL_POS_RADIUS: i64 = 2;
/// Half-width (px) of the template-width window in the final pass.
const FINAL_WIDTH_RADIUS: i64 = 3;
/// Half-width (px) of the template-height window in the final pass, around
/// the height implied by each width (the two axes of an attack round
/// independently).
const FINAL_HEIGHT_RADIUS: i64 = 2;
/// Half-width (in previous-step units) of the scale window when refining.
const REFINE_SCALE_SPAN: i64 = 3;

/// Estimated placement of the attacked image inside the original.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropEstimate {
    /// Left edge in original-image pixels.
    pub x: u32,
    /// Top edge in original-image pixels.
    pub y: u32,
    /// Width of the attacked content measured in original-image pixels
    /// (`attacked.w * scale`, rounded).
    pub w: u32,
    /// Height in original-image pixels (`attacked.h * scale`, rounded).
    pub h: u32,
    /// Scale factor attacked → original (`scale_min ≤ scale ≤ scale_max`).
    pub scale: f64,
    /// Normalised cross-correlation of the best match in `[-1, 1]`
    /// (≥ ~0.6 is trustworthy; 0 means the images carry no usable texture).
    pub score: f64,
}

/// Searches for `attacked` inside `original` (both grayscale) over
/// `[scale_min, scale_max]`.
///
/// `scale` maps attacked pixels to original pixels: the template tried at
/// scale `s` is `attacked` resampled to
/// `(round(attacked.w · s), round(attacked.h · s))`, so a crop that was
/// shrunk to 60 % is found with `scale ≈ 1 / 0.6`. The range is clamped so
/// the template never exceeds `original`; `scale_min ≥ scale_max` searches a
/// single scale.
///
/// Images without texture yield `score == 0` and an identity-ish placement at
/// `(0, 0)`; empty inputs yield an all-zero estimate. The function never
/// panics.
#[must_use]
pub fn estimate_crop(
    original: &Gray8,
    attacked: &Gray8,
    scale_min: f64,
    scale_max: f64,
) -> CropEstimate {
    let range = Range::new(original, attacked, scale_min, scale_max);
    if original.w == 0 || original.h == 0 || attacked.w == 0 || attacked.h == 0 {
        let scale = 1.0_f64.clamp(range.lo, range.hi);
        return CropEstimate {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            scale,
            score: 0.0,
        };
    }

    // Coarse-to-fine search, retried while untrustworthy.
    let depth = pyramid_depth(original, attacked, &range);
    let pyramid = Pyramid::new(original, attacked, depth);
    let mut coarse = depth - 1;
    let mut best = pyramid.search(&range, coarse);
    // A coarse level may lock onto a false peak while getting the scale
    // roughly right: rescan every position one level finer at that scale.
    if coarse > 0 && best.score < RETRY_MIN_SCORE {
        let d = range.coarse_step(range.scale_count(pyramid.att[coarse].w));
        let scales: Vec<f64> = if range.single {
            vec![range.lo]
        } else {
            [-1.0, 0.0, 1.0]
                .iter()
                .map(|&j| range.clamp(best.scale + j * d))
                .collect()
        };
        let again = pyramid.search_scales(&range, coarse - 1, &scales);
        if again.score > best.score {
            best = again;
            coarse -= 1;
        }
    }
    // Still untrusted: redo the whole search from a finer level.
    while coarse > 0
        && best.score < RETRY_MIN_SCORE
        && coarse_cost(original, attacked, coarse - 1, &range) <= RETRY_BUDGET
    {
        coarse -= 1;
        let again = pyramid.search(&range, coarse);
        if again.score > best.score {
            best = again;
        }
    }

    let score = if best.score.is_finite() {
        best.score.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    if score <= 0.0 {
        // Nothing to match: a legal identity-ish estimate at the origin.
        let s = 1.0_f64.clamp(range.lo, range.hi);
        let (w, h) = template_dims(attacked.w, attacked.h, original.w, original.h, s);
        return CropEstimate {
            x: 0,
            y: 0,
            w,
            h,
            scale: s,
            score,
        };
    }
    // A single scale that rounds to exactly the matched width and height.
    let scale = if range.single {
        range.lo
    } else {
        consistent_scale(best.w, best.h, attacked.w, attacked.h, &range)
    };
    let (w, h) = template_dims(attacked.w, attacked.h, original.w, original.h, scale);
    // Keep the content inside the canvas even if the clamped scale rounded
    // the size one pixel up from the matched template.
    let x = (best.x as u32).min(original.w - w);
    let y = (best.y as u32).min(original.h - h);
    CropEstimate {
        x,
        y,
        w,
        h,
        scale,
        score,
    }
}

/// Builds an `original_w × original_h` canvas filled with `fill`, resamples
/// `attacked` to `(est.w, est.h)` with bilinear interpolation and pastes it
/// at `(est.x, est.y)` (clipped to the canvas).
#[must_use]
pub fn restore(
    original_w: u32,
    original_h: u32,
    attacked: &Rgb8,
    est: &CropEstimate,
    fill: [u8; 3],
) -> Rgb8 {
    let mut canvas = Rgb8::filled(original_w, original_h, fill);
    if est.w == 0 || est.h == 0 || attacked.w == 0 || attacked.h == 0 {
        return canvas;
    }
    let scaled = attacked.resize_bilinear(est.w, est.h);
    canvas.paste(&scaled, i64::from(est.x), i64::from(est.y));
    canvas
}

/// Convenience: converts both images to grayscale, estimates the placement
/// and restores `attacked` onto an `original`-sized canvas, filling the
/// surroundings with neutral gray (`[128, 128, 128]`).
#[must_use]
pub fn estimate_and_restore(
    original: &Rgb8,
    attacked: &Rgb8,
    scale_min: f64,
    scale_max: f64,
) -> (CropEstimate, Rgb8) {
    let (orig_gray, att_gray) = (original.to_gray(), attacked.to_gray());
    let est = estimate_crop(&orig_gray, &att_gray, scale_min, scale_max);
    let restored = restore(original.w, original.h, attacked, &est, [128; 3]);
    (est, restored)
}

// ----------------------------------------------------------------- search

/// The sanitised, fitted scale range.
struct Range {
    lo: f64,
    hi: f64,
    single: bool,
}

impl Range {
    /// Clamps the user bounds to sane values and to what fits inside
    /// `original`.
    fn new(original: &Gray8, attacked: &Gray8, scale_min: f64, scale_max: f64) -> Self {
        let (mut lo, mut hi) = (sane_bound(scale_min), sane_bound(scale_max));
        let mut single = scale_min >= scale_max;
        if single {
            hi = lo;
        }
        if original.w > 0 && original.h > 0 && attacked.w > 0 && attacked.h > 0 {
            let fit = (f64::from(original.w) / f64::from(attacked.w))
                .min(f64::from(original.h) / f64::from(attacked.h));
            hi = hi.min(fit);
            if lo > hi {
                lo = hi;
                single = true;
            }
        }
        if hi - lo <= 1e-12 {
            single = true;
        }
        Self { lo, hi, single }
    }

    /// Clamps `s` into the range.
    fn clamp(&self, s: f64) -> f64 {
        s.clamp(self.lo, self.hi)
    }

    /// Scales to sample on the coarsest level: at least [`MIN_COARSE_SCALES`],
    /// fine enough that one step moves the coarse template width by ≤ 1 px.
    fn scale_count(&self, coarse_att_w: u32) -> usize {
        if self.single {
            return 1;
        }
        let fine = ((self.hi - self.lo) * f64::from(coarse_att_w)).ceil() as usize + 1;
        fine.clamp(MIN_COARSE_SCALES, MAX_COARSE_SCALES)
    }

    /// Scale step of a coarse scan with `count` samples (0 when single).
    fn coarse_step(&self, count: usize) -> f64 {
        if self.single || count < 2 {
            0.0
        } else {
            (self.hi - self.lo) / (count - 1) as f64
        }
    }
}

/// `v` if it is a positive finite scale, else 1.
fn sane_bound(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        1.0
    }
}

/// Both pyramids: `levels[l]` is the original at `l` halvings (with integral
/// images), `att[l]` the attacked image at the same halvings.
struct Pyramid {
    levels: Vec<Level>,
    att: Vec<Gray8>,
}

impl Pyramid {
    fn new(original: &Gray8, attacked: &Gray8, depth: usize) -> Self {
        let orig_pyr = build_pyramid(original, depth);
        let levels: Vec<Level> = orig_pyr.iter().map(Level::from_image).collect();
        Self {
            levels,
            att: build_pyramid(attacked, depth),
        }
    }

    /// Full coarse-to-fine search whose coarse scan runs at level `coarse`:
    /// every scale × every position there, then ±3 px / 7 scales per finer
    /// level, then the final width × height pass at full resolution.
    fn search(&self, range: &Range, coarse: usize) -> Match {
        let (best, mut step) = coarse_scan(&self.levels[coarse], &self.att[coarse], range);
        self.descend(range, coarse, best, &mut step)
    }

    /// Same, but the scan at level `coarse` covers every position at exactly
    /// `scales` instead of the whole range.
    fn search_scales(&self, range: &Range, coarse: usize, scales: &[f64]) -> Match {
        let best = best_over_scales(
            &self.levels[coarse],
            &self.att[coarse],
            scales,
            PosWindow::FULL,
        );
        // Spread of the given scales, for the first refinement below them.
        let mut step = scales
            .iter()
            .zip(scales.iter().skip(1))
            .map(|(&a, &b)| (b - a).abs())
            .fold(0.0, f64::max);
        if range.single {
            step = 0.0;
        }
        self.descend(range, coarse, best, &mut step)
    }

    /// Refines `best` from level `coarse` down to full resolution.
    fn descend(&self, range: &Range, coarse: usize, mut best: Match, step: &mut f64) -> Match {
        for l in (0..coarse).rev() {
            let s_step = refine_step(range, *step, self.att[l].w);
            let (cx, cy) = (2 * best.x as i64, 2 * best.y as i64);
            best = refine(&self.levels[l], &self.att[l], range, best, s_step, cx, cy);
            *step = s_step;
        }
        // Without a pyramid the coarse scan already ran at full resolution;
        // do one scale refinement around its own optimum before sizing.
        if coarse == 0 && !range.single {
            let s_step = refine_step(range, *step, self.att[0].w);
            let (cx, cy) = (best.x as i64, best.y as i64);
            best = refine(&self.levels[0], &self.att[0], range, best, s_step, cx, cy);
        }
        if !range.single {
            best = refine_size(&self.levels[0], &self.att[0], range, best);
        }
        best
    }
}

/// Number of pyramid levels (≤ [`MAX_LEVELS`]): the coarsest original level
/// keeps a short side ≥ [`MIN_COARSE_SIDE`], the coarsest attacked level
/// ≥ [`MIN_COARSE_TEMPLATE_SIDE`], and a small template inside a large image
/// goes coarser while the coarse scan would exceed [`COARSE_BUDGET`].
fn pyramid_depth(original: &Gray8, attacked: &Gray8, range: &Range) -> usize {
    let (omin, amin) = (original.w.min(original.h), attacked.w.min(attacked.h));
    let mut depth = 1;
    while depth < MAX_LEVELS
        && (omin >> depth) >= MIN_COARSE_SIDE
        && (amin >> depth) >= MIN_COARSE_TEMPLATE_SIDE
    {
        depth += 1;
    }
    while depth < MAX_LEVELS
        && (omin >> depth) >= MIN_COARSE_SIDE
        && coarse_cost(original, attacked, depth, range) > COARSE_BUDGET
    {
        depth += 1;
    }
    depth
}

/// Multiply-adds of a full coarse scan at level index `d` (upper bound).
fn coarse_cost(original: &Gray8, attacked: &Gray8, d: usize, range: &Range) -> f64 {
    let shift = |v: u32| (v >> d).max(1);
    let (ow, oh) = (shift(original.w), shift(original.h));
    let (aw, ah) = (shift(attacked.w), shift(attacked.h));
    let count = range.scale_count(aw) as f64;
    [range.lo, 0.5 * (range.lo + range.hi), range.hi]
        .iter()
        .map(|&s| {
            let (tw, th) = template_dims(aw, ah, ow, oh, s);
            let positions = f64::from(ow - tw + 1) * f64::from(oh - th + 1);
            positions * f64::from(tw * th) * count
        })
        .fold(0.0, f64::max)
}

/// `levels[0] = img`, `levels[l]` = half-resolution area resize of `levels[l - 1]`.
fn build_pyramid(img: &Gray8, depth: usize) -> Vec<Gray8> {
    let mut levels = Vec::with_capacity(depth);
    levels.push(img.clone());
    while let Some(prev) = levels.last() {
        if levels.len() >= depth {
            break;
        }
        let (nw, nh) = (prev.w.div_ceil(2).max(1), prev.h.div_ceil(2).max(1));
        levels.push(prev.resize_area(nw, nh));
    }
    levels
}

/// `count` evenly spaced values from `lo` to `hi` inclusive (`count ≥ 2`).
fn linspace(lo: f64, hi: f64, count: usize) -> Vec<f64> {
    (0..count)
        .map(|i| lo + (hi - lo) * i as f64 / (count - 1) as f64)
        .collect()
}

/// Full scan of one level: every scale in the range × every position.
/// Returns the best match and the scale step that was used.
fn coarse_scan(level: &Level, attacked: &Gray8, range: &Range) -> (Match, f64) {
    let count = range.scale_count(attacked.w);
    let scales: Vec<f64> = if range.single {
        vec![range.lo]
    } else {
        linspace(range.lo, range.hi, count)
    };
    let best = best_over_scales(level, attacked, &scales, PosWindow::FULL);
    (best, range.coarse_step(count))
}

/// Scale step for the next finer level: a third of the previous step, but at
/// least enough to move the template width by 1 px (never when single).
fn refine_step(range: &Range, prev_step: f64, att_w: u32) -> f64 {
    if range.single {
        0.0
    } else {
        (prev_step / 3.0).max(1.0 / f64::from(att_w.max(1)))
    }
}

/// Re-scans `level` around `(cx, cy)` — twice the coarser optimum, or the
/// optimum itself when no pyramid was used — over 7 scales within ±1 `s_step`
/// of its scale.
fn refine(
    level: &Level,
    attacked: &Gray8,
    range: &Range,
    best: Match,
    s_step: f64,
    cx: i64,
    cy: i64,
) -> Match {
    let scales: Vec<f64> = if range.single {
        vec![range.lo]
    } else {
        (-REFINE_SCALE_SPAN..=REFINE_SCALE_SPAN)
            .map(|j| range.clamp(best.scale + j as f64 * s_step))
            .collect()
    };
    let win = PosWindow::around(cx, cy, REFINE_POS_RADIUS);
    best_over_scales(level, attacked, &scales, win)
}

/// Final full-resolution pass over template sizes: width in 1 px steps within
/// [`FINAL_WIDTH_RADIUS`] of `best.w`, each with heights within
/// [`FINAL_HEIGHT_RADIUS`] of the height that width implies (an attack rounds
/// both axes independently, so no single scale reproduces both exactly);
/// positions within [`FINAL_POS_RADIUS`].
fn refine_size(level: &Level, attacked: &Gray8, range: &Range, best: Match) -> Match {
    let (w_lo, w_hi) = allowed_widths(range, attacked.w, level.w as u32);
    let lo = (i64::from(best.w) - FINAL_WIDTH_RADIUS).max(w_lo);
    let hi = (i64::from(best.w) + FINAL_WIDTH_RADIUS).min(w_hi);
    let win = PosWindow::around(best.x as i64, best.y as i64, FINAL_POS_RADIUS);
    let (max_w, max_h) = (level.w as u32, level.h as u32);
    let mut out = best;
    for tw in lo..=hi {
        let s = tw as f64 / f64::from(attacked.w);
        let implied = i64::from(template_dims(attacked.w, attacked.h, max_w, max_h, s).1);
        for th in (implied - FINAL_HEIGHT_RADIUS)..=(implied + FINAL_HEIGHT_RADIUS) {
            if th < 1 || th as usize > level.h {
                continue;
            }
            let m = best_with_size(level, attacked, tw as u32, th as u32, s, win);
            if m.score > out.score {
                out = m;
            }
        }
    }
    out
}

/// Integer template widths whose implied scale `tw / aw` lies in `range`.
fn allowed_widths(range: &Range, aw: u32, max_w: u32) -> (i64, i64) {
    let awf = f64::from(aw);
    let lo = ((awf * range.lo - 1e-9).ceil() as i64).max(1);
    let hi = ((awf * range.hi + 1e-9).floor() as i64)
        .min(i64::from(max_w))
        .max(1);
    (lo.min(hi), hi)
}

/// A scale in `range` whose rounded template size is exactly `(tw, th)`,
/// when the two implied scales are compatible; otherwise the width's scale.
fn consistent_scale(tw: u32, th: u32, aw: u32, ah: u32, range: &Range) -> f64 {
    let (awf, ahf) = (f64::from(aw), f64::from(ah));
    let lo = ((f64::from(tw) - 0.5) / awf).max((f64::from(th) - 0.5) / ahf);
    let hi = ((f64::from(tw) + 0.5) / awf).min((f64::from(th) + 0.5) / ahf);
    let s = if lo < hi {
        0.5 * (lo + hi)
    } else {
        f64::from(tw) / awf
    };
    s.clamp(range.lo, range.hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use veilmark_core::rng::Mt19937;

    const W: u32 = 640;
    const H: u32 = 480;

    /// A smooth random field: uniform bytes on a `cell`-pixel grid, bilinearly
    /// upscaled to `w × h`, centred on 0 with contrast `amp`.
    fn smooth_field(rng: &mut Mt19937, w: u32, h: u32, cell: u32, amp: i32) -> Vec<i32> {
        let (sw, sh) = ((w / cell + 2).max(1), (h / cell + 2).max(1));
        let mut small = Gray8::filled(sw, sh, [0]);
        for y in 0..sh {
            for x in 0..sw {
                small.set(x as i64, y as i64, [rng.next_u32() as u8]);
            }
        }
        small
            .resize_bilinear(w, h)
            .data
            .iter()
            .map(|&v| (i32::from(v) - 128) * amp / 128)
            .collect()
    }

    fn luma_field(rng: &mut Mt19937, w: u32, h: u32) -> Vec<i32> {
        let short = w.min(h);
        let coarse = smooth_field(rng, w, h, (short / 30).clamp(4, 16), 80);
        let mid = smooth_field(rng, w, h, (short / 120).clamp(2, 4), 40);
        (0..coarse.len())
            .map(|i| coarse[i] + mid[i] + rng.interval_inclusive(20) as i32 - 10)
            .collect()
    }

    /// Deterministic photo-like texture: smooth large-scale structure, a
    /// mid-frequency component and a little fine noise, so every pyramid
    /// level carries structure shared between an image and its resamples.
    /// (Per-pixel patterns such as `(7x + 13y) & 0xff` alias away when a
    /// pyramid level averages 8 × 8 blocks and cannot be matched there.)
    fn textured(w: u32, h: u32) -> Rgb8 {
        let mut rng = Mt19937::new(0x5eed);
        let a = luma_field(&mut rng, w, h);
        let b = luma_field(&mut rng, w, h);
        let mut img = Rgb8::filled(w, h, [0; 3]);
        for i in 0..a.len() {
            let px = [a[i], (a[i] + b[i]) / 2, b[i]].map(|v| (v + 128).clamp(0, 255) as u8);
            img.data[i * 3..i * 3 + 3].copy_from_slice(&px);
        }
        img
    }

    fn check_estimate(est: &CropEstimate, x: u32, y: u32, w: u32, h: u32, what: &str) {
        assert!(est.x.abs_diff(x) <= 1, "{what}: x {} vs {x}", est.x);
        assert!(est.y.abs_diff(y) <= 1, "{what}: y {} vs {y}", est.y);
        assert!(est.w.abs_diff(w) <= 1, "{what}: w {} vs {w}", est.w);
        assert!(est.h.abs_diff(h) <= 1, "{what}: h {} vs {h}", est.h);
        assert!(est.score >= 0.9, "{what}: score {}", est.score);
    }

    /// The documented invariants: `w`/`h` derive from `scale`, which lies in
    /// the requested range, and the content stays inside the original.
    fn check_invariants(
        est: &CropEstimate,
        aw: u32,
        ah: u32,
        (ow, oh): (u32, u32),
        range: (f64, f64),
        what: &str,
    ) {
        assert_eq!(
            est.w,
            (f64::from(aw) * est.scale).round() as u32,
            "{what}: w/scale"
        );
        assert_eq!(
            est.h,
            (f64::from(ah) * est.scale).round() as u32,
            "{what}: h/scale"
        );
        assert!(
            est.scale >= range.0 && est.scale <= range.1,
            "{what}: scale {}",
            est.scale
        );
        assert!(
            est.x + est.w <= ow && est.y + est.h <= oh,
            "{what}: {est:?}"
        );
    }

    #[test]
    fn recovers_random_crop_and_scale_attacks() {
        let original = textured(W, H).to_gray();
        let factors = [0.5, 0.6, 0.8, 1.0, 1.25];
        let mut rng = Mt19937::new(2024_1201);
        for (i, &f) in factors.iter().cycle().take(10).enumerate() {
            // Crop of w×h at (x, y), then resized by f (area averaging).
            let w = 200 + rng.interval_inclusive(300);
            let h = 150 + rng.interval_inclusive(250);
            let x = rng.interval_inclusive(W - w);
            let y = rng.interval_inclusive(H - h);
            let aw = (f64::from(w) * f).round() as u32;
            let ah = (f64::from(h) * f).round() as u32;
            let attacked = original
                .crop(x as i64, y as i64, w, h, [0])
                .resize_area(aw, ah);

            let est = estimate_crop(&original, &attacked, 0.4, 2.5);
            let what = format!("case {i}: factor {f} at ({x}, {y}) {w}x{h}");
            check_estimate(&est, x, y, w, h, &what);
            check_invariants(&est, aw, ah, (W, H), (0.4, 2.5), &what);
            assert!(
                (est.scale - 1.0 / f).abs() < 0.01,
                "{what}: scale {}",
                est.scale
            );
        }
    }

    #[test]
    fn recovers_when_scale_is_attacked_to_original() {
        // Same factors, but now the crop is `round(w·s)` wide and the attacked
        // image is `w` wide: `s` is directly the attacked → original scale.
        let original = textured(W, H).to_gray();
        let mut rng = Mt19937::new(7);
        for s in [0.5, 0.6, 0.8, 1.0, 1.25] {
            let w = 160 + rng.interval_inclusive(200);
            let h = 120 + rng.interval_inclusive(160);
            let cw = (f64::from(w) * s).round() as u32;
            let ch = (f64::from(h) * s).round() as u32;
            let x = rng.interval_inclusive(W - cw);
            let y = rng.interval_inclusive(H - ch);
            let attacked = original
                .crop(x as i64, y as i64, cw, ch, [0])
                .resize_area(w, h);

            let est = estimate_crop(&original, &attacked, 0.25, 2.0);
            let what = format!("scale {s} at ({x}, {y}) {cw}x{ch}");
            check_estimate(&est, x, y, cw, ch, &what);
            check_invariants(&est, w, h, (W, H), (0.25, 2.0), &what);
            assert!((est.scale - s).abs() < 0.01, "{what}: scale {}", est.scale);
        }
    }

    #[test]
    fn recovers_across_image_sizes_and_ranges() {
        let mut rng = Mt19937::new(4242);
        for (w, h) in [
            (320u32, 240u32),
            (800, 600),
            (1024, 768),
            (641, 481),
            (200, 300),
        ] {
            let original = textured(w, h).to_gray();
            for (case, frac) in [0.8, 0.65, 0.5, 0.4].iter().enumerate() {
                let cw = (f64::from(w) * frac) as u32 - rng.interval_inclusive(w / 10);
                let ch = (f64::from(h) * frac) as u32 - rng.interval_inclusive(h / 10);
                let x = rng.interval_inclusive(w - cw);
                let y = rng.interval_inclusive(h - ch);
                let f = 0.5 + 0.75 * rng.next_f64();
                let aw = ((f64::from(cw) * f).round() as u32).max(1);
                let ah = ((f64::from(ch) * f).round() as u32).max(1);
                let attacked = original
                    .crop(x as i64, y as i64, cw, ch, [0])
                    .resize_area(aw, ah);
                // Alternate between a wide range and one bracketing the truth.
                let (lo, hi) = if case % 2 == 0 {
                    (0.4, 2.5)
                } else {
                    (1.0 / f - 0.15, 1.0 / f + 0.15)
                };
                let est = estimate_crop(&original, &attacked, lo, hi);
                let what = format!("{w}x{h} case {case}: f={f:.3} at ({x},{y}) {cw}x{ch}");
                check_estimate(&est, x, y, cw, ch, &what);
                check_invariants(&est, aw, ah, (w, h), (lo, hi), &what);
            }
        }
    }

    /// A per-pixel sawtooth (`blind_watermark`-style test pattern) has no
    /// structure left at the coarsest pyramid level; the search must notice
    /// that and recover from a finer level. Its full-resolution NCC is lower
    /// than for smooth content, so only the placement is asserted here.
    #[test]
    fn recovers_per_pixel_sawtooth_pattern() {
        for (w, h) in [(W, H), (320, 240)] {
            let mut original = Gray8::filled(w, h, [0]);
            for y in 0..h {
                for x in 0..w {
                    let v = ((x * 7 + y * 13 + (x * x + y * y) % 97) & 0xff) as u8;
                    original.set(x as i64, y as i64, [v]);
                }
            }
            for f in [0.5, 0.6, 0.8, 1.0, 1.25] {
                let (cw, ch) = (w * 3 / 4, h * 3 / 4);
                let (x, y) = (w / 8, h / 8);
                let aw = (f64::from(cw) * f).round() as u32;
                let ah = (f64::from(ch) * f).round() as u32;
                let attacked = original
                    .crop(x as i64, y as i64, cw, ch, [0])
                    .resize_area(aw, ah);
                let est = estimate_crop(&original, &attacked, 0.4, 2.5);
                let what = format!("{w}x{h} sawtooth f={f}");
                assert!(est.x.abs_diff(x) <= 1, "{what}: x {} vs {x}", est.x);
                assert!(est.y.abs_diff(y) <= 1, "{what}: y {} vs {y}", est.y);
                assert!(est.w.abs_diff(cw) <= 1, "{what}: w {} vs {cw}", est.w);
                assert!(est.h.abs_diff(ch) <= 1, "{what}: h {} vs {ch}", est.h);
                assert!(est.score >= 0.6, "{what}: score {}", est.score);
            }
        }
    }

    #[test]
    fn identity_when_not_attacked() {
        let original = textured(W, H).to_gray();
        let est = estimate_crop(&original, &original, 0.5, 2.0);
        check_estimate(&est, 0, 0, W, H, "identity");
        assert!((est.scale - 1.0).abs() < 1e-9, "scale {}", est.scale);

        // Whole image rescaled (no crop).
        let attacked = original.resize_area(W / 2, H / 2);
        let est = estimate_crop(&original, &attacked, 0.5, 2.0);
        check_estimate(&est, 0, 0, W, H, "rescaled");
        assert!((est.scale - 2.0).abs() < 0.01, "scale {}", est.scale);
    }

    #[test]
    fn restore_builds_original_sized_canvas() {
        let original = textured(200, 150);
        let attacked = original.crop(50, 30, 120, 90, [0; 3]).resize_area(72, 54);
        let est = estimate_crop(&original.to_gray(), &attacked.to_gray(), 0.5, 2.0);
        let fill = [9, 8, 7];
        let restored = restore(200, 150, &attacked, &est, fill);
        assert_eq!((restored.w, restored.h), (200, 150));

        let scaled = attacked.resize_bilinear(est.w, est.h);
        let mut inside = 0;
        for y in 0..150 {
            for x in 0..200 {
                let px = restored.get(x as i64, y as i64, [0; 3]);
                let is_inside = x >= est.x && y >= est.y && x < est.x + est.w && y < est.y + est.h;
                if is_inside {
                    inside += 1;
                    let sx = i64::from(x) - i64::from(est.x);
                    let sy = i64::from(y) - i64::from(est.y);
                    assert_eq!(px, scaled.get(sx, sy, [0; 3]));
                } else {
                    assert_eq!(px, fill, "({x}, {y})");
                }
            }
        }
        assert_eq!(inside, est.w * est.h);
        // The restored content is close to the original crop.
        let mut diff = 0.0;
        for y in 0..est.h {
            for x in 0..est.w {
                let a = i64::from(x) + i64::from(est.x);
                let b = i64::from(y) + i64::from(est.y);
                let r = restored.get(a, b, [0; 3]);
                let o = original.get(a, b, [0; 3]);
                for k in 0..3 {
                    diff += f64::from(r[k].abs_diff(o[k]));
                }
            }
        }
        let mad = diff / f64::from(est.w * est.h * 3);
        assert!(mad < 16.0, "mean abs diff {mad}");
    }

    #[test]
    fn solid_and_degenerate_inputs_do_not_panic() {
        let solid = Gray8::filled(100, 80, [77]);
        let est = estimate_crop(&solid, &Gray8::filled(60, 40, [77]), 0.5, 2.0);
        assert_eq!(est.score, 0.0);
        assert_eq!((est.x, est.y), (0, 0));
        assert!((0.5..=2.0).contains(&est.scale));
        assert_eq!(est.w, (60.0 * est.scale).round() as u32);
        assert_eq!(est.h, (40.0 * est.scale).round() as u32);

        // Flat original, textured attacked: still a legal, in-canvas estimate.
        let attacked = textured(60, 40).to_gray();
        let est = estimate_crop(&solid, &attacked, 0.5, 2.0);
        assert_eq!(est.score, 0.0);
        assert!(est.x + est.w <= 100 && est.y + est.h <= 80, "{est:?}");

        // Attacked larger than the original: the scale is clamped to fit.
        let original = textured(100, 80).to_gray();
        let big = textured(160, 120).to_gray();
        let est = estimate_crop(&original, &big, 0.5, 2.0);
        assert!(est.x + est.w <= 100 && est.y + est.h <= 80, "{est:?}");
        assert!(est.w >= 1 && est.h >= 1);
        assert!(est.scale <= 1.0, "{est:?}");
        let restored = restore(100, 80, &textured(160, 120), &est, [1; 3]);
        assert_eq!((restored.w, restored.h), (100, 80));

        // Single scale (scale_min >= scale_max), both orders, and bad bounds.
        for (lo, hi) in [
            (1.0, 1.0),
            (2.0, 1.0),
            (f64::NAN, f64::INFINITY),
            (-1.0, 0.0),
        ] {
            let original = textured(120, 96).to_gray();
            let attacked = original.crop(20, 10, 80, 60, [0]).resize_area(40, 30);
            let est = estimate_crop(&original, &attacked, lo, hi);
            assert!((-1.0..=1.0).contains(&est.score), "{est:?}");
            assert!(est.x + est.w <= 120 && est.y + est.h <= 96, "{est:?}");
            // Bad or single bounds must never panic and must stay legal: the
            // scale is the sane lower bound, clamped to fit (fit = 3.0 here).
            let slo = if lo.is_finite() && lo > 0.0 { lo } else { 1.0 };
            assert_eq!(est.scale, slo.min(3.0), "{est:?}");
        }
        // An exact single scale finds the position precisely.
        let original = textured(120, 96).to_gray();
        let attacked = original.crop(20, 10, 80, 60, [0]).resize_area(40, 30);
        let est = estimate_crop(&original, &attacked, 2.0, 2.0);
        check_estimate(&est, 20, 10, 80, 60, "single scale");
        assert_eq!(est.scale, 2.0);

        // Tiny and empty images.
        let one = Gray8::filled(1, 1, [5]);
        for est in [
            estimate_crop(&one, &one, 0.5, 2.0),
            estimate_crop(&Gray8::filled(0, 0, [0]), &one, 0.5, 2.0),
            estimate_crop(&one, &Gray8::filled(0, 0, [0]), 0.5, 2.0),
            estimate_crop(
                &textured(3, 2).to_gray(),
                &textured(2, 2).to_gray(),
                0.5,
                2.0,
            ),
        ] {
            assert!(est.score.is_finite(), "{est:?}");
        }
        let (est, restored) =
            estimate_and_restore(&Rgb8::filled(0, 0, [0; 3]), &textured(4, 4), 0.5, 2.0);
        assert_eq!((est.w, est.h), (0, 0));
        assert_eq!((restored.w, restored.h), (0, 0));
    }

    #[test]
    fn estimate_and_restore_round_trips_the_watermark() {
        use veilmark_core::{Keys, Strength, Watermarker};
        let (w, h) = (W, H);
        let base = textured(w, h);
        let mut rgba = Vec::with_capacity(base.data.len() / 3 * 4);
        for px in base.data.chunks_exact(3) {
            rgba.extend_from_slice(px);
            rgba.push(255);
        }
        let wm = Watermarker::new(Keys::new(1234, 5678), Strength::STANDARD).unwrap();
        let marked = wm.embed_rgba(&rgba, w, h, b"crop-test-42").unwrap();
        let marked = Rgb8::from_vec(
            w,
            h,
            marked
                .chunks_exact(4)
                .flat_map(|p| p[..3].iter().copied())
                .collect(),
        )
        .unwrap();

        // Crop (70, 40, 500, 400), shrunk to 60 % or enlarged to 125 %.
        for (aw, ah) in [(300, 240), (625, 500)] {
            let attacked = marked.crop(70, 40, 500, 400, [0; 3]).resize_area(aw, ah);
            let (est, restored) = estimate_and_restore(&marked, &attacked, 0.5, 2.0);
            check_estimate(&est, 70, 40, 500, 400, "watermarked");
            let report = wm.extract_rgb(&restored.data, w, h).unwrap();
            assert_eq!(report.payload, b"crop-test-42");
        }
    }

    #[test]
    #[ignore = "timing benchmark; run with `--ignored --nocapture`"]
    fn bench_640x480_at_0_6() {
        let original = textured(W, H).to_gray();
        let attacked = original.crop(70, 40, 500, 400, [0]).resize_area(300, 240);
        // Warm up, then take the best of a few runs.
        let _ = estimate_crop(&original, &attacked, 0.5, 2.0);
        let mut best = f64::MAX;
        for _ in 0..5 {
            let t = std::time::Instant::now();
            let est = estimate_crop(&original, &attacked, 0.5, 2.0);
            best = best.min(t.elapsed().as_secs_f64());
            check_estimate(&est, 70, 40, 500, 400, "bench");
        }
        eprintln!("640x480 + 0.6x: best {best:.3} s over 5 runs");
    }
}
