# Format specification — VeilMark v2

This document defines the embedded signal precisely enough to write an
independent decoder. Field order and numeric conventions are normative.

Two signals share the keys and the code. **Part I** (§1–7) is the image
watermark, written into a picture's own pixels. **Part II** (§8–11) is the
screen watermark, the tile a web page repeats over its whole viewport so
that every screenshot of the page carries an id.

## 1. Keys and parameters

| Name | Type | Role |
|---|---|---|
| `block_seed` | u32 | Seeds the per-block parameter stream (§5) |
| `payload_seed` | u32 | Seeds the coded-bit permutation (§6) |
| `d1`, `d2` | f64 | QIM steps for `s0`, `s1` (`0 < d2 ≤ d1`); presets light 28/16, standard 36/20, strong 48/28 |
| payload | bytes | 1..=256 |

The format version is 2 (`VERSION` in the envelope). The decoder also
accepts version 1 images (written before the neutral-content format).

## 2. Image geometry

- Input RGBA8 or RGB8, width `w`, height `h`, `w·h ≤ 2²⁶`.
- Pad to even dimensions `W ≥ w`, `H ≥ h` by replicating the last column /
  row (`W = w + (w mod 2)`, same for `H`). **All geometry below uses `W`, `H`**,
  not the original `w`, `h`.
- One-level orthonormal Haar DWT on each of Y, U, V (BT.601):
  `Y = 0.299R + 0.587G + 0.114B`, `U = −0.147R − 0.289G + 0.436B + 127.5`,
  `V = 0.615R − 0.515G − 0.100B + 127.5`.
- LL sub-band is `W/2 × H/2`; split into 4×4 blocks, row-major, discarding a
  right/bottom remainder < 4. `block_num = ⌊W/8⌋ · ⌊H/8⌋`.

  Consequence: `block_num` is computed from the padded size, so a 1023×1023
  input pads to 1024×1024 and yields 16 384 blocks, not `⌊1023/8⌋² = 16 129`.
- Chroma gate: for each 4×4 LL block, `energy = max(|U_LL − 255|, |V_LL − 255|)`
  over its 16 samples of both chroma planes (a neutral block has U = V =
  127.5, so its LL samples are all 255 and its energy is 0). A block with
  `energy > 12` is coloured; a block with `energy ≤ 12` is neutral.

## 3. Per-block transform

1. Orthonormal 4×4 DCT-II (`C[u][x] = α(u) cos((2x+1)uπ/8)`, `α(0)=½`,
   `α(u>0)=√½`), computed in f64.
2. Flatten row-major; permute with the block's `shuffle` (§5): `a[j] = dct[shuffle[j]]`.
3. SVD of the 4×4 matrix `A`; take the two largest singular values `s0 ≥ s1 ≥ 0`
   with singular vectors `u0, v0, u1, v1`.

## 4. Dithered QIM

Each block has dither offsets `δ0 ∈ [0, d1)`, `δ1 ∈ [0, d2)` (§5).

**Embed** (`bit ∈ {0,1}`), for each of `(s, d, δ)` = `(s0, d1, δ0)`, `(s1, d2, δ1)`:

```
k     = ⌊(s − δ) / d⌋
base  = δ + d · (k + 0.25 + 0.5·bit)
s'    = the value among {base − d, base, base + d} nearest to s
        that satisfies 0 ≤ s' ≤ cap          (cap: see below)
        (fallback: nearest of {base, base + d} if none qualifies, then +d until ≥ 0)
```

`cap` is `None` unless the block's mean luma `dct[0]/8 > 236`, in which case
`cap = s0 + (255 − luma) · 8`. Blocks with luma `< 4` use the *lowest*
non-negative lattice point instead of the nearest. Both rules exist to keep
the phase readable after 8-bit clipping on near-white and near-black blocks.
They are deterministic functions of the block, so the decoder need not know
them.

The Y plane is embedded in every block. U and V are embedded only in
coloured blocks (`energy > 12`, §2); a neutral block's U and V are left
untouched. Version 1 images embedded U and V in every block.

Reconstruct `A' = A + (s0' − s0)·u0 v0ᵀ + (s1' − s1)·u1 v1ᵀ`, invert the
permutation, inverse DCT, write the block back.

**Extract** — same DCT/permutation/SVD (values only), then

```
r   = ((s − δ) mod d) / d            ∈ [0, 1)
m   = dist(r, 0.25) − dist(r, 0.75)  ∈ [−0.5, 0.5]   (circular distance)
soft(block) = 0.75·m(s0) + 0.25·m(s1)
```

For each block, compute the chroma energy of the received U/V LL block
(§2). If `energy > 12`, average the soft values of the three planes;
otherwise use the luma plane's soft value alone. A greyscale image has
neutral blocks throughout, so it is read from Y only.

After a failed verified read on a mostly neutral image (at least half the
blocks neutral), a reference decoder may retry with the luma plane scaled by
inverse brightness factors in `[0.5, 2.0]` (0.4 % steps, top score
candidates decoded). Every candidate still passes the CRC gate; this is a
decoder convenience, not part of the embedded signal.

## 5. Block parameter stream

