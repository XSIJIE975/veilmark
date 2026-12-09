# 0004 — Screen watermark: a tile one to two levels deep, carrying an id

- **Status**: accepted; decision 3 superseded by [ADR-0005](0005-screen-reader-in-wasm.md)
- **Date**: 2026-12-04
- **Amended**: 2026-12-09 — requirement 2 and the note on visibility were
  reworded; the measurements are unchanged.

## Context

The image watermark (ADR-0001) marks a *file*. A **screenshot** is different:
it is the whole page or a region of it, saved as an image that may later be
cropped, downscaled and JPEG-compressed. Three requirements come with it:

1. the mark must cover the entire page, so that *any* screenshot of it
   carries the id;
2. it must be hard to see, and must cost the page no frame time;
3. it must survive cropping, downscaling and JPEG compression.

The image watermark cannot do this. It is written on a fixed 4×4 grid and
needs texture to hide in; a screenshot has an unknown crop and scale, and
most of a page is flat white. A first attempt — a 256×256 tile carrying the
image watermark over a slightly darkened host (every pixel × 0.976, QIM steps
28/8) — met neither (2) nor (3): the darker host made a block-to-block ΔE2000
of 2.33 (p95 5.40), visible at a glance, and the tile could only be read from
a crop that was exactly one tile, aligned and at device scale.

The candidates for a replacement, measured in Chrome on a 1796×1112 page:

| Design | ΔE2000 | Verdict |
|---|---|---|
| QIM tile over a darkened host | 2.33 between neighbouring blocks | Visible at a glance; one aligned tile only |
| One-level chips: half of the 8-px chips one level darker | 0.20 per step | Hard to see; erased whole by JPEG q58–60 and q65–67 on white |
| One-level chips, dark chips two levels deep | 0.49 per step, on 4 % of neighbouring pixel pairs | Clearly visible |
| One-level chips + two tinted cells | 0.20 per one-level step; 0.49 on the 24 % of white pixels that lie two levels down | Hard to see by the ΔE2000 measure; survives every JPEG quality from 50 to 95 |

## Decision

1. **A second signal, the screen watermark** (`veilmark_core::screen`,
   `docs/format.md` Part II): a 256×256 CSS-pixel tile of 32×32 8-px chips,
   one luma level deep with two cells one level darker, repeated over the
   viewport by one fixed, `pointer-events: none` overlay with
   `mix-blend-mode: multiply` and the highest z-index. Multiply composes the
   tile *into* the captured pixels, and nothing is painted on the main thread
   once the tile is up.

   - 256 pilot chips carry a key-derived pattern. The reader folds a
     screenshot modulo the tile period and cross-correlates, so crop and
     scale are *found*, not assumed.
   - 768 data chips carry the coded envelope.
   - Two of the four 128-px cells — a key-chosen diagonal — have their
     background one level darker. JPEG quantises each 8×8 block's mean; at
     some qualities white and "one darker" share a quantisation step, and a
     page with one-level chips only is erased whole. "One darker" and "two
     darker" never share a step.

2. **The envelope is an id, not text**: `magic | payload (≤ 4 bytes) |
   CRC-16`, 56 information bits → 124 coded bits, six data chips per coded
   bit. The image watermark's smallest class (S8) was tried first and
   rejected — see the evidence.

3. **Reading is CLI tooling.** The period search folds hundreds of
   candidates per screenshot; shipping it would multiply the wasm for a step
   no page performs. The wasm package exports only the tile builder.

## Evidence

**Envelope size.** The 1796×1112 page captured at 1×, tile composited by
multiply, two ids, read with the period known. In brackets: the mean number
of coded bits whose hard decision was wrong.

