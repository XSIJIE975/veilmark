# What it survives, and what it does not

All numbers are measured with the CLI on a 640×480 test page with an 18-byte
payload unless stated otherwise. **Your images differ** — run
`veilmark robustness -i your.png --payload …` before promising anything.

## Compression and light editing

| Attack | standard | light | strong |
|---|---|---|---|
| PNG round trip | yes | yes | yes |
| JPEG quality ≥ 33 | yes | — | yes |
| JPEG quality ≥ 24 | no | — | yes |
| Brightness ×0.7 … 0.9 | yes | yes | yes |
| Greyscale conversion (BT.601) | yes | yes | yes |
| Salt & pepper 1 % | yes | yes | yes |
| Occlusion (3 boxes × 15 %) | yes | yes | yes |
| Rotate 45° then rotate back | yes | yes | yes |

Notes:

- **light** is for maximum invisibility, not for compression. With 18 bytes it
  has no clean quality floor below q45 (q38 works, q39–41 fail, q42 works,
  q43–44 fail, q45+ works). Use it with payloads ≤ 8 bytes, or use standard.
- **JPEG below the quality floor** (q < 33 at standard, q < 24 at strong),
  heavy blur, posterisation and down-scaling below ¼ resolution are outside
  the envelope.
- **Brightness > 1.1** on an already bright image clips highlights and can
  destroy the watermark. A darkened neutral image is recovered by a decoder
  retry (inverse scaling of the luma plane).
- **Greyscale and neutral images** carry the watermark in the luma plane only,
  so a colour image converted to greyscale still decodes (confidence ≈ 0.84);
  use about √3 larger dimensions for the same redundancy.

## Geometry

| Attack | Without the original | With the original (`veilmark recover`) |
|---|---|---|
| Crop, padding restored at the known position | yes | — |
| Crop to 90 % / 80 %, then scale | no | yes |
| Crop losing more than ~40 % of the area | no | **no** — the blocks are gone |
| Resize alone | no | yes, if the original is supplied to `attack --original` |
| Rotation by an unknown angle | no | not supported |
| Screenshot of a screen (perspective, moiré, glare) | no | no |

Why: the watermark is written on a 4×4 pixel grid per 8×8 block. Any resampling
that is not undone moves that grid. `recover` undoes *crop + uniform scale* by
matching the cropped or scaled image inside the original; it needs the
original file and the retained area to still carry enough repeats.

## Screenshots (the screen watermark)

A page can repeat one hard-to-see tile so that every **screenshot** of it
carries a 4-byte id. `veilmark screen-extract` reads it without knowing the
crop or the scale. Measured in Chrome on a single page (2026-12-04); other
resizing or compression settings may give other numbers:

| Screenshot | Read? |
|---|---|
| Whole page, PNG or JPEG down to q50 | yes, on 1×, 1.5× and 2× displays |
| Whole page downscaled to 1080–1280 wide, JPEG down to q70 | yes |
| Whole page downscaled to 1280 wide, q60 | 1× and 2× yes; 1.5× **no** |
| Whole page downscaled to 1080 wide, q60 | **no** |
| Region of 600×600 CSS px or more, JPEG q75 | yes on 1×, 1.5× and 2× displays |
| Region of 900×750 CSS px, JPEG q70 / q65 | 1.5× and 2×: yes; 1×: 15 of 16 / 9 of 16 crop offsets (it depends where the crop falls on the JPEG 8-px grid) |
| Region of about one tile (300×240 CSS px), JPEG q75 | 3 in 4 on 1×; nearly always on 1.5× and 2× |
| Anything drawn on top of the page | marked like the page — the overlay is above it, and its own pixels carry the id |
| A plain region of 420×128 CSS px, cropped out alone, PNG / q75 | yes on 1×, 1.5× and 2×; at q70 and below only on 2× |
| Page without flat, light background | **no** — nothing carries the signal |
| Photography of the screen (perspective, moiré) | untested; not handled |
| A page with the overlay removed | **no** |

What it costs: nothing on the main thread (one composited element) and one
small image per id. Reading takes 0.2–1 s when the screenshot's scale is a
device pixel ratio, ≈ 9 s when it was resized to any other size.

## Capacity

The image carries one bit per 4×4 block per channel; the payload is protected
by a checksum and a rate-½ code, so a class of `n` bytes costs `16·n + 124`
coded bits.

| Payload | Coded bits | Smallest image | Repetition on 640×480 |
|---|---|---|---|
| 8 B | 252 | 128×128 | 19× |
| 16 B | 380 | 160×152 | 12× |
| 32 B | 636 | 208×200 | 7.5× |
| 64 B | 1 148 | 272×272 | 4× |
| 128 B | 2 172 | 376×376 | 2× |
| 256 B | 4 220 | 520×520 | 1.1× |

**Shorter is stronger.** Each repeat is an independent observation; going from
19× to 1.1× moves the JPEG floor from q32 to roughly q50.

Rules of thumb:

- ids and hashes: 8–32 bytes — comfortable;
- 64 bytes: still fine on a 640×480 export;
- 128–256 bytes: only on large images, and expect low compression tolerance.

`maxPayloadLen(w, h)` and `minImageSize(bytes)` answer this in code;
`veilmark inspect --size WxH` prints the table.

## Image (logo) watermarks

A packed 1-bit bitmap, row-major, up to 2 048 pixels (256 bytes). That is a
45×45 logo on a 640×480 image — at the very edge of the capacity table, so it
survives little. Prefer 16×16–24×24 (7.5×–3.3× repetition).

The original Python project accepts larger logos (for example 128×128) because
it has no error correction. VeilMark trades that capacity for a checksum and a
convolutional code: a wrong bit means "not detected" instead of a corrupted
logo. A 128×128 bitmap is 2 048 bytes, above the 256-byte payload cap, so no
image size can hold it: use a small logo or a crop of one.

## Security boundaries

The seeds are in your client bundle, and anyone can call the extractor. What
that means:

| What happens | Effect |
|---|---|
| The image is re-saved as JPEG q75 | watermark survives |
| It is cropped to the centre | survives if the original is available to you, otherwise often lost |
| The marked region is painted over | that region's signal is gone |
| The seeds are read out of your bundle | anyone can read or re-embed; the payload is not confidential |
| Ownership of an image is in dispute | a watermark is evidence of *a* marking event, not proof of ownership |

Practical guidance:

- Put an **opaque id** in the payload, never a name or an email. Keep the
  record of what each id stands for on your server.
- When you change the seeds, log which pair was used for which image. An old
  image then still decodes with the old pair.
- Treat detection as one signal among several; record `confidence`, the seed
  pair, and the file hash.

## Performance

One captured run on the current build (Node 24 for the wasm row, a 16-thread
machine for the CLI); your numbers will differ.

| Where | 640×480 | 1920×1080 |
|---|---|---|
| Browser (wasm, one thread) | ~17 ms embed, ~12 ms extract | ~100 ms embed, ~70 ms extract |
| Native CLI (16 threads) | ~21 ms embed, ~14 ms extract | ~84 ms embed, ~37 ms extract |
| wasm payload size | — | ~78 KB gzipped |

Measure your own with `veilmark bench -i image.png`. 1080p and above: embed in
a Worker so the UI thread stays responsive.