`rng = MT19937(block_seed)` (legacy `RandomState` seeding:
`state[0]=seed`, `state[i] = 1812433253·(state[i−1] ^ state[i−1]>>30) + i`).
For block `i = 0 .. block_num−1`, in order:

1. `shuffle[i]` = permutation of 0..16 obtained by `argsort` of 16 successive
   `rng.double()` values (53-bit, `(a·2²⁶ + b)/2⁵³` with `a = next_u32()>>5`,
   `b = next_u32()>>6`), ties broken by index.
2. `u0 = rng.double()`, `u1 = rng.double()`; `δ0 = u0·d1`, `δ1 = u1·d2`.

The two doubles in step 2 are always drawn, so the stream does not depend on
whether dithering is applied (used by the A/B measurement mode).

## 6. Payload envelope and coding

```
envelope = magic(0x564D, 16b) | version(2, 8b) | len(16b) | payload(len bytes)
           | zero padding to class size | CRC-16/CCITT-FALSE of all preceding bytes (16b)
```

Classes by payload bytes: 8, 16, 32, 64, 128, 256. `info_bits = 40 + 8·class + 16`.
The smallest class with `class ≥ len` is used.

Convolutional code: rate ½, K = 7, generators 0o133 / 0o171, six zero tail
bits, output pair `(g0, g1)` per step. Register convention (normative — with
0o133 / 0o171 alone the code is ambiguous, two readings differ on most bits):

```
reg = 0                                  (6 bits, newest input in bit 0)
for each info bit u:
    w   = ((reg << 1) | u) & 0x7f        (7 bits: newest in bit 0)
    out = (parity(w & 0o133), parity(w & 0o171))
    reg = w & 0x3f
```

`coded_bits = 2 · (info_bits + 6)`.

Permutation: `perm = MT19937(payload_seed).shuffle(0..coded_bits)` (Fisher–Yates
from the top, `j = rng.interval_inclusive(i)`, inclusive end).
The bit *transmitted at position* `k` is coded bit `perm[k]`:

```
bits[k] = coded[perm[k]]
block b carries bits[b mod coded_bits]     (Y every block; U/V coloured blocks; all repeats)
```

(Decoding inverts this: `metrics[perm[k]] = observed[k]`.)

**Decoding.** For each class that fits, average the soft values of all
repeats per coded bit (scaled to [−1, 1]), undo the permutation, run
soft-decision Viterbi (maximise Σ `±m`), parse the envelope; the first class
whose magic, version, length and CRC validate wins. `confidence` is the mean
`|soft|` of that class; `ber_estimate` is the fraction of coded bits whose
hard decision disagrees with the re-encoded payload.

## 7. Visual footprint

With the standard strength the mean absolute pixel change on a
document-like page is ≈ 1.3 / 255 (PSNR ≈ 43 dB). The cap rule (§4) and the
chroma gate (§2) keep near-white and neutral blocks from clipping or
tinting, but the lattice is still visible where there is no texture to hide
it: measured on synthetic fills, the largest per-pixel change is ≈ 9 levels
on pure white (255), ≈ 6 on a 240 fill, and ≤ 15 on a document-like page.
Expect a faint 8-px lattice on large flat backgrounds; add texture or lower
the strength if that matters.

---

# Part II — The screen watermark

The image watermark needs a fixed pixel grid and some texture to hide in. A
screenshot of a page has neither: its crop and scale are unknown, and a
flat area has no texture. The screen watermark is a second signal for that
case: the web page repeats one tile over its whole viewport, and the reader
finds the tile again in a screenshot of any crop and scale.
§8–10 are normative; §11 describes the reference reader.

## 8. The tile

A tile is 256×256 px, opaque and grey: 32×32 square chips of 8×8 px, chip
`cy·32 + cx` at chip column `cx`, row `cy`. Every pixel is
`255 − dark − tinted` in all three channels (alpha 255), which gives three
levels — 255, 254 and 253:

| | Where | Meaning |
|---|---|---|
| `dark` | one bit per chip (§10) | a dark chip is one level darker than its cell's background |
| `tinted` | one bit per 128×128 px cell | the two cells of one diagonal have their background one level darker |

- **256 pilot chips** (25 %) carry a key-derived pattern. The reader
  cross-correlates it with a screenshot to find the tile grid.
- **768 data chips** repeat the 124 coded bits of the screen envelope (§9):
  data chip *k* carries coded bit `perm[k mod 124]`. Every coded bit is
  repeated by six data chips, the first 24 by seven.

The tinted cells close a hole of the one-level design. JPEG quantises each
8×8 block's mean, and at some qualities (58–60, 65–67 on libjpeg's table)
white and "one darker" fall on the same step — a page with only one-level
chips is erased whole. "One darker" and "two darker" never share a step, so
the signal survives every quality in the measured range, 50–95.

The tile reaches the captured pixels through a CSS overlay:

```css
.overlay {
  position: fixed; inset: 0; pointer-events: none; mix-blend-mode: multiply;
  background: url(tile.png) repeat; background-size: 256px 256px;
  image-rendering: pixelated;
}
```

