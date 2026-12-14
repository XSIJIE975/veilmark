# Robustness envelope

What VeilMark promises. All numbers below are *measured* with the CLI on the
640×480 document-page test image (`veilmark gen`), 18-byte payload
`id-0000001|id-0001`, standard strength, with the CLI's default seeds
(`--block-seed 1 --payload-seed 1`), and reproduced by:

```console
veilmark gen -o original.png
veilmark robustness -i original.png --payload "id-0000001|id-0001" --compare-plain
veilmark sweep     -i original.png --payload "id-0000001|id-0001" --jpeg-min 20 --jpeg-max 60
```

Run them on **your** images before relying on a row.

## Without the original image

| Attack | Payload recovered? |
|---|---|
| PNG round trip, no attack | Yes, confidence ≈ 0.8 |
| JPEG re-encode, quality ≥ 32 | Yes on this image (no BER spike above the decoder's budget; see sweep below) |
| JPEG re-encode, quality ≤ 30 | **No** → `E_NOT_DETECTED` |
| Brightness × 0.7 … 0.9 | Yes |
| Brightness × 1.1 on a bright image (highlights clip) | **No** |
| Greyscale conversion (BT.601) | Yes — confidence 0.81 |
| Salt & pepper ≤ 1 % | Yes |
| Occlusion ≤ 3 blocks of 15 % each | Yes |
| Rotation then counter-rotation (grid realigned) | Yes |
| Crop with known parameters, padded back to the original canvas | Yes — 10 % off all sides (0.53), height only (0.67), width only (0.66) |
| **Resize without recovery** | **No** — the grid is no longer 4×4 |
| **Crop without padding back** | **No** — the grid is shifted |
| Rotation by an unknown angle | **No** |
| Photography of a screen (perspective, moiré, glare) | **No** |

## With the original image (`veilmark recover` / `robustness` without `--no-recovery`)

| Attack | Recovered? |
|---|---|
| Crop to the centre 80 % + scale ×0.8 | Yes — placement estimated to ≤ 1 px (NCC 0.99), payload reads with confidence 0.38 |
| Crop to the centre 80 % + scale ×1.25 | Yes — confidence 0.45 |
| Any crop + scale in [0.5, 2] | Yes, provided the retained area still carries enough repeats (see below) |

Recovery needs the original at its embedded resolution; 640×480 takes
≈ 0.25 s, 1920×1080 ≈ 1–2.5 s (native). Cost grows with area and the coarse
scan is capped at four pyramid levels, so a 4K original takes tens of seconds
and a ~100 MP one minutes and several GB — for such images downscale both the
original and the attacked copy by the same factor first; the estimate is
scale-invariant up to the 1-px refinement. Recovery is an offline step, not a
browser feature.

## Reading a damaged image (best effort)

`extract_best_effort_rgba` / `veilmark extract --best-effort` returns the
payload of the class with the strongest signal even when the CRC fails, with
`crc_ok = false` and an explicit warning. This is the original project's
"soft values, threshold it yourself" mode, kept as a hint: a clean image also
yields bytes, so the CLI exit status stays `3` and such a payload must never
be recorded as a detection. Use it as a quick check, then decide whether to
recover the geometry or declare the watermark destroyed.

## The dead zone, and what the dither does about it

Coded-bit error rate **before** decoding (lower is better; ✓ = the
convolutional code still recovered the payload; measured on the current
binary):

| JPEG q | 20 | 24 | 28 | 30 | 32 | 34 | 36 | 38 | 40 | 42 | 44 | 46 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dithered | 58 % | 29 % | 19 % | 16 % | **6.6 % ✓** | 0.3 % ✓ | 2.8 % ✓ | 1.3 % ✓ | 0.0 % ✓ | 0.0 % ✓ | 0.0 % ✓ | 0.0 % ✓ |
| undithered | 36 % | 35 % | 13 % | 21 % | **22.0 % ✗** | 1.6 % ✓ | **23.6 % ✗** | 0.5 % ✓ | 0.0 % ✓ | **13.8 % ✓** | 1.3 % ✓ | 0.0 % ✓ |

The undithered lattice is the original algorithm's: its error rate is
**not monotonic** in quality because JPEG's quantiser grid aligns with the
fixed QIM lattice at some quality settings and not at others. On this image
it spikes to ≈ 22 % at q = 32 and q = 36 while neighbouring settings sit at
≈ 1 %. That is the dead zone — unpredictable, content-dependent, and not
fixable by averaging because the errors are systematic across the image.

Whether a spike is fatal depends on how far it lands above the decoder's
correction budget. With soft values the Viterbi decoder still recovers
13.8 % (undithered, q = 42) but fails at 22–24 % (q = 32, 36) — so a spike
can flip a row even though the average curve "looks fine".

With the per-block secret dither every block sits at a different phase, so
the compressor's error becomes independent per block: no spike at q ≥ 32
exceeds 6.6 %, and every such quality decodes. The same decoder budget
applies; the dither simply keeps the error inside it.

## Quality floor by strength and payload

`veilmark sweep --strength X --payload Y --jpeg-min 10 --jpeg-max 60 --jpeg-step 1`

| Strength | PSNR (640×480) | Lowest JPEG q that decodes |
|---|---|---|
| light (28/16) | 41.9 dB | **no clean floor at 18 B**: q = 38 ✓ but q = 39–40 fail (BER 10.1 %, 8.5 %), q ≥ 41 ✓. Use standard, or keep payloads ≤ 8 B |
| standard (36/20) | 40.1 dB | 32 with an 18-byte payload (BER 6.6 %), **28** with an 8-byte payload |
| strong (48/28) | 37.3 dB | 24 |
| standard, 1920×1080, 16-byte payload | 40.2 dB | 24 (confidence 0.07) |

Shorter payloads repeat more often and therefore survive one or two quality
steps more. A 640×480 image has 4800 blocks per channel: an 8-byte payload
(252 coded bits) repeats 19× per channel, a 64-byte payload 4×. A 256-byte
payload fits from 520×520 up (4220 coded bits), but at 640×480 it repeats
only 1.1× — it decodes when clean and dies early under pressure. Check any
size with `veilmark inspect --size WxH`.

## Why a 60 % crop cannot be recovered even with the original

Recovery restores the *geometry* exactly, but the crop destroyed the
watermark outside the retained area. Keeping 60 % × 60 % of the image
leaves 36 % of the blocks intact; each coded bit then averages 36 % signal
and 64 % white, and the decoder has too little margin. The geometric
estimate is still exact (NCC 0.99) — the limit is capacity, not recovery.
Keep ≥ 60 % of the area, or use a shorter payload, or both.

## Screen watermark (whole page)

The screen watermark (`docs/format.md` Part II) is read from a screenshot
with `veilmark screen-extract`, which finds the tile on its own — no crop
offset, no scale. The numbers below are **not** regenerated by a CLI command
yet: they are one measured run (2026-12-04) on a 1796×1112 page captured in
Chrome at three device pixel ratios, with the tile composited by the
overlay, then damaged with Pillow/libjpeg (4:2:0) and read blind. They say
what the design does on this one page; another resizing or compression
setting may give other numbers.

**Whole-page screenshots** — one id, read blind:

| Damage | 1× | 1.5× | 2× |
|---|---|---|---|
| PNG; JPEG q75, q60, q50 | yes | yes | yes |
| downscaled to 1280 wide: q75, q70 | yes | yes | yes |
| downscaled to 1280 wide: q65 / q60 | yes / yes | yes / **no** | yes / yes |
| downscaled to 1080 wide: q75, q70 | yes | yes | yes |
| downscaled to 1080 wide: q60 | **no** | **no** | **no** |
| region 900×750 CSS px: q70 / q65 | **no** / **no** | yes / yes | yes / yes |
| region 600×600 CSS px: q75 / q65 | yes / yes | yes / yes | yes / yes |
| region 400×400 CSS px: q75 | yes | yes | yes |
| a plain region of 420×128 CSS px, cropped out alone: PNG / q75 / q70 / q65 / q60 | yes / yes / **no** / **no** / **no** | yes / yes / yes / yes / **no** | yes / yes / yes / yes / yes |

The overlay has the largest z-index a browser accepts, so it sits above
every other element of the page. That region's plain background comes out at
the tile's three levels — 26 % of its pixels unchanged, 51 % one level down,
22 % two levels down, ΔE2000 mean 0.215 — and a page with such a region on it
decoded at PNG and q75 on all three displays.

**Region screenshots and the JPEG grid.** A region crop starts anywhere, so
JPEG's 8×8 grid sits at an arbitrary offset to the 8-px chips. The same
900×750 region, cropped at 16 offsets:

| JPEG quality | 1× display | 1.5× display |
|---|---|---|
| q75 | 16 / 16 | 16 / 16 |
| q70 | 15 / 16 | 16 / 16 |
| q65 | 9 / 16 | 16 / 16 |

At 1× a chip is exactly one JPEG block, and a block straddling two chips
quantises to one of them; at 1.5× a chip is 12 device pixels, so most
offsets leave every chip a pure block. The two "no" in the first table are
that one offset in 16, at q70 and at q65.

**Random crops** — two ids, the tile composited by multiply over that page
(1×, and a 1.5× upscale of it) and over a white page (1× and 1.5×), read
blind:

| Damage | Read |
|---|---|
| whole page: PNG and JPEG q52, 55, 58, 60, 62, 65, 67, 70, 75 | 80 / 80 |
| crop 500×400 CSS px: q75 / q65 / q60 | 24/24 / 20/24 / 14/24 |
| downscaled to 1280 wide: q75 / q65 / q60 | 8/8 / 4/8 / 2/8 |
| downscaled to 1080 wide: q70 / q60 | 8/8 / 0/8 |
| downscaled ×0.5: q70 / q60 | 8/8 / 0/8 |

**Small region screenshots** — the same page at 1×, 1.5× and 2×, two ids ×
12 crop offsets each, JPEG (4:2:0), read at the known period:

| Crop | 1× | 1.5× | 2× |
|---|---|---|---|
| 300×240 CSS px (≈ 1 tile): q75 / q65 / q60 | 18 / 3 / 0 of 24 | 23 / 21 / 12 of 24 | 24 / 19 / 21 of 24 |
| strip 600×116 CSS px (≈ 1 tile): q75 / q65 | 19 / 1 of 24 | 23 / 9 of 24 | 24 / 13 of 24 |
| strip 408×116 CSS px (0.7 tile): q75 / q65 / q60 | 16 / 1 / 0 of 24 | 22 / 4 / 4 of 24 | 23 / 13 / 2 of 24 |

The offsets fall anywhere on the page, so some of these crops hold little
flat background. A crop of a clean, plain area does better: the 420×128 CSS
px region above, 0.7 tile, decoded at q65 on 1.5× and at q60 on 2×.

Cost: 0.2–1 s per screenshot when its tile period is a device pixel ratio
(256, 384, 512 px), about 9 s when it was resized and the period must be
searched.

## Limits that will not change

- Geometric attacks without the original.
- Lossy compression below the quality floor.
- Any attack that destroys the low-frequency structure (heavy blur,
  posterisation, down-sampling below ¼ resolution).
- A modified client that never embeds.

## Limits of the screen watermark

- Pages without flat, light background carry no signal.
- Crops of about one tile or smaller: q75 decodes nearly always on 1.5× and
  2× displays and three times in four on 1×; below q75 only on 2×.
- JPEG q60 after a downscale, and q65 on a 1× display for a region crop —
  the tables above.
- Photography of a screen: untested, and perspective and moiré are not
  handled.
- A modified page: the overlay is an element and can be removed.
