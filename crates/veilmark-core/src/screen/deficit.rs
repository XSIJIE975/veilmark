//! Flat-background deficit map: the screen reader's front end.
//!
//! The tile is one to two luma levels deep, so it is only readable on flat,
//! light background — exactly where a screenshot carries no content of its
//! own. Text, icons and borders are removed with a morphological range gate;
//! on what is left, every pixel is compared with the weighted mean of its
//! 33×33 neighbourhood. A dark chip reads as a deficit of about one level,
//! a bright chip inside a dark pattern as a surplus, and real content as a
//! difference far too large to be a chip — those are dropped.

use std::collections::VecDeque;

/// Half-width of the morphological range window (`17×17` px).
const RANGE_RADIUS: usize = 8;
/// Largest luma range inside the window that still counts as flat.
const RANGE_LIMIT: f32 = 8.0;
/// Largest blue range inside the window that still counts as flat.
const BLUE_RANGE_LIMIT: f32 = 10.0;
/// Luma below this is never read.
const LUMA_FLOOR: f32 = 120.0;
/// Luma span over which a pixel's weight ramps from 0 to 1.
const LUMA_SPAN: f32 = 100.0;
/// Half-width of the local-mean window (`33×33` px).
const MEAN_RADIUS: usize = 16;
/// A pixel needs at least this much weighted neighbourhood to be read.
const MIN_NEIGHBOUR_WEIGHT: f32 = 100.0;
/// Larger differences are content, not a chip.
const MAX_DEFICIT: f32 = 3.0;

/// What the reader folds. `deficit[i]` is pixel `i`'s luma deficit against
/// its flat neighbourhood, in levels (0 wherever the weight is 0);
/// `weight[i]` says how much of it to believe.
pub(super) struct Deficit {
    pub(super) deficit: Vec<f32>,
    pub(super) weight: Vec<f32>,
}

/// Measures the deficit map of an RGB8 (`stride == 3`) or RGBA8
/// (`stride == 4`) buffer of `w × h` pixels.
pub(super) fn deficit_map(buf: &[u8], w: usize, h: usize, stride: usize) -> Deficit {
    let n = w * h;
    let mut luma = vec![0f32; n];
    for (p, px) in luma.iter_mut().zip(buf.chunks_exact(stride)) {
        *p = 0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]);
    }
    let luma_row = |y: usize, out: &mut [f32]| out.copy_from_slice(&luma[y * w..y * w + w]);
    let blue_row = |y: usize, out: &mut [f32]| {
        for (x, v) in out.iter_mut().enumerate() {
            *v = f32::from(buf[(y * w + x) * stride + 2]);
        }
    };
    let luma_range = range_map(w, h, RANGE_RADIUS, &luma_row);
    let blue_range = range_map(w, h, RANGE_RADIUS, &blue_row);

    let mut weight = vec![0f32; n];
    for i in 0..n {
        let l = luma[i];
        if luma_range[i] < RANGE_LIMIT && blue_range[i] < BLUE_RANGE_LIMIT && l > LUMA_FLOOR {
            weight[i] = ((l - LUMA_FLOOR) / LUMA_SPAN).clamp(0.0, 1.0);
        }
    }
    drop((luma_range, blue_range));

    let weight_row = |y: usize, out: &mut [f32]| out.copy_from_slice(&weight[y * w..y * w + w]);
    let neighbour = box_sum(w, h, MEAN_RADIUS, &weight_row);
    let weighted_row = |y: usize, out: &mut [f32]| {
        let (l, wt) = (&luma[y * w..y * w + w], &weight[y * w..y * w + w]);
        for (o, (l, wt)) in out.iter_mut().zip(l.iter().zip(wt)) {
            *o = l * wt;
        }
    };
    let local = box_sum(w, h, MEAN_RADIUS, &weighted_row);

    // The luma plane is spent: it becomes the deficit.
    for i in 0..n {
        if weight[i] > 0.0 && neighbour[i] > MIN_NEIGHBOUR_WEIGHT {
            let diff = local[i] / neighbour[i].max(1e-6) - luma[i];
            if diff.abs() < MAX_DEFICIT {
                luma[i] = diff;
                continue;
            }
        }
        weight[i] = 0.0;
        luma[i] = 0.0;
    }
    Deficit {
        deficit: luma,
        weight,
    }
}

