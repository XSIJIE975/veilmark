# Usage guide

Three things: **embedding** an image watermark (browser, via wasm), marking
a whole **page** (the screen watermark), and **reading** either back (with
the CLI, or — for a page screenshot — the browser reader below). All can
also be driven from the Rust API.

## Parameters

Everything the embedder needs. The same values are required to read the
watermark back.

| Parameter | Type | Default | Meaning |
|---|---|---|---|
| `blockSeed` / `block_seed` | u32, integer in `[0, 2³²−1]` | — (required) | Key that derives, per 4×4 block, the shuffle of the 16 DCT coefficients and the two dither offsets. |
| `payloadSeed` / `payload_seed` | u32, same range | — (required) | Key that derives the permutation scattering the coded bits across the image. |
| `strength` | `'light' \| 'standard' \| 'strong' \| {d1, d2}` | `standard` | QIM lattice steps. Bigger = more robust, more visible. **Not a key**: both sides should agree, though another setting may still decode with lower confidence. Presets: light 28/16 (41.9 dB), standard 36/20 (40.1 dB, survives JPEG ≥ 32), strong 48/28 (37.3 dB, ≥ 24). Custom: `d1 ≥ 8`, `4 ≤ d2 ≤ d1`. |
| `payload` | `string` (UTF-8) or `Uint8Array` | — | 1…256 **bytes**. A string is encoded as UTF-8, so a Chinese character costs 3 bytes. For a bitmap see below. |
| `width`, `height` | integer > 0 | — | Pixels. The buffer must be RGBA (`width*height*4`). Caps: 2²⁶ pixels, and the image must be big enough for the payload class. |
| `wasmUrl` (init) | URL / bytes / Module | bundled file | Where to load the wasm from; only needed for exotic hosting. |
| `type`, `quality` (`embedBlob`) | `'image/png' \| 'image/jpeg'`, 0…1 | `image/png` | Output encoding. **Prefer PNG**: JPEG ≤ 30 can destroy the watermark before it leaves your app. |

What the seeds are *not*: they are not passwords. They live in the client
bundle and anyone can read them (`docs/security-model.md`). They keep
watermarks made with different seed pairs apart; they do not stop a
modified client.

### Capacity and payload size

The image carries one coded bit per 4×4 block per channel; the payload is
protected by an envelope and a rate-½ code, so a class of `n` bytes costs
`16·n + 124` coded bits (two per payload byte, plus a 56-bit envelope and
six tail bits). The embedder picks the smallest class that fits:

| class | payload bytes | coded bits | smallest image (approx) |
|---|---|---|---|
| S8 | 8 | 252 | 128×128 |
| S16 | 16 | 380 | 160×152 |
| S32 | 32 | 636 | 208×200 |
| S64 | 64 | 1148 | 272×272 |
| S128 | 128 | 2172 | 376×376 |
| S256 | 256 | 4220 | 520×520 |

A 640×480 image provides 4 800 blocks per channel, so an 8-byte payload
repeats 19× per channel and a 256-byte one only ~1.1×. **Shorter is more
robust.** `veilmark inspect --size WxH` prints this table for any size;
`maxPayloadLen(w, h)` gives the maximum in bytes.

## Text watermarks

Supported. There is no out-of-band `wm_shape`/`wm_size`
parameter as in the original: the envelope stores the length and a CRC, so
extraction needs only the seeds and the strength.

```ts
const marked = await embedBlob(file, wm, 'id-0000001|id-000000000');
const result = await extractBlob(marked, wm);
result.text;        // 'id-0000001|id-000000000' (string | undefined)
result.payload;     // the same bytes
result.confidence;  // 0…1, record it with the payload
```

Limits: 1…256 **bytes** of UTF-8. Longer values need hashing or splitting
across fields; do not embed personal data at all.

## Image watermarks (bitmap payloads)

Supported at **up to 2 048 pixels** of 1-bit bitmap (256 bytes of payload),
packed MSB-first, row-major, `1` = ink. The original project's 128×128 image
watermark (16 384 bits) does **not** fit — the cap is 8× smaller — so use a
small logo or a crop of one.

