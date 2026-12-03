//! Zero-mean normalised cross-correlation (OpenCV's `TM_CCOEFF_NORMED`) of a
//! template against a window of positions, with the window mean and variance
//! read from integral images of `I` and `I²`.
//!
//! For a template `T` (zero-mean, sum of squares `ss_T`) and an image window
//! `W` with `n` pixels, the score is
//! `Σ(W − W̄)(T) / sqrt(Σ(W − W̄)² · ss_T)`, which equals the familiar
//! `Σ(W − W̄)(T − T̄) / (n·σ_W·σ_T)`. Because `Σ T = 0` the numerator is the
//! plain dot product `Σ W·T`; `Σ W` and `Σ W²` come from the integral images
//! in O(1). Windows (or templates) with a variance below [`FLAT_VARIANCE`]
//! carry no texture and score 0.

use veilmark_core::image::Gray8;

/// Intensity variance below which a window or template counts as flat.
pub(crate) const FLAT_VARIANCE: f64 = 1e-4;

/// One search level: the image as `f64` plus integral images of `I` and `I²`.
pub(crate) struct Level {
    /// Width in pixels.
    pub w: usize,
    /// Height in pixels.
    pub h: usize,
    /// Pixel values, row-major.
    px: Vec<f64>,
    /// Integral image of `I`, `(w + 1) × (h + 1)`.
    ii: Vec<f64>,
    /// Integral image of `I²`, `(w + 1) × (h + 1)`.
    ii2: Vec<f64>,
}

impl Level {
    /// Converts `img` and builds its integral images.
    pub(crate) fn from_image(img: &Gray8) -> Self {
        let (w, h) = (img.w as usize, img.h as usize);
        let stride = w + 1;
        let mut px = Vec::with_capacity(w * h);
        let mut ii = vec![0.0; stride * (h + 1)];
        let mut ii2 = vec![0.0; stride * (h + 1)];
        for y in 0..h {
            let (mut row_sum, mut row_sq) = (0.0, 0.0);
            for x in 0..w {
                let v = f64::from(img.data[y * w + x]);
                px.push(v);
                row_sum += v;
                row_sq += v * v;
                ii[(y + 1) * stride + x + 1] = ii[y * stride + x + 1] + row_sum;
                ii2[(y + 1) * stride + x + 1] = ii2[y * stride + x + 1] + row_sq;
            }
        }
        Self { w, h, px, ii, ii2 }
    }

    /// Sums of `I` and `I²` over the `tw × th` window whose top-left corner
    /// is `(x, y)`.
    fn window_sums(&self, x: usize, y: usize, tw: usize, th: usize) -> (f64, f64) {
        let s = self.w + 1;
        let (x2, top, bot) = (x + tw, y * s, (y + th) * s);
        (
            self.ii[bot + x2] - self.ii[bot + x] - self.ii[top + x2] + self.ii[top + x],
            self.ii2[bot + x2] - self.ii2[bot + x] - self.ii2[top + x2] + self.ii2[top + x],
        )
    }
}

/// A resampled, zero-mean template.
pub(crate) struct Template {
    /// Width in pixels.
    pub w: usize,
    /// Height in pixels.
    pub h: usize,
    /// Zero-mean pixel values, row-major.
    zm: Vec<f64>,
    /// Sum of squares `Σ zm²` (= `n·σ_T²`).
    ss: f64,
}

impl Template {
    /// Resamples `attacked` to `tw × th` (area when shrinking, bilinear when
    /// growing) and subtracts its mean.
    pub(crate) fn build(attacked: &Gray8, tw: u32, th: u32) -> Self {
        let img = attacked.resize(tw, th);
        let n = (tw as usize * th as usize) as f64;
        let mean = img.data.iter().map(|&p| f64::from(p)).sum::<f64>() / n;
        let zm: Vec<f64> = img.data.iter().map(|&p| f64::from(p) - mean).collect();
        let ss = zm.iter().map(|z| z * z).sum::<f64>();
        Self {
            w: tw as usize,
            h: th as usize,
            zm,
            ss,
        }
    }

    fn is_flat(&self) -> bool {
        self.ss <= (self.w * self.h) as f64 * FLAT_VARIANCE
    }
}

/// Inclusive window of top-left positions to evaluate.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PosWindow {
    cx: i64,
    cy: i64,
    radius: i64,
}

impl PosWindow {
    /// Every valid position of the level.
    pub(crate) const FULL: Self = Self {
        cx: 0,
        cy: 0,
        radius: i64::MAX / 4,
    };

    /// The `radius`-pixel square around `(cx, cy)`.
    pub(crate) fn around(cx: i64, cy: i64, radius: i64) -> Self {
        Self { cx, cy, radius }
    }

    fn range(c: i64, radius: i64, max: usize) -> (usize, usize) {
        let max = max as i64;
        let lo = (c - radius).max(0).min(max);
        let hi = (c + radius).max(0).min(max);
        (lo as usize, hi as usize)
    }

