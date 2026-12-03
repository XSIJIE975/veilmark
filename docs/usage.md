# Usage guide

Two sides: **embedding** (browser, via wasm) and **reading** (CLI, for
forensics). Both can also be driven from the Rust API.

## Parameters

Everything the embedder needs. The same values are required to read the
watermark back.

| Parameter | Type | Default | Meaning |
|---|---|---|---|
| `blockSeed` / `block_seed` | u32, integer in `[0, 2³²−1]` | — (required) | Key that derives, per 4×4 block, the shuffle of the 16 DCT coefficients and the two dither offsets. |
| `payloadSeed` / `payload_seed` | u32, same range | — (required) | Key that derives the permutation scattering the coded bits across the image. |
| `strength` | `'light' \| 'standard' \| 'strong' \| {d1, d2}` | `standard` | QIM lattice steps. Bigger = more robust, more visible. **Not a secret**, but both sides must agree. Presets: light 28/16 (41.9 dB), standard 36/20 (40.1 dB, survives JPEG ≥ 32), strong 48/28 (37.3 dB, ≥ 24). Custom: `d1 ≥ 8`, `4 ≤ d2 ≤ d1`. |
| `payload` | `string` (UTF-8) or `Uint8Array` | — | 1…256 **bytes**. A string is encoded as UTF-8, so a Chinese character costs 3 bytes. For a bitmap see below. |
| `width`, `height` | integer > 0 | — | Pixels. The buffer must be RGBA (`width*height*4`). Caps: 2²⁶ pixels, and the image must be big enough for the payload class. |
| `wasmUrl` (init) | URL / bytes / Module | bundled file | Where to load the wasm from; only needed for exotic hosting. |
| `type`, `quality` (`embedBlob`) | `'image/png' \| 'image/jpeg'`, 0…1 | `image/png` | Output encoding. **Prefer PNG**: JPEG ≤ 30 can destroy the watermark before it leaves your app. |

What the seeds are *not*: they are not passwords. They live in the client
bundle and anyone can read them (`docs/security-model.md`). They prevent
casual tampering and separate tenants, not a determined attacker.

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

Supported (the common case). There is no out-of-band `wm_shape`/`wm_size`
parameter as in the original: the envelope stores the length and a CRC, so
extraction needs only the seeds and the strength.

```ts
const marked = await embedBlob(file, wm, 'user-10086|session-7f3a');
const result = await extractBlob(marked, wm);
result.text;        // 'user-10086|session-7f3a' (string | undefined)
result.payload;     // the same bytes
result.confidence;  // 0…1, put it in the forensic record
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

## Rust API

```rust
use veilmark_core::{Keys, Strength, Watermarker, max_payload_len, min_image_for_payload};

let wm = Watermarker::new(Keys::new(1234, 5678), Strength::STANDARD)?;

// RGBA in place (alpha is preserved) — or embed_rgba() to get a new buffer
let mut rgba: Vec<u8> = load_somehow();
wm.embed_rgba_in_place(&mut rgba, w, h, b"user-10086")?;

// Read
let report = wm.extract_rgba(&rgba, w, h)?;
assert_eq!(report.payload, b"user-10086");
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

## CLI reference

```
veilmark <command> [options]
```

### embed

```console
veilmark embed -i original.png -o marked.png --payload "user-10086|doc-908" \
  --block-seed 1234 --payload-seed 5678 [--strength standard|light|strong|"40,25"] \
  [--jpeg-quality 95]
```

`--payload` is text; use `hex:` for arbitrary bytes (`--payload hex:deadbeef`).
Output format follows the extension; transparency requires `.png`.

### extract

```console
veilmark extract -i leaked.png --block-seed 1234 --payload-seed 5678 [--hex] [--allow-miss] [--best-effort]
```

Prints the payload on stdout and `class=… bytes=… ber=… confidence=… crc=…` on
stderr. Exit codes: `0` detected, `3` not detected (unless `--allow-miss`),
`2` usage/IO error (bad buffer, image too small/large — never reported as a
clean miss).

`--best-effort` prints the strongest class even when the CRC fails, with
`crc=false` and an explicit warning. This is for damaged images and for
"show me something" triage; a clean image also yields bytes, so the exit
status stays `3` and the payload must not be recorded as a detection.

### attack

```console
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.8
veilmark attack -i marked.png -a croponly:0.1 -a resize:0.8 --original original.png --save restored.png
```

Specs: `jpeg:<q>`, `resize:<s>`, `crop:<f>` (cut `f` off each side **and pad
back**, i.e. known-parameter restoration), `cropv:<f>` / `croph:<f>` (cut top
and bottom / left and right only, pad back — the original's 纵向/横向裁剪),
`croponly:<f>` (cut away — the shape `recover` undoes), `cropshift:<k>` (crop
shifted by `k` px, padded at the original position), `brightness:<r>`,
`salt:<r>`, `occlude:<f>`, `rotate:<deg>`.
With `--original`, crop/scale attacks are undone by template matching first; a
low NCC (< 0.50) prints a warning.

### recover

```console
veilmark recover --original original.png -i leaked.png -o restored.png [--scale 0.5,2]
```

Prints `x y w h scale score` (NCC) and writes a full-size canvas with the
attacked content resampled back into place. Exit `0`; a `score < 0.5` means
the estimate is unreliable (the image probably has margins or padding the
original lacks).

### robustness

```console
veilmark robustness -i original.png --payload "user-10086|doc-908" \
  [--compare-plain] [--no-recovery] [--json] [--strength …]
```

Embeds the payload into the *original*, runs the matrix (JPEG 90…20, resize,
brightness, salt, occlusion, rotation, crop+pad, crop+scale+recover) and prints
a table. `--compare-plain` embeds a second, undithered twin (the original
lattice) and shows it side by side — this is the dead-zone demonstration.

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
| Extract works after PNG, fails after JPEG 20 | Below the quality floor | Export PNG, or raise strength |
| Extract fails after crop/scale | Grid is position-keyed | `veilmark recover --original …` (needs ≥ ~60 % of the area) |
| Browser: canvas is blank / `SecurityError` | Cross-origin image without CORS | `crossorigin="anonymous"` + CORS header |
| Browser: `wasm` fails to compile | CSP blocks wasm | allow `'wasm-unsafe-eval'` |
| Node: `init()` fails on `file://` | Node's `fetch` cannot read file URLs | `init({ wasmUrl: readFileSync(path) })` or use the CJS build |