```ts
import { packBitmap, unpackBitmap, bitmapCapacity, bitmapFromImage } from 'veilmark';

// From an <img>: threshold its luma to a bitmap (dark = ink).
const logo = await bitmapFromImage(logoImg);         // { width, height, bits }
const packed = packBitmap(logo.width, logo.height, logo.bits); // ≤ 256 bytes
const marked = await embedBlob(photo, wm, packed);

// Read it back
const got = await extractBlob(marked, wm);
const bits = unpackBitmap(got.payload, logo.width, logo.height); // Uint8Array of 0/1
```

Size limits: `packBitmap(w, h, …)` needs `ceil(w·h/8) ≤ maxPayloadLen(image)`.
`bitmapCapacity(width, height)` returns the pixel budget. On a 640×480 image
that is 2 048 pixels (45×45). Prefer 16×16–24×24: a 45×45 bitmap uses class
S256 and has almost no repetition left, so it survives far less abuse.

`bitmapToImageData(bits, w, h)` renders a bitmap for preview (`1` = black).

## Screen watermark (the whole page)

The image watermark marks a file. To mark every **screenshot** of a page,
repeat one 256×256 tile over the viewport. The tile is one to two luma
levels deep — hard to see on flat, light backgrounds — and the id can still
be read after the screenshot is cropped, downscaled and JPEG-compressed
(`docs/robustness.md` → *Screen watermark*).

```ts
import { init, packScreenId, screenTileBlob } from 'veilmark';

await init();
const id = packScreenId('123456');                     // four bytes: 00 12 34 56
const blob = await screenTileBlob(id, { blockSeed: 1234, payloadSeed: 5678 });
const url = URL.createObjectURL(blob);

const overlay = document.createElement('div');
Object.assign(overlay.style, {
  position: 'fixed', inset: '0', zIndex: String(Number.MAX_SAFE_INTEGER),
  pointerEvents: 'none', mixBlendMode: 'multiply',
  backgroundImage: `url("${url}")`, backgroundRepeat: 'repeat',
  backgroundSize: '256px 256px', imageRendering: 'pixelated',
});
document.body.append(overlay);
// to change the id: overlay.remove(); URL.revokeObjectURL(url);
```

Every rule of that style matters:

| Rule | Why |
|---|---|
| `mix-blend-mode: multiply` | composes the tile **into** the captured pixels (`page × tile / 255`); a translucent overlay would only cover the page |
| `background-size: 256px` | anchors the tile to CSS pixels, so it is `256 × DPR` device pixels on every display |
| `image-rendering: pixelated` | browser zoom and high-density displays scale the tile without intermediate grey levels |
| `pointer-events: none`, `z-index: max` | clicks and scrolling pass through; the tile sits on top of everything on the page |
| PNG, never JPEG | the tile's steps are one level; a lossy format blurs them |

The payload is **an id of at most four bytes**, not text. `packScreenId`
takes up to eight decimal digits and packs two per byte (`'123456'` →
`00 12 34 56`); any other `Uint8Array` of 1–4 bytes works as well, and a
string is taken as UTF-8. A shorter payload is padded with zero bytes, and
the reader always returns four bytes. Text needs the image watermark.

Render the tile once per payload and cache it — it is a pure function of the
payload and the seeds — and render it off the main thread like any other
embedding.

### Reading a screenshot in the browser

The same reader the CLI uses is exported to the web package since 0.3.0:
`screenProbeRgba` for raw RGBA, `screenProbeBlob` for a PNG/JPEG/WebP `Blob`,
and `screenProbeCanvas` / `screenProbeImage` / `screenProbeUrl` wrappers. A
miss is **not** an error — `detected` is `false` and the diagnostics say what
was searched.

```ts
import { screenProbeBlob } from 'veilmark';

const read = await screenProbeBlob(file, { blockSeed: 1234, payloadSeed: 5678 });
if (read.detected) {
  read.payloadHex;   // '00123456' — show it as-is; do not interpret it here
  read.text;         // the same bytes as UTF-8, or null
  read.tilePx;       // tile period found: 256, 384, 512 … in image pixels
  read.pilotZ;       // > 8 when clean, ≈ 4 when damaged
  read.origin;       // [x, y] of the screenshot corner inside the tile
  read.berEstimate;  // hard-decision error rate (0 = pristine)
} else {
  read.flatCoverage; // how much of the screenshot was flat and light
  read.pilotZ;       // no lock means no watermark / wrong keys / destroyed
  read.tried;        // every period that was folded, in order
}
```

