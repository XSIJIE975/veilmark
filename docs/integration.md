# Frontend integration guide

VeilMark embeds in any web stack: ESM for bundlers, CJS for Node, and a
single-file IIFE for plain `<script>` pages. There is nothing to configure on
a server, and no network call after the wasm has loaded.

## Pick your build

| Build | File | Use it for | Loads wasm by |
|---|---|---|---|
| ESM | `dist/index.mjs` | Vite, webpack, Rollup, esbuild, Nuxt, SvelteKit, Astro (client) | `fetch` of the sibling `.wasm` (bundlers emit it) or `init({ wasmUrl })` |
| CJS | `dist/index.cjs` | Node (SSR, image pipelines, tests) | `fs.readFileSync` + `initSync` |
| IIFE | `dist/veilmark.iife.js` | `<script>` tags, jQuery-era pages, `file://`, CDNs | **inline base64**, no request |
| Worker | `dist/worker.mjs` | off-main-thread embedding | `fetch` (URL form) or inline (Blob form) |

Sizes (gzip, approximate): wasm ≈ 78.3 KB · `index.mjs` ≈ 10.1 KB · worker ≈ 4.2 KB · IIFE
with inline wasm ≈ 111.4 KB.

## The four steps

```ts
import { init, createVeilMark, embedBlob } from 'veilmark';

await init();                                                 // 1. once
const wm = createVeilMark({                                   // 2. engine
  blockSeed: 1234,
  payloadSeed: 5678,
  strength: 'standard',                                       // optional
});
const marked = await embedBlob(file, wm, 'id-0000001|id-0001'); // 3. embed
// 4. keep the record of what each payload stands for on the server
```

`init()` is idempotent; concurrent calls share one promise; a failed load can
be retried. The IIFE build initialises automatically at load.

## Parameters, once more

| Name | Required | Notes |
|---|---|---|
| `blockSeed`, `payloadSeed` | yes | integers in `[0, 2³²−1]`. When you change them, store which pair was used when on the server. They are **not secrets** — see `docs/security-model.md`. |
| `strength` | no | `'light'`, `'standard'` (default), `'strong'`, or `{ d1, d2 }`. Bigger survives more JPEG but is more visible. Not a key: both sides should agree, though another setting may still decode with lower confidence. |
| payload | yes | string (UTF-8, ≤ 256 **bytes**) or `Uint8Array`; a packed bitmap for image watermarks. |

`maxPayloadLen(w, h)` tells you the byte budget for an image;
`minImageSize(bytes)` the smallest image that holds a given payload.

## Cookbook

### `<input type="file">` → watermarked download

```ts
const file = input.files?.[0];
if (!file) return;
const marked = await embedBlob(file, wm, payload, { type: 'image/png' });
const url = URL.createObjectURL(marked);
downloadLink.href = url;
downloadLink.download = 'watermarked.png';
```

### Preview image element

```ts
const imageData = await embedImage(imgElement, wm, payload);
const canvas = document.createElement('canvas');
canvas.width = imageData.width;
canvas.height = imageData.height;
canvas.getContext('2d')!.putImageData(imageData, 0, 0);
preview.replaceChildren(canvas);
```

### Canvas (in place)

```ts
embedCanvas(canvas, wm, payload);          // reads, embeds, writes back
const blob = await new Promise<Blob>((r) => canvas.toBlob((b) => r(b!), 'image/png'));
```

### Remote image (CORS!)

```ts
const marked = await embedUrl(imageUrl, wm, payload);   // fetch(url, { mode: 'cors' })
```

The server must send `Access-Control-Allow-Origin`; otherwise the canvas is
tainted and the pixels cannot be read. For `<img>` elements used with
`embedImage`, add `crossorigin="anonymous"`.

### Worker (recommended ≥ 1080p)

```ts
import { createWorker, embedInWorker, extractInWorker, imageDataToRgba } from 'veilmark';

const worker = createWorker();                       // URL form; falls back to Blob
const rgba = await embedInWorker(worker, imageDataToRgba(imageData), imageData.width, imageData.height,
                                 payload, [1234, 5678], 'standard');
// `imageData.data` is transferred (detached) by default; pass { transfer: false } to keep it.

const result = await extractInWorker(worker, rgba, w, h, [1234, 5678], 'standard');
worker.terminate();
```

For bundlers that cannot resolve `new URL('./worker', import.meta.url)`, use
`createWorker({ inline: true })` — it builds the worker from an inlined
source string (and needs `wasmUrl` only if the worker should fetch the wasm
from a non-default location).

### React