/// `max − min` over the `(2·radius + 1)²` window around every pixel.
/// Samples outside the image do not take part, so borders see fewer pixels.
fn range_map(w: usize, h: usize, radius: usize, row: &impl Fn(usize, &mut [f32])) -> Vec<f32> {
    let span = 2 * radius + 1;
    let mut lows = vec![vec![0f32; w]; span];
    let mut highs = vec![vec![0f32; w]; span];
    let (mut src, mut maxima) = (vec![0f32; w], vec![0f32; w]);
    let mut out = vec![0f32; w * h];
    let mut filled = 0usize;
    for y in 0..h {
        let need = (y + radius + 1).min(h);
        while filled < need {
            row(filled, &mut src);
            let slot = filled % span;
            line_range(&src, radius, &mut lows[slot], &mut highs[slot]);
            filled += 1;
        }
        let first = y.saturating_sub(radius);
        let out_row = &mut out[y * w..y * w + w];
        out_row.copy_from_slice(&lows[first % span]);
        maxima.copy_from_slice(&highs[first % span]);
        for k in 1..filled - first {
            let slot = (first + k) % span;
            for x in 0..w {
                out_row[x] = out_row[x].min(lows[slot][x]);
                maxima[x] = maxima[x].max(highs[slot][x]);
            }
        }
        for (o, &m) in out_row.iter_mut().zip(&maxima) {
            *o = m - *o;
        }
    }
    out
}

/// Running (`min`, `max`) over the centred window of `2·radius + 1`
/// samples, by monotone deques. Samples outside the line are ignored.
fn line_range(src: &[f32], radius: usize, low: &mut [f32], high: &mut [f32]) {
    let n = src.len();
    let (mut min_at, mut max_at) = (VecDeque::new(), VecDeque::new());
    for end in 0..n {
        while min_at.back().is_some_and(|&i| src[i] >= src[end]) {
            min_at.pop_back();
        }
        while max_at.back().is_some_and(|&i| src[i] <= src[end]) {
            max_at.pop_back();
        }
        min_at.push_back(end);
        max_at.push_back(end);
        if end >= radius {
            emit_range(
                src,
                radius,
                end - radius,
                &mut min_at,
                &mut max_at,
                low,
                high,
            );
        }
    }
    for p in n.saturating_sub(radius)..n {
        emit_range(src, radius, p, &mut min_at, &mut max_at, low, high);
    }
}

fn emit_range(
    src: &[f32],
    radius: usize,
    p: usize,
    min_at: &mut VecDeque<usize>,
    max_at: &mut VecDeque<usize>,
    low: &mut [f32],
    high: &mut [f32],
) {
    let left = p.saturating_sub(radius);
    while min_at.front().is_some_and(|&i| i < left) {
        min_at.pop_front();
    }
    while max_at.front().is_some_and(|&i| i < left) {
        max_at.pop_front();
    }
    low[p] = src[*min_at.front().unwrap()];
    high[p] = src[*max_at.front().unwrap()];
}

/// Sum over the `(2·radius + 1)²` window around every pixel, with zeros
/// beyond the image border (a normalised convolution: a pixel near text is
/// averaged over the few flat neighbours it has, not pulled toward zero).
fn box_sum(w: usize, h: usize, radius: usize, row: &impl Fn(usize, &mut [f32])) -> Vec<f32> {
    let span = 2 * radius + 1;
    let mut lines = vec![vec![0f32; w]; span];
    let mut src = vec![0f32; w];
    let mut out = vec![0f32; w * h];
    let mut filled = 0usize;
    for y in 0..h {
        let need = (y + radius + 1).min(h);
        while filled < need {
            row(filled, &mut src);
            line_sum(&src, radius, &mut lines[filled % span]);
            filled += 1;
        }
        let first = y.saturating_sub(radius);
        let out_row = &mut out[y * w..y * w + w];
        out_row.fill(0.0);
        for k in 0..filled - first {
            let line = &lines[(first + k) % span];
            for (o, &v) in out_row.iter_mut().zip(line) {
                *o += v;
            }
        }
    }
    out
}