- Pass `tilePx: 256 × scale` when the scale is known (`384` at 1.5×, `512`
  at 2×). It skips the search, which is both faster and a little more
  reliable.
- With the period unknown, the seven device pixel ratios (256, 320, 384, 448,
  512, 640, 768) are folded first, so an unscaled screenshot is almost as
  fast as the known path. A screenshot that was **resized** after capture has
  a non-native period and runs the full search: measured 15–27 s for
  1536×864–1920×1080 in Chrome, against 1–2 s at a known period. **Any miss
  with an unknown period also runs the full search**, whatever the screenshot
  size — the cost is the 256² FFT per fold (≈ 10 s in Node for 1024×768).
- The wasm call is synchronous and cannot be interrupted from inside. Run it
  in a Web Worker for large screenshots (progress per image), and cancel by
  terminating the worker. Reading 1080p at a known period takes ≈ 1.5 s in
  Chrome; 3840×2160 takes ≈ 6 s.
- Limits: `SCREEN_MAX_PIXELS = 2²⁴` (≈ 4096²); a 3840×2160 page captured at
  1.5× or 2× is already over it and must be downscaled first. Tile periods
  are 96–768 px. Memory is ≈ 1.4 MB + 19.5 bytes per screenshot pixel, plus
  the RGBA buffer (≈ 162 MB of wasm memory for 3840×2160, ≈ 285 MB for
  5120×2880).
- `screenExtractRgba` / `screenExtractBlob` are the throwing forms: a miss
  raises `E_NOT_DETECTED`, like `extractRgba` for the image watermark.

The measurements and the size cost are in
`docs/adr/0005-screen-reader-in-wasm.md`.

## Rust API

```rust
use veilmark_core::{Keys, Strength, Watermarker, max_payload_len, min_image_for_payload};

let wm = Watermarker::new(Keys::new(1234, 5678), Strength::STANDARD)?;

// RGBA in place (alpha is preserved) — or embed_rgba() to get a new buffer
let mut rgba: Vec<u8> = load_somehow();
wm.embed_rgba_in_place(&mut rgba, w, h, b"id-0000001")?;

// Read
let report = wm.extract_rgba(&rgba, w, h)?;
assert_eq!(report.payload, b"id-0000001");
println!("{} {} {} {}", report.class, report.ber_estimate, report.confidence, report.payload_hex());

// Capacity helpers
let max = max_payload_len(w, h)?;                  // bytes
let (mw, mh) = min_image_for_payload(18)?;         // smallest image for 18 bytes
```

| Method | Purpose |
|---|---|
| `Watermarker::new(keys, strength)` | validates the steps |
| `embed_rgba` / `embed_rgba_in_place` / `embed_rgb_in_place` | embedding; errors: `EmptyImage`, `ImageTooLarge`, `BufferLengthMismatch`, `PayloadInvalid`, `PayloadTooLarge`, `ImageTooSmall` |
| `extract_rgba` / `extract_rgb` | returns `ExtractReport` or `NotDetected { best_margin }` |
| `extract_best_effort_rgba` / `extract_best_effort_rgb` | damaged images: the strongest class even if the CRC fails, with `crc_ok = false` — a hint, not evidence |
| `block_soft_rgba` | per-block soft metrics, `Vec<f32>` of length `capacity(w,h)` |
| `coded_metrics_rgba` / `coded_metrics_rgb` | per-coded-bit metrics for one class (BER measurement) |
| `with_dither(false)` | **measurement only** — an undithered image is a different format |
| `set_bands(n)` (feature `parallel`) | test hook; production leaves it automatic |

`ExtractReport`: `payload: Vec<u8>`, `class: PayloadClass`, `ber_estimate: f32`
(coded-bit error rate before decoding), `confidence: f32` (mean margin, 1.0 =
pristine), `crc_ok: bool`, `text()`, `payload_hex()`. `crc_ok` is `true` for
every verified read; a best-effort read of a clean or destroyed image returns
`false`, so never record its payload as a detection.

The screen watermark has its own two entry points:

```rust
use veilmark_core::{screen_tile_rgba, Keys, ScreenReader};

let keys = Keys::new(1234, 5678);
let tile = screen_tile_rgba(&[0x00, 0x12, 0x34, 0x56], keys)?;   // 256×256 RGBA8

let reader = ScreenReader::new(keys);
let report = reader.extract_rgba(&screenshot_rgba, w, h)?;        // crop and scale unknown
assert_eq!(report.payload_hex(), "00123456");
```