```tsx
import { useEffect, useRef, useState } from 'react';
import { init, createVeilMark, embedBlob, getErrorCode } from 'veilmark';

export function useVeilMark(blockSeed: number, payloadSeed: number) {
  const engine = useRef<ReturnType<typeof createVeilMark>>();
  const [ready, setReady] = useState(false);
  useEffect(() => {
    let alive = true;
    init().then(() => {
      engine.current = createVeilMark({ blockSeed, payloadSeed });
      if (alive) setReady(true);
    });
    return () => { alive = false; };
  }, [blockSeed, payloadSeed]);

  const embed = async (file: File, payload: string) => {
    if (!engine.current) throw new Error('E_NOT_READY: veilmark is still initialising');
    try { return await embedBlob(file, engine.current, payload); }
    catch (err) { throw new Error(`embed failed (${getErrorCode(err) ?? 'unknown'})`, { cause: err }); }
  };
  return { ready, embed };
}
```

Keep `await init()` in one place (module scope or a provider); it is idempotent,
so calling it from several components is harmless.

### Vue 3

```ts
// composables/useVeilMark.ts
import { ref, shallowRef } from 'vue';
import { init, createVeilMark, embedBlob } from 'veilmark';

export function useVeilMark(blockSeed: number, payloadSeed: number) {
  const ready = ref(false);
  const engine = shallowRef<ReturnType<typeof createVeilMark>>();
  const start = init().then(() => {
    engine.value = createVeilMark({ blockSeed, payloadSeed });
    ready.value = true;
  });
  const embed = async (file: File, payload: string) => {
    await start;
    return embedBlob(file, engine.value!, payload);
  };
  return { ready, embed };
}
```

### Plain HTML (no build)

```html
<script src="./veilmark.iife.js"></script>
<img id="photo" src="./photo.png">
<script>
  document.getElementById('photo').addEventListener('load', async (e) => {
    const imageData = await VeilMark.embedImage(e.target, VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 }), 'id-0000001');
    document.querySelector('canvas').getContext('2d').putImageData(imageData, 0, 0);
  });
</script>
```

The IIFE needs `atob` (all browsers) and WebAssembly. It works from `file://`
because nothing is fetched.

### Mark the whole page (screen watermark)

Not an embed call. One 256×256 tile, repeated over the viewport as a fixed
overlay that multiplies into the page, puts a four-byte id into every
screenshot of the page. One tile per id:

```ts
import { init, packScreenId, screenTileBlob } from 'veilmark';

await init();
const blob = await screenTileBlob(packScreenId('123456'), { blockSeed: 1234, payloadSeed: 5678 });

const overlay = document.createElement('div');
Object.assign(overlay.style, {
  position: 'fixed', inset: '0', pointerEvents: 'none',
  zIndex: String(Number.MAX_SAFE_INTEGER),
  mixBlendMode: 'multiply',                          // multiplies INTO the page's pixels
  backgroundImage: `url("${URL.createObjectURL(blob)}")`,
  backgroundRepeat: 'repeat', backgroundSize: '256px 256px', imageRendering: 'pixelated',
});
document.body.append(overlay);
```

- Nothing runs afterwards: the overlay is one composited element that the
  browser does not re-render with the page.
- `packScreenId` takes 1–8 decimal digits and packs two per byte; any
  `Uint8Array` of 1–4 bytes works as well. More is `E_PAYLOAD`; text does
  not fit.
- The tile is one to two grey levels deep and reads only where the page is
  flat and light. A page without such background carries nothing to read.
- Read a screenshot back with `veilmark screen-extract -i shot.jpg
  --block-seed … --payload-seed …`, or in the browser with `screenProbeBlob`
  (the same reader; a miss is not an error):

  ```ts
  import { screenProbeBlob } from 'veilmark';

  const read = await screenProbeBlob(file, { blockSeed: 1234, payloadSeed: 5678 });
  if (read.detected) console.log(read.payloadHex, read.tilePx, read.pilotZ);
  else console.log('no watermark', read.flatCoverage, read.tried);
  ```

  Pass `tilePx: 256 × scale` when the scale is known. Put the call in a Web
  Worker: the wasm read is synchronous, and a resized screenshot — or any miss
  with an unknown period — can take tens of seconds (≈ 400 folds). Cancel by
  terminating the worker. See `docs/adr/0005-screen-reader-in-wasm.md` for the
  measurements.
- The format is in `docs/format.md` (Part II), the reasoning in
  `docs/adr/0004-screen-watermark.md`, what survives in `docs/user/limits.md`.

## Where to embed

