# VeilMark

[![CI](https://github.com/XSIJIE975/veilmark/actions/workflows/ci.yml/badge.svg)](https://github.com/XSIJIE975/veilmark/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/veilmark)](https://www.npmjs.com/package/veilmark)
[![crates.io](https://img.shields.io/crates/v/veilmark-core)](https://crates.io/crates/veilmark-core)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**Blind watermarking in pure Rust: embed in the browser with WebAssembly, read back with the CLI.**

VeilMark hides a short identifier (1–256 bytes) in the low-frequency structure of
an image, so that the identifier survives JPEG re-encoding, brightness changes,
noise and occlusion — and, with the original image at hand, cropping and
resizing. Reading it back needs only the watermarked image and two seeds.

It is a from-scratch Rust re-implementation of the algorithm behind
[`guofei9987/blind_watermark`](https://github.com/guofei9987/blind_watermark)
(DWT → DCT → SVD → QIM), extended with three things the original lacks:

- **a secret per-block dither** that removes the compressor "dead zones" the
  original is known for: on the test image the plain lattice loses ≈ 22 % of
  its bits at JPEG q32 and q36 while the neighbouring qualities sit near 1 %,
  so those two settings fail and the ones around them pass;
- **a CRC-protected, convolutionally coded payload**, so a damaged or clean
  image reports *not detected* instead of returning garbage;
- **template-matching recovery** of crop/scale attacks against the original.

A second signal, the **screen watermark**, marks the *page* instead of a file:
one 256×256 tile, one to two grey levels deep, repeated over the viewport. It
puts a four-byte id into every screenshot of the page, and the id can still
be read after the screenshot is cropped, downscaled or saved as JPEG.

```
pixel in ──► YUV ──► Haar DWT (LL) ──► 4×4 DCT ──► key-shuffled SVD
                                                     │
                             dithered QIM on s0, s1 ◄┘  ◄── coded payload bits
                                                     │
pixel out ◄── YUV ◄── inverse DWT ◄── inverse DCT ◄──┘
```

## At a glance

| | |
|---|---|
| Core algorithm | `veilmark-core` — zero dependencies, `#![forbid(unsafe_code)]`; numeric kernels pinned against reference values, format rules tested bit by bit |
| Browser | `veilmark-wasm` → the `veilmark` npm package (ESM / CJS / single-file IIFE / Worker) |
| CLI | `veilmark`: `embed`, `extract`, `screen-tile`, `screen-extract`, `attack`, `robustness`, `recover`, `bench`, `inspect`, `sweep`, `gen` |
| Performance (Node 24, single thread) | 1920×1080: embed ≈ 100 ms, extract ≈ 70 ms; 320×240: ≈ 4 ms / 3 ms |
| wasm size | ≈ 180 KB raw, ≈ 78 KB gzip |
| Requirements | WebAssembly + ES2020 in the browser; Node ≥ 18 for the npm package; Rust 1.92 (pinned) to build from source — the published crates support 1.84+ |

## Embedding in a frontend

The frontend **embeds** image watermarks; the CLI is the authoritative
reader. A **screenshot** of a page can also be read in the browser
(`screenProbeBlob`). Nothing to configure on the server: the seeds travel
with your application configuration.

### Bundler projects (Vite, webpack, Rollup, Vue, React, Svelte, …)

```ts
import { init, createVeilMark, embedBlob, extractBlob } from 'veilmark';

await init();                                    // loads the .wasm next to the JS
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });

// Any Blob / File the browser can decode as an image
const marked: Blob = await embedBlob(file, wm, 'id-0000001|id-000000000');

// Later, to verify (optional in the browser):
const result = await extractBlob(marked, wm);
console.log(result.text);                        // 'id-0000001|id-000000000'
```

Canvas helpers work on `HTMLCanvasElement` / `OffscreenCanvas`:

```ts
import { embedCanvas } from 'veilmark';
embedCanvas(canvas, wm, payload);                // reads ImageData, embeds, puts it back
```

### Traditional pages (`<script>` tag, no build step)

```html
<script src="veilmark/dist/veilmark.iife.js"></script>
<script>
  (async () => {
    await VeilMark.init();                      // wasm is inlined in this build
    const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
    const imageData = await VeilMark.embedImage(document.querySelector('img'), wm, 'id-0000001');
  })();
</script>
```

### Off the main thread (recommended for ≥ 1080p)

```ts
// `createWorker` comes from the root entry; `imageDataToRgba` reinterprets
// the clamped array as bytes (a Uint8ClampedArray is not a Uint8Array).
import { createWorker, embedInWorker, imageDataToRgba } from 'veilmark';
const worker = createWorker();
const rgba = await embedInWorker(worker, imageDataToRgba(imageData), width, height,
                                 'id-0000001', [1234, 5678]);
```

Requirements and caveats: WebAssembly + ES2020; `crossorigin="anonymous"` on
images from other origins (otherwise the canvas is tainted and its pixels are
unreadable); CSP needs `'wasm-unsafe-eval'`. Details: [web/README.md](web/README.md)
and [docs/integration.md](docs/integration.md).

### Choosing the payload

Use an **opaque identifier**, never personal data. Shorter is more robust:
8 bytes repeat 19× per channel on a 640×480 image. A 256-byte payload needs
520×520 to fit at all (4220 coded bits) and repeats only 1.1× at 640×480, so
it survives far less. `veilmark inspect --size WxH` prints the limits for
any size.

The seeds are **not passwords**: they live in the client bundle. See
[docs/security-model.md](docs/security-model.md).

### Screen watermark: mark the whole page

To mark the page itself, repeat one tile over the viewport. It is one to two
grey levels deep and multiplied into the pixels, so it is hard to see on
flat, light backgrounds:

```ts
import { init, packScreenId, screenTileBlob } from 'veilmark';

await init();
const url = URL.createObjectURL(
  await screenTileBlob(packScreenId('123456'), { blockSeed: 1234, payloadSeed: 5678 }));

const overlay = document.createElement('div');
Object.assign(overlay.style, {
  position: 'fixed', inset: '0', zIndex: String(Number.MAX_SAFE_INTEGER),
  pointerEvents: 'none', mixBlendMode: 'multiply',
  backgroundImage: `url("${url}")`, backgroundRepeat: 'repeat',
  backgroundSize: '256px 256px', imageRendering: 'pixelated',
});
document.body.append(overlay);
```

The tile carries an **id of at most four bytes** (`packScreenId`: up to eight
decimal digits, two per byte) — text needs the image watermark. It reads on
flat, light background only.

Read a screenshot back in the browser with the same `ScreenReader` as the CLI
(`canvas` / `image` / `url` wrappers exist too):

```ts
import { screenProbeBlob } from 'veilmark';

const read = await screenProbeBlob(file, { blockSeed: 1234, payloadSeed: 5678 });
if (read.detected) {
  read.payloadHex;   // '00123456' — display it as-is
  read.tilePx;       // 256, 384, 512 … the period found
  read.pilotZ;       // > 8 clean, ≈ 4 damaged
} else {
  read.flatCoverage; // how much of the page was readable
  read.tried;        // why nothing decoded: every period folded
}
```

A miss is **not** an error. Pass `tilePx: 256 × scale` when the scale is known
(`384` at 1.5×, `512` at 2×) to skip the search. The call is synchronous and
cannot be interrupted inside wasm: run it in a Worker and cancel by
terminating it. With an unknown period, a screenshot that was **resized**
after capture — or any miss — runs the full search (about 400 folds) and can
take tens of seconds (15–27 s measured in Chrome for 1536×864–1920×1080).
Measurements: [docs/adr/0005-screen-reader-in-wasm.md](docs/adr/0005-screen-reader-in-wasm.md).

## Reading it back (CLI)

```console
$ veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
id-0000001|id-000000000
class=S32 bytes=23 ber=0.0000 confidence=0.825 crc=true
```

Exit status `3` means *not detected* (wrong keys, clean image, or destroyed
watermark). The confidence value should be recorded alongside the payload.

If the image was cropped or scaled, give the original:

```console
$ veilmark recover --original original.png -i copy.png -o restored.png
estimate: x=128 y=96 w=384 h=288 scale=0.8000 score=0.987 (412 ms)
restored 640x480 → restored.png
$ veilmark extract -i restored.png --block-seed 1234 --payload-seed 5678
```

A screenshot of a page with the screen watermark is read with another command,
which finds the tile's crop and scale on its own:

```console
$ veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678
00123456
pilot_z=21.40 tile_px=384.00 flat=0.590 folds=3 (511 ms) confidence=0.420 origin=(0,0) ber=0.0000
```

Build it from source:

```console
cargo install --locked --path crates/veilmark-cli
```

`veilmark screen-tile` renders the tile as a PNG file. `veilmark attack`
chains attacks and extraction in one go; `veilmark robustness` runs the full
matrix below and can compare the dither against the plain lattice
(`--compare-plain`); `veilmark sweep` prints the JPEG error-rate curve and
`veilmark inspect` the capacity table. Full reference: [docs/usage.md](docs/usage.md).

## What it survives

Measured with `veilmark robustness -i original.png --payload "…"
--compare-plain` on the 640×480 synthetic test image, 18-byte payload,
standard strength, with the CLI's default seeds (the numbers are regenerated
by the command; this table is one captured run):

| attack | dithered (VeilMark) | undithered (original lattice) |
|---|---|---|
| clean | ok (0.84) | ok (0.84) |
| JPEG q = 90 / 75 / 60 / 50 / 40 | ok | ok |
| JPEG q = 30, 20 | **not detected** | **not detected** |
| resize ×0.8 / ×0.6 / ×0.5, no recovery | **not detected** | **not detected** |
| brightness ×0.9 / ×0.7 | ok (0.87) / ok (0.80) | **not detected** |
| brightness ×1.1 (highlights clip) | **not detected** | **not detected** |
| greyscale (BT.601) | ok (0.84) | ok (0.84) |
| salt & pepper 1 % | ok (0.76) | ok (0.76) |
| occlusion 3 blocks × 15 % | ok (0.78) | ok (0.77) |
| rotate 45° and back | ok (0.48) | ok (0.52) |
| crop 10 % border, padded back | ok (0.54) | ok (0.52) |
| crop 10 % height only / width only, padded back | ok (0.67) / ok (0.67) | ok (0.65) / ok (0.66) |
| crop 10 % + scale ×0.80 → `recover` (ncc 0.99) | ok (0.38) | – |
| crop 10 % + scale ×1.25 → `recover` (ncc 0.99) | ok (0.44) | – |

`ok (c)` = payload recovered, `c` = confidence. The undithered column is the
plain lattice without the brightness retry. Quality floors by strength:
standard decodes from JPEG q ≥ 33 (q ≥ 30 with an 8-byte payload), strong from
q ≥ 24; the light preset decodes from q ≥ 45 at 18 bytes (non-monotonic
below). The JPEG sweep, the dead zone and the screen watermark's envelope are
tabulated in [docs/robustness.md](docs/robustness.md).

Honest limits: **no** survival of resize/crop/rotation *without* recovery
against the original; **no** survival of JPEG below the quality floor (q < 33
at standard, q < 24 at strong) or of photography of a screen; **no**
protection against a modified client. The watermark is leak tracing, not
access control — see [docs/security-model.md](docs/security-model.md).

## Repository layout

```
crates/
  veilmark-core/     algorithm, format, unit tests        (no dependencies)
  veilmark-wasm/     wasm-bindgen bindings                (wasm-bindgen only)
  veilmark-recover/  crop/scale template matching         (no dependencies)
  veilmark-attacks/  JPEG/resize/crop/brightness/…        (image crate)
  veilmark-cli/      the `veilmark` binary                (clap, image)
web/                 the `veilmark` JS/TS package + build + smoke test
examples/            vanilla script tag, Vite + Vue, Vite + React, Worker demo
docs/                format specification, security model, robustness, ADRs
GLOSSARY.md          canonical terms
```

## Build and test

```console
cargo test --workspace --release                       # native
cargo test -p veilmark-wasm --target wasm32-unknown-unknown   # wasm (Node runner)
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
cd web && npm install && npm run build && npm test
cargo run --release -p veilmark-cli -- gen -o t.png && \
cargo run --release -p veilmark-cli -- inspect --input t.png
```

`scripts/build-wasm.sh` / `.ps1` wrap the wasm-pack step. The
`parallel` feature (default for the CLI) spreads block processing over native
threads; the wasm build is single-threaded.

## Documentation

| Document | Read it to |
|---|---|
| **[docs/user/](docs/user/README.md)** | **start here to use VeilMark** — quickstart, embedding recipes, verification workflow, limits and FAQ (no implementation details) |
| [docs/integration.md](docs/integration.md) | **add watermarking to a frontend** — ESM/CJS/IIFE/Worker, React/Vue recipes, CORS/CSP, error codes, performance |
| [docs/usage.md](docs/usage.md) | **use the tool** — every parameter, capacity table, text and bitmap watermarks, full CLI reference, troubleshooting |
| [docs/format.md](docs/format.md) | normative format specification (write your own decoder) |
| [docs/robustness.md](docs/robustness.md) | the measured robustness envelope and its limits |
| [docs/security-model.md](docs/security-model.md) | what this does and does not protect against |
| [docs/adr/](docs/adr/README.md) | why the format is what it is |
| [docs/development.md](docs/development.md) | work on the code — module map, invariants, test layers, how to change the format |
| [GLOSSARY.md](GLOSSARY.md) | canonical terms |
| [docs/zh/](docs/zh/) · [README.zh-CN.md](README.zh-CN.md) | 中文文档 |

Text and bitmap payloads: a payload is 1–256 **bytes** — a UTF-8 string
("text watermark") or any bytes; for an **image watermark**, pack a 1-bit
bitmap (`packBitmap` / `unpackBitmap`, up to 2 048 pixels). Details:
[docs/usage.md](docs/usage.md).

## Contributing

Bug reports and pull requests are welcome — [CONTRIBUTING.md](CONTRIBUTING.md)
explains the build, the test layers, the changeset every user-visible change
needs, and how format changes are recorded.

## License

[MIT](LICENSE). The algorithm originates from `blind_watermark` (MIT, © 2019
郭飞); see [NOTICE](NOTICE).