| Method | Purpose |
|---|---|
| `screen_tile_rgba(payload, keys)` | the tile a page repeats over its viewport; errors: `PayloadInvalid` for an empty payload or more than 4 bytes |
| `ScreenReader::extract_rgba` / `extract_rgb` | reads a screenshot whose crop and scale are unknown; `NotDetected` when no envelope validates |
| `ScreenReader::extract_rgba_at` / `extract_rgb_at` | the same with a known tile period (`256 × scale`): no search, so faster and a little more reliable |
| `ScreenReader::probe_rgba` / `probe_rgb` (+ `_at`) | a read that does not fail on a miss: returns the search diagnostics as a `ScreenProbe` |

`ScreenReport`: `payload` (four bytes), `tile_px` (the tile period found, in
image pixels), `origin` (where the screenshot's top-left pixel sits inside
the tile), `pilot_z` (peak pilot z-score: well above 8 when clean, about 4
when damaged), `flat_coverage` (the fraction of the screenshot that was flat
and light enough to read), `ber_estimate`, `confidence`, `text()`,
`payload_hex()`. `ScreenProbe` adds `tried`: every period that was folded.

## CLI reference

```
veilmark <command> [options]
```

### embed

```console
veilmark embed -i original.png -o marked.png --payload "id-0000001|id-0001" \
  --block-seed 1234 --payload-seed 5678 [--strength standard|light|strong|"40,25"] \
  [--jpeg-quality 95]
```

`--payload` is text; use `hex:` for arbitrary bytes (`--payload hex:deadbeef`).
Output format follows the extension; transparency requires `.png`.

### extract

```console
veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678 [--hex] [--allow-miss] [--best-effort]
```

Prints the payload on stdout and `class=… bytes=… ber=… confidence=… crc=…` on
stderr. Exit codes: `0` detected, `3` not detected (unless `--allow-miss`),
`2` usage/IO error (bad buffer, image too small/large — never reported as a
clean miss).

`--best-effort` prints the strongest class even when the CRC fails, with
`crc=false` and an explicit warning. This is for damaged images and for a
quick "is there anything left?" check; a clean image also yields bytes, so the exit
status stays `3` and the payload must not be recorded as a detection.

### screen-tile

```console
veilmark screen-tile -o tile.png --payload hex:00123456 --block-seed 1234 --payload-seed 5678
```

Writes the 256×256 PNG that a page repeats over its viewport (see *Screen
watermark* above). The output must be a `.png`. `--payload` is 1..=4 bytes:
`hex:` for a packed id, or text.

### screen-extract

```console
veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678 \
  [--tile-px 384] [--allow-miss] [--json]
```

Reads the id back from a page screenshot that may be cropped, downscaled
and JPEG-compressed, and prints the four payload bytes as hex:

```console
$ veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678
00123456
pilot_z=21.40 tile_px=384.00 flat=0.590 folds=3 (511 ms) confidence=0.420 origin=(0,0) ber=0.0000
```

The second line (stderr) is the record of the read: `tile_px` is the tile
period the screenshot was read at, `flat` the fraction of it that was flat
and light enough to read, `folds` how many periods were tried.

- `--tile-px` is the tile period in image pixels when it is known — `256 ×
  scale`, so `384` for a page captured at 1.5× and not resized afterwards.
  It skips the search, which costs about 9 s when the screenshot was resized.
- Exit codes are those of `extract` (`0`, `3`, `2`), except that `--json`
  always exits `0`.
- `--json` prints one object: `detected`, and on a hit `payload`, `origin`,
  `ber_estimate`; always `confidence`, `pilot_z`, `tile_px`, `flat_coverage`
  and `folds`, which say what was searched when nothing decoded.

Limits: the screenshot may hold at most 2²⁴ pixels (≈ 4096²; a side may be
wider) and its tile period must lie
between 96 and 768 px — a tile shown at 0.375× to 3× its CSS size.

### attack

```console
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.8
veilmark attack -i marked.png -a croponly:0.1 -a resize:0.8 --original original.png --save restored.png
```