`mix-blend-mode: multiply` composes `page × tile / 255` **into** the pixels,
so a screenshot holds the page darkened by 0, 1 or 2 levels on a repeating
256-CSS-pixel grid: nearest-neighbour scaled to the device pixel ratio and
anchored at the viewport's top-left corner. A translucent overlay would only
*cover* the page, and the compositor would drop it from the capture. The tile
must stay lossless (PNG); JPEG would blur its one-level steps.

## 9. Screen envelope

```
envelope = magic(0x56, 8b) | payload (1..=4 bytes, then zero bytes up to 4)
           | CRC-16/CCITT-FALSE of the 5 bytes before it (16b)
```

56 bits, MSB-first, through the convolutional code of §6 (same register
convention, six zero tail bits): 124 coded bits. There is no version or
length field. The magic byte is the format tag — an incompatible future
format takes another value — and the payload is always four bytes: a shorter
id is followed by zero bytes, which the reader returns with it.

The envelope is deliberately much smaller than an image watermark's. A tile
repeats about thirty times over a page, and each coded bit costs six data
chips, so every bit that stays out of the envelope puts more signal behind
the ones that remain (ADR-0004 has the measurement).

A payload is an id, not text. Four bytes hold a 32-bit number, or eight
decimal digits packed two per byte — `'123456'` → `00 12 34 56`, which is
what `packScreenId` does. Six ASCII digits do not fit.

## 10. Key-derived layout

```
rng = MT19937(block_seed)
order      = rng.shuffle(0..1024)          (Fisher–Yates from the top, as in §6)
pilot      = order[0..256]                 (chip indices)
pilot_dark = [rng.double() < 0.5] × 1024   (one draw per chip, in chip order)
inverted   = [rng.double() < 0.5] × 1024

rng = MT19937(payload_seed)
diagonal   = rng.interval_inclusive(1)     (0 or 1)
perm       = rng.shuffle(0..124)
```

- A pilot chip `c` is dark iff `pilot_dark[c]`.
- `order[256 + k]` is data chip *k*. It is dark iff
  `(coded[perm[k mod 124]] == 1) != inverted[order[256 + k]]`.
- The 128-px cells are numbered in reading order: top-left 0, top-right 1,
  bottom-left 2, bottom-right 3. Cells `diagonal` and `3 − diagonal` are
  tinted.

One layout serves every payload: the seeds fix which chips are pilots, the
pilot pattern, the inversions, the tinted diagonal and the bit permutation;
only the coded bits change with the payload.

## 11. The reference reader (informative)

`veilmark screen-extract` and `ScreenReader` read a screenshot without
knowing its crop or scale. Any decoder that validates the envelope is
equivalent; this is what the reference one does. The same `ScreenReader` is
behind the wasm exports `screenProbeRgba` / `screenExtractRgba` (0.3.0).

1. **Deficit map.** Luma `0.299R + 0.587G + 0.114B` per pixel. A pixel is
   *read* only where its 17×17 neighbourhood is flat (luma range < 8, blue
   range < 10) and light (luma > 120), with a weight that ramps from 0 at
   luma 120 to 1 at 220. Its deficit is the weighted mean luma of the 33×33
   neighbourhood minus its own luma — about +1 on a dark chip. A difference
   of 3 or more is content, and is dropped. Content therefore carries
   nothing; the page's flat, light background carries all.
2. **Resample and fold.** For a candidate tile period `t` (image px), the
   deficit and weight planes are rescaled by `256 / t` — area averaging
   when shrinking, bilinear when enlarging, numerator and denominator
   together so masked pixels never bleed — and summed modulo one tile. The
   rescaled image keeps its own proportions in a plane of at least one tile,
   the rest of which stays empty: a region thinner than a tile is never
   stretched to fill it. The fold's mean is removed.
3. **Lock.** The fold is circularly cross-correlated with the pilot plane
   (+1 or −1 on pilot chips, 0 elsewhere) by FFT. The peak's z-score
   `(peak − mean) / std` over the 256² correlation map says how clearly the
   grid was found; its position is the tile origin.
4. **Decode.** Each data chip contributes the mean deficit of its inner 6×6
   pixels, negated where the chip is inverted. The chips of a coded bit are
   averaged, weighted by how many screenshot pixels folded into each. Then
   soft-decision Viterbi and the envelope check, as in §6.
5. **Search.** With the period unknown, the common device pixel ratios are
   folded first (tile periods 256, 320, 384, 448, 512, 640, 768 px) over the
   whole image. Otherwise the period is swept in ×1.008 steps over
   96..=768 px on the densest 1024×1024 region, refined around the three
   best with a 0.25 px step, and the six best distinct candidates are
   polished in 0.05 px steps over the whole image, decoding at every step.
   The first fold whose envelope validates wins.

Limits: screenshots up to 2²⁴ pixels (≈ 4096²), tile periods 96..=768 px — a
tile shown at 0.375× to 3× its CSS size — and at least 1 000 readable
pixels. The reader ships in the CLI (`veilmark screen-extract`) and, since
0.3.0, in the wasm package (`screenProbeRgba` / `screenExtractRgba`); both
call the same implementation.