| Surface | Call | Cost |
|---|---|---|
| One image | `embedImage` / `embedCanvas` | one full-image pass |
| An image as a file or URL | `embedBlob` / `embedUrl` | same |
| Every image on a page | intercept at your data layer (the component that owns the `<img src>`) and embed before setting `src`; per-image cost grows with area | 1080p ≈ 100 ms each, so batch in a Worker |
| Every **screenshot** of the page | repeat the screen tile as an overlay (`screenTileBlob`) | one small tile per id; nothing per frame |
| Whole-page rasterisation (text included) | out of scope of this library: rasterise with html2canvas/snapdom first, then `embedCanvas` | loses text selection, SEO, accessibility |

Prefer embedding **when the image is exported or prepared for preview**
rather than replacing the live DOM.

## Error handling

All failures are `Error` objects whose message starts with a stable code.
`getErrorCode(err)` extracts it.

| Code | Meaning | What to do |
|---|---|---|
| `E_NOT_DETECTED` | No valid watermark (clean image, wrong seeds/strength, destroyed) | Not an exception condition for the *embedder*; in verification UI show "no watermark found" |
| `E_IMAGE_TOO_SMALL` | Image below the smallest class | Choose a bigger image or accept no watermark |
| `E_PAYLOAD` | Empty, too large for this image, invalid bitmap, or more than 4 bytes for the screen tile | Shorten the payload / pack a smaller bitmap / `packScreenId` |
| `E_STRENGTH` | Invalid `d1`/`d2` | Use a preset |
| `E_TILE_PERIOD` | `tilePx` outside 96..=768 (`256 × scale`) | Pass the right period or omit it to search |
| `E_BUFFER_LENGTH` / `E_EMPTY_IMAGE` / `E_IMAGE_TOO_LARGE` | Bad call (wrong buffer size, zero dims, > 2²⁶ px for an image, > 2²⁴ px for a screenshot) | Fix the call site |
| anything else | A bug | Report with the browser version and input size |

Embedding can be skipped for images that are too small — treat `E_IMAGE_TOO_SMALL`
as "nothing to protect here" rather than a fatal error.

## Browser constraints

- **Same-origin / CORS** for reading pixels (`crossorigin="anonymous"` on
  `<img>`, CORS headers on the server).
- **CSP**: `script-src` must allow `'wasm-unsafe-eval'`; the IIFE additionally
  needs `'unsafe-inline'` if you inline the script.
- **Alpha** is preserved (the watermark lives in RGB; alpha is copied through).
- **EXIF orientation** is applied by `createImageBitmap`, so the pixels you
  watermark are the ones the user sees.
- **Memory**: RGBA for 1080p is 8.3 MB; the in-place API keeps one buffer.
  wasm32 caps at 4 GB, `MAX_PIXELS` at 2²⁶ (≈ 8192×8192).
- **Safari**: WebAssembly and OffscreenCanvas are available in current
  versions; the IIFE path (inline wasm, no Worker) has the widest support.

## Verifying a watermark

In the browser (for a quick check, not as an authoritative read):

```ts
const result = await extractBlob(marked, wm);
if (result.confidence < 0.3) console.warn('weak watermark', result.ber);
console.log(result.payloadHex, result.text);
```

Offline and authoritative: save the file and run
`veilmark extract -i marked.png --block-seed … --payload-seed …` (add
`veilmark recover` — or `veilmark attack --original …` — for geometric attacks). The
browser and the CLI read the same format; the CLI adds recovery and the
robustness matrix.

A **screenshot** of a page that repeats the screen tile is read with
`veilmark screen-extract -i shot.jpg --block-seed … --payload-seed …`, which
prints the four bytes as hex — or in the browser with `screenProbeBlob` /
`screenProbeRgba` (the same reader; a miss returns `detected = false` with
diagnostics instead of throwing).

## Comparing with the Python original

| | `blind_watermark` (Python) | VeilMark |
|---|---|---|
| Embedding | server or desktop | **browser** (wasm) or CLI |
| Keys | `password_img`, `password_wm` | `blockSeed`, `payloadSeed` |
| Text watermark | `mode='str'`, needs `wm_shape` at extraction | payload string; length is inside the envelope, nothing to remember |
| Image watermark | `mode='img'`, e.g. 128×128 = 16 384 bits | packed bitmap, **≤ 2 048 bits** (`packBitmap`) |
| Integrity | none — 1 bit error garbles the text | CRC + convolutional code; failures report *not detected* |
| Compressor dead zones | present | removed by the per-block dither |
| Format compatibility | — | **not** wire-compatible: VeilMark images must be read by VeilMark |

If you need to read *existing* images produced by the Python library, keep
using it; VeilMark starts a new, versioned format.