Specs: `jpeg:<q>`, `resize:<s>`, `crop:<f>` (cut `f` off each side **and pad
back**, i.e. known-parameter restoration), `cropv:<f>` / `croph:<f>` (cut top
and bottom / left and right only, pad back — the original project's vertical /
horizontal crop),
`croponly:<f>` (cut away — the shape `recover` undoes), `cropshift:<k>` (crop
shifted by `k` px, padded at the original position), `brightness:<r>`, `gray`
(greyscale, BT.601 luma), `salt:<r>`, `occlude:<f>`, `rotate:<deg>`.

With `--original`, crop/scale attacks are undone by template matching first; a
low NCC (< 0.50) prints a warning.

### recover

```console
veilmark recover --original original.png -i copy.png -o restored.png [--scale 0.5,2]
```

Prints `x y w h scale score` (NCC) and writes a full-size canvas with the
attacked content resampled back into place. Exit `0`; a `score < 0.5` means
the estimate is unreliable (the image probably has margins or padding the
original lacks).

### robustness

```console
veilmark robustness -i original.png --payload "id-0000001|id-0001" \
  [--compare-plain] [--no-recovery] [--json] [--strength …]
```

Embeds the payload into the *original*, runs the matrix (JPEG 90…20, resize,
brightness, greyscale, salt, occlusion, rotation, crop+pad,
crop+scale+recover) and prints a table. `--compare-plain` embeds a second,
undithered twin (the original lattice) and shows it side by side — this is
the dead-zone demonstration.

### sweep

```console
veilmark sweep -i original.png --payload "…" --jpeg-min 20 --jpeg-max 60 --jpeg-step 2
```

Prints, per JPEG quality, the coded-bit error rate and margin for both twins,
plus whether the payload decoded. Use it to find the quality floor of *your*
image and strength.

### bench / inspect / gen

```console
veilmark bench -i image.png --iterations 5          # ms, PSNR, threads
veilmark inspect --input image.png                  # or --size 1920x1080
veilmark gen -o original.png --size 640x480         # synthetic test page
```

## Troubleshooting

| Symptom / code | Cause | Fix |
|---|---|---|
| `E_NOT_DETECTED` with margin < 0.2 | No watermark, or wrong seeds/strength/dither | Verify seeds; try the strength used at embed time |
| `E_NOT_DETECTED` with margin ≥ 0.4 | Watermark present but damaged | Recover geometry (`recover`) if cropped/scaled; otherwise the image was re-encoded too hard |
| `E_PAYLOAD: … exceeds the N-byte capacity` | Payload larger than this image holds | Shorten it, upscale the image, or use `inspect`/`minImageSize` |
| `E_IMAGE_TOO_SMALL` | Image below ~128×128 for the smallest class | Use a bigger image |
| `E_STRENGTH` | `d1`/`d2` invalid (`d2 > d1`, non-finite, ≤ 0), or an embed with steps below 8/4 | Fix the strength |
| `E_PAYLOAD` from `screenTileRgba` / `screen-tile` | The screen tile carries at most 4 bytes | Pack the id (`packScreenId`, `hex:`), or use the image watermark for text |
| `E_NOT_DETECTED` from `screen-extract`, `flat` < 0.2 | Too little flat, light background in the screenshot | Nothing to read: such a page cannot carry the screen watermark |
| `E_NOT_DETECTED` from `screen-extract` / `screenProbe*`, `pilot_z` ≈ 4–5 | Inconclusive: a damaged watermark and the noise maximum of a full search (wrong keys) both look like this | Verify the seeds first; pass `--tile-px` / `tilePx` if the scale is known; otherwise it is beyond the envelope (`docs/robustness.md`) |
| `E_TILE_PERIOD` / `E_IMAGE_TOO_LARGE` from `screen-extract` or `screenProbe*` | `--tile-px` / `tilePx` outside 96..=768, or a screenshot over 2²⁴ pixels | Fix the period; downscale the screenshot first — the reader finds the new period |
| Extract works after PNG, fails after JPEG 20 | Below the quality floor | Export PNG, or raise strength |
| Extract fails after crop/scale | Grid is position-keyed | `veilmark recover --original …` (needs ≥ ~60 % of the area) |
| Browser: canvas is blank / `SecurityError` | Cross-origin image without CORS | `crossorigin="anonymous"` + CORS header |
| Browser: `wasm` fails to compile | CSP blocks wasm | allow `'wasm-unsafe-eval'` |
| Node: `init()` fails on `file://` | Node's `fetch` cannot read file URLs | `init({ wasmUrl: readFileSync(path) })` or use the CJS build |