    /// The `x` range, clamped to `0..=max`.
    pub(crate) fn x_range(&self, max: usize) -> (usize, usize) {
        Self::range(self.cx, self.radius, max)
    }

    /// The `y` range, clamped to `0..=max`.
    pub(crate) fn y_range(&self, max: usize) -> (usize, usize) {
        Self::range(self.cy, self.radius, max)
    }
}

/// Best placement of one template inside one level.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Match {
    /// Left edge, level pixels.
    pub x: usize,
    /// Top edge, level pixels.
    pub y: usize,
    /// Template width, level pixels.
    pub w: u32,
    /// Template height, level pixels.
    pub h: u32,
    /// Scale the template was resampled with.
    pub scale: f64,
    /// NCC of the placement.
    pub score: f64,
}

impl Match {
    /// Sentinel that any real match beats.
    pub(crate) const NONE: Self = Self {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
        scale: 0.0,
        score: f64::NEG_INFINITY,
    };
}

/// Template size for scale `s`: `(round(aw·s), round(ah·s))`, at least 1 px
/// and never larger than `(max_w, max_h)` (both ≥ 1).
pub(crate) fn template_dims(aw: u32, ah: u32, max_w: u32, max_h: u32, s: f64) -> (u32, u32) {
    let tw = (f64::from(aw) * s)
        .round_ties_even()
        .clamp(1.0, f64::from(max_w));
    let th = (f64::from(ah) * s)
        .round_ties_even()
        .clamp(1.0, f64::from(max_h));
    (tw as u32, th as u32)
}

/// Best NCC placement of `attacked` resampled at `s` within `win`.
pub(crate) fn best_at_scale(level: &Level, attacked: &Gray8, s: f64, win: PosWindow) -> Match {
    let (tw, th) = template_dims(attacked.w, attacked.h, level.w as u32, level.h as u32, s);
    best_with_size(level, attacked, tw, th, s, win)
}

/// Best NCC placement of `attacked` resampled to exactly `tw × th` within
/// `win`; `s` is the scale recorded in the result.
pub(crate) fn best_with_size(
    level: &Level,
    attacked: &Gray8,
    tw: u32,
    th: u32,
    s: f64,
    win: PosWindow,
) -> Match {
    let tmpl = Template::build(attacked, tw, th);
    let (x_lo, x_hi) = win.x_range(level.w - tmpl.w);
    let (y_lo, y_hi) = win.y_range(level.h - tmpl.h);
    let (x, y, score) = scan(level, &tmpl, x_lo, x_hi, y_lo, y_hi);
    Match {
        x,
        y,
        w: tw,
        h: th,
        scale: s,
        score,
    }
}

/// Best placement over `scales` (any of which may repeat).
pub(crate) fn best_over_scales(
    level: &Level,
    attacked: &Gray8,
    scales: &[f64],
    win: PosWindow,
) -> Match {
    let mut best = Match::NONE;
    for &s in scales {
        let m = best_at_scale(level, attacked, s, win);
        if m.score > best.score {
            best = m;
        }
    }
    best
}

/// Zero-mean NCC of `tmpl` at every position `x ∈ [x_lo, x_hi]`,
/// `y ∈ [y_lo, y_hi]` (inclusive, already clamped to valid positions).
/// Returns the best `(x, y, score)`; flat windows score 0, flat templates
/// score 0 everywhere.
pub(crate) fn scan(
    level: &Level,
    tmpl: &Template,
    x_lo: usize,
    x_hi: usize,
    y_lo: usize,
    y_hi: usize,
) -> (usize, usize, f64) {
    if tmpl.is_flat() {
        return (x_lo, y_lo, 0.0);
    }
    let (tw, th) = (tmpl.w, tmpl.h);
    let nx = x_hi - x_lo + 1;
    let n = (tw * th) as f64;
    let flat_ss = n * FLAT_VARIANCE;
    // Accumulators for one row of positions: acc[x] = Σ I(x + i, y + j)·T(i, j).
    let mut acc = vec![0.0; nx];
    let mut best = (x_lo, y_lo, f64::NEG_INFINITY);
    for py in y_lo..=y_hi {
        acc.iter_mut().for_each(|a| *a = 0.0);
        for j in 0..th {
            let start = (py + j) * level.w + x_lo;
            let row = &level.px[start..start + tw + nx - 1];
            let trow = &tmpl.zm[j * tw..(j + 1) * tw];
            for (src, &t) in row.windows(nx).zip(trow) {
                for (a, &s) in acc.iter_mut().zip(src) {
                    *a += s * t;
                }
            }
        }
        for (xi, &num) in acc.iter().enumerate() {
            let x = x_lo + xi;
            let (s1, s2) = level.window_sums(x, py, tw, th);
            let ss_w = s2 - s1 * s1 / n;
            let score = if ss_w <= flat_ss {
                0.0
            } else {
                (num / (ss_w * tmpl.ss).sqrt()).clamp(-1.0, 1.0)
            };
            if score > best.2 {
                best = (x, py, score);
            }
        }
    }
    best
}
