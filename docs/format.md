# Format specification — VeilMark v1

This document defines the embedded signal precisely enough to write an
independent decoder. Field order and numeric conventions are normative.

## 1. Keys and parameters

| Name | Type | Role |
|---|---|---|
| `block_seed` | u32 | Seeds the per-block parameter stream (§5) |
| `payload_seed` | u32 | Seeds the coded-bit permutation (§6) |
| `d1`, `d2` | f64 | QIM steps for `s0`, `s1` (`0 < d2 ≤ d1`); presets light 28/16, standard 36/20, strong 48/28 |
| payload | bytes | 1..=256 |

The format version is 1 (`VERSION` in the envelope).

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
`cap = s0 + (252 − luma) · 8`. Blocks with luma `< 4` use the *lowest*
non-negative lattice point instead of the nearest. Both rules exist to keep
the phase readable after 8-bit clipping on near-white and near-black blocks.
They are deterministic functions of the block, so the decoder need not know
them.

Reconstruct `A' = A + (s0' − s0)·u0 v0ᵀ + (s1' − s1)·u1 v1ᵀ`, invert the
permutation, inverse DCT, write the block back.

**Extract** — same DCT/permutation/SVD (values only), then

```
r   = ((s − δ) mod d) / d            ∈ [0, 1)
m   = dist(r, 0.25) − dist(r, 0.75)  ∈ [−0.5, 0.5]   (circular distance)
soft(block) = 0.75·m(s0) + 0.25·m(s1)
```

The soft value is averaged over the three planes.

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
envelope = magic(0x564D, 16b) | version(1, 8b) | len(16b) | payload(len bytes)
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
block b carries bits[b mod coded_bits]     (all three planes, all repeats)
```

(Decoding inverts this: `metrics[perm[k]] = observed[k]`.)

**Decoding.** For each class that fits, average the soft values of all
repeats per coded bit (scaled to [−1, 1]), undo the permutation, run
soft-decision Viterbi (maximise Σ `±m`), parse the envelope; the first class
whose magic, version, length and CRC validate wins. `confidence` is the mean
`|soft|` of that class; `ber_estimate` is the fraction of coded bits whose
hard decision disagrees with the re-encoded payload.

## 7. Visual footprint

With the standard strength the mean absolute pixel change on natural images
is ≈ 1.5 / 255 (PSNR ≈ 40 dB). The cap rule (§4) keeps near-white blocks from
clipping, but the lattice is still visible where there is no texture to hide
it: measured on synthetic fills, the largest per-pixel change is ≈ 18 levels
on pure white (255), ≈ 14 on a 240 fill, and ≤ 14 on a document-like page.
Expect a faint 8-px lattice on large flat backgrounds; add texture or lower
the strength if that matters.