| Damage | S8 envelope — 252 coded bits, 3.05 chips per bit | Id envelope — 124 coded bits, 6.2 chips per bit |
|---|---|---|
| JPEG q52–q75, whole page | 2/2 [0.5–3] | 2/2 [0] |
| crop 500×400, q75 | 6/6 [4.2] | 6/6 [0.3] |
| crop 500×400, q65 | 1/6 [49.7] | 2/6 [21.3] |
| downscaled to 1280 wide, q75 | 2/2 [11.0] | 2/2 [0] |
| downscaled to 1280 wide, q65 | 0/2 [45.5] | 2/2 [12.5] |
| downscaled to 1080 wide, q70 | 0/2 [42.5] | 2/2 [12.0] |
| downscaled to 1080 wide, q60 | 0/2 [74] | 0/2 [30] |
| downscaled ×0.5, q70 | 2/2 [28.5] | 2/2 [5.5] |

The reader was the same in both columns, and the keys and the Rust port were
ruled out against an independent Python decoder. With the same chips to read,
the smaller envelope buys one JPEG quality of margin on a screenshot that
was both downscaled *and* compressed, and matches the earlier prototype,
which had no CRC and 46 information bits. A CRC-16 rather than a CRC-8 was
kept on purpose: a wrong id is the one failure the reader must not have.

**Invisibility.** Chrome captures of the same page with and without the
overlay, CIEDE2000 per pixel:

| Display | Whole page, mean | Flat areas, mean | Flat areas, max | Content edges, mean |
|---|---|---|---|---|
| 1× | 0.219 | 0.215 | 0.491 | 0.221 |
| 1.5× | 0.221 | 0.215 | 0.493 | 0.226 |
| 2× | 0.222 | 0.216 | 0.538 | 0.229 |

On pure white the overlay outputs exactly 0 (25 % of the pixels), 1 (50 %)
or 2 (24 %) levels. A one-level luma step is ΔE2000 0.20 and a two-level step
0.49; two-level steps occur only where a cell border meets a chip of the
other kind — 0.2 % of neighbouring pixel pairs. The darkened host was 2.33.
The tile is grey, so on white and neutral pixels only luma changes. On
coloured pixels the three channels round independently: 0.8–4.5 % of a
region's pixels differ in one channel by one level, an exact-Lab chroma
change |ΔC*| of 0.00–0.01 at the median, 0.05–0.47 at the 99th percentile
and 0.79 at most.
Visibility thresholds are personal: a one- or two-level step may be below
one viewer's threshold and visible to another. The numbers above are what the
project can state; whether the tile is acceptable is judged by eye, on 1:1
captures of a page that uses it, by whoever integrates it.

**Robustness.** `docs/robustness.md` → *Screen watermark*. In the same
captures, every whole-page screenshot decoded from PNG down to JPEG q50 at
1×, 1.5× and 2×, as did every downscale to 1080 wide down to q70. A plain
region of 420×128 CSS px drawn on top of the page is under the overlay: it
comes out at the tile's three levels, and cropped out alone — 0.7 tile — it
decodes from PNG to q65 at 1.5× and to q60 at 2×.

## Consequences

- The screen tile carries **four bytes**, so an id must be packed
  (`packScreenId`: up to eight decimal digits, two per byte); six ASCII
  digits do not fit. Text needs the image watermark.
- It reads only on flat, light background; anything else carries nothing, and
  a page that is mostly dark reports `not detected`.
- A crop of about one tile (300×240 CSS px) decodes at q75 nearly always on
  1.5× and 2× displays and three times in four on 1×; smaller strips and
  stronger JPEG only on 2×. On a 1× display an 8-px chip is exactly one JPEG
  block, so a region screenshot compressed to q65 decodes 9 times out of 16;
  chips are 12 device pixels at 1.5×, where the same crops decoded 16 out of
  16.
- Reading a resized screenshot searches for the tile period: ≈ 9 s per image
  in the CLI, against 0.2–1 s when the period is a device pixel ratio.
- The tile is built in the page, so the keys sit in the page's script and
  anyone who reads them can render a tile for any id — as with the image
  watermark (`docs/security-model.md`).
- The overlay is an element of the page, so anyone who can edit the page can
  remove it. No script-only scheme can prevent that.