/// Centred window sum along one line, zero beyond its ends, by running sum.
fn line_sum(src: &[f32], radius: usize, out: &mut [f32]) {
    let n = src.len();
    // `acc` holds the window of position `x` when `out[x]` is written.
    let mut acc: f64 = src[..radius.min(n)].iter().map(|v| f64::from(*v)).sum();
    for x in 0..n {
        if x + radius < n {
            acc += f64::from(src[x + radius]);
        }
        out[x] = acc as f32;
        if x >= radius {
            acc -= f64::from(src[x - radius]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive(src: &[f32], w: usize, h: usize, radius: usize, sum: bool) -> Vec<f32> {
        let mut out = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut values = Vec::new();
                for j in y.saturating_sub(radius)..=(y + radius).min(h - 1) {
                    for i in x.saturating_sub(radius)..=(x + radius).min(w - 1) {
                        values.push(src[j * w + i]);
                    }
                }
                if sum {
                    out[y * w + x] = values.iter().sum();
                } else {
                    out[y * w + x] = values.iter().copied().fold(f32::MIN, f32::max)
                        - values.iter().copied().fold(f32::MAX, f32::min);
                }
            }
        }
        out
    }

    fn lcg(seed: &mut u64) -> f32 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) % 256) as f32
    }

    #[test]
    fn window_operators_match_their_definitions() {
        let mut seed = 3u64;
        for (w, h) in [(1usize, 7usize), (5, 1), (9, 6), (40, 33)] {
            let src: Vec<f32> = (0..w * h).map(|_| lcg(&mut seed)).collect();
            let row = |y: usize, out: &mut [f32]| out.copy_from_slice(&src[y * w..y * w + w]);
            for radius in [0usize, 1, 4] {
                let got = range_map(w, h, radius, &row);
                let want = naive(&src, w, h, radius, false);
                assert_eq!(got, want, "range {w}x{h} r={radius}");
                let got = box_sum(w, h, radius, &row);
                let want = naive(&src, w, h, radius, true);
                for (g, want) in got.iter().zip(&want) {
                    assert!(
                        (g - want).abs() < 1e-4,
                        "sum {w}x{h} r={radius}: {g} vs {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn flat_white_reads_every_dark_pixel_as_a_one_level_deficit() {
        // 64×64: white, with a 8×8 dark chip at (24..32, 24..32).
        let (w, h) = (64usize, 64usize);
        let mut buf = vec![255u8; w * h * 3];
        for y in 24..32 {
            for x in 24..32 {
                buf[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(254);
            }
        }
        let d = deficit_map(&buf, w, h, 3);
        // Every 33×33 neighbourhood around the chip holds its 64 dark pixels, so the
        // local mean is 255 − 64/1089: dark pixels read +0.941, bright ones −0.059.
        let at = |x: usize, y: usize| (d.deficit[y * w + x], d.weight[y * w + x]);
        assert!(
            (at(28, 28).0 - (1.0 - 64.0 / 1089.0)).abs() < 1e-4,
            "{:?}",
            at(28, 28)
        );
        assert!(
            (at(40, 28).0 + 64.0 / 1089.0).abs() < 1e-4,
            "{:?}",
            at(40, 28)
        );
        assert_eq!(at(28, 28).1, 1.0);
        assert_eq!(at(0, 0).1, 1.0);
    }

    #[test]
    fn a_flat_island_needs_enough_flat_neighbours() {
        // Dark background (below the luma floor) with a white patch centred on
        // (32, 32): only the patch is flat and light. The range gate strips the
        // outer 8 px of the patch, and a centre needs more than 100 px of the
        // rest inside its 33×33 neighbourhood — a 32-px patch qualifies, an
        // 8-px patch has nothing left.
        for (side, read) in [(8usize, false), (32, true)] {
            let (w, h) = (64usize, 64usize);
            let mut buf = vec![40u8; w * h * 3];
            for y in 32 - side / 2..32 - side / 2 + side {
                for x in 32 - side / 2..32 - side / 2 + side {
                    buf[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(255);
                }
            }
            let d = deficit_map(&buf, w, h, 3);
            assert_eq!(d.weight[32 * w + 32] > 0.0, read, "patch {side}");
            assert_eq!(d.weight[10 * w + 10], 0.0, "patch {side}");
        }
    }

    #[test]
    fn text_borders_and_dark_areas_are_masked_out() {
        let (w, h) = (96usize, 96usize);
        let mut buf = vec![255u8; w * h * 3];
        // a black "border" line at x = 20, a text-like speckle at (60..70, 40..50), a dark band at the bottom
        for y in 0..h {
            buf[(y * w + 20) * 3..(y * w + 20) * 3 + 3].fill(30);
        }
        let mut seed = 5u64;
        for y in 40..50 {
            for x in 60..70 {
                let v = if lcg(&mut seed) < 128.0 { 0 } else { 255 };
                buf[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(v);
            }
        }
        for y in 80..h {
            for x in 0..w {
                buf[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(40);
            }
        }
        let d = deficit_map(&buf, w, h, 3);
        let is_read = |x: usize, y: usize| d.weight[y * w + x] > 0.0;
        assert!(is_read(48, 20));
        // the border masks ±8 px around itself; the speckle its 17×17 halo
        assert!(!is_read(14, 40) && !is_read(27, 40));
        assert!(!is_read(65, 45) && !is_read(65, 56) && is_read(65, 65));
        assert!(!is_read(48, 88));
        // A grey of 100 is below the luma floor; 170 reads with weight 0.5.
        let mut grey = vec![170u8; 64 * 64 * 3];
        grey[..3].fill(100);
        let d = deficit_map(&grey, 64, 64, 3);
        assert!((d.weight[32 * 64 + 32] - 0.5).abs() < 1e-6);
    }
}
