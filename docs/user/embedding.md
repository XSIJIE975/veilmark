# Embedding in the browser

## Pick a build

| You have | Use | wasm loads by |
|---|---|---|
| Vite, webpack, Rollup, Nuxt, SvelteKit, Astro | `import ... from 'veilmark'` | `fetch` of the bundled `.wasm` |
| Node (SSR, image pipelines, tests) | `require('veilmark')` | `fs` + `initSync` |
| A plain `<script>` page, jQuery, `file://`, CDN | `veilmark.iife.js` | inline base64, no request |
| A big image and a UI thread to protect | `createWorker()` | `fetch` or inline |

PDFs, videos and vector formats are out of scope: VeilMark works on RGBA
pixels, so rasterise first (canvas, `html2canvas`, a PDF renderer) and
watermark the bitmap.

## Setup

```ts
import { init, createVeilMark } from 'veilmark';

await init();                                    // idempotent, retryable
const wm = createVeilMark({
  blockSeed: 1234,      // u32, required
  payloadSeed: 5678,    // u32, required
  strength: 'standard', // optional: light | standard | strong | { d1, d2 }
});
```

- `blockSeed` / `payloadSeed` decide *where* the watermark lives. Both sides
  must use the same pair. They are not secrets.
- `strength` decides *how strongly* it is written. Bigger survives more
  compression and is more visible. Use the same strength to read it back:
  it is not a key, so another preset may still decode, with lower confidence.

## Embedding

| Input | Call | Returns |
|---|---|---|
| `File` / `Blob` | `embedBlob(blob, wm, payload, { type, quality })` | `Promise<Blob>` (PNG by default) |
| `<img>` / `ImageBitmap` | `embedImage(img, wm, payload)` | `Promise<ImageData>` (image untouched) |
| `<canvas>` / `OffscreenCanvas` | `embedCanvas(canvas, wm, payload)` | `ImageData`, canvas is updated in place |
| URL | `embedUrl(url, wm, payload)` | `Promise<Blob>` (subject to CORS) |
| Raw RGBA buffer | `embedRgba(wm, rgba, w, h, payload)` | new `Uint8Array` |

`payload` is a string (UTF-8, 1–256 bytes) or a `Uint8Array`. For a logo use
`packBitmap(width, height, bits)` and pass the result.

```ts
const marked = await embedBlob(file, wm, 'id-0000001|id-0001', {
  type: 'image/png',            // PNG survives more than JPEG
});
download.href = URL.createObjectURL(marked);
```

**Alpha is preserved**: the watermark is written into RGB, the alpha channel
is copied through unchanged.

## Framework recipes

### React

```tsx
import { useEffect, useRef, useState } from 'react';
import { init, createVeilMark, embedBlob } from 'veilmark';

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
  return { ready, embed: (file: Blob, payload: string) => embedBlob(file, engine.current!, payload) };
}
```

Call `await init()` in one place (module scope or a provider); it is
idempotent, so several components calling it is harmless.

### Vue 3

```ts
import { ref, shallowRef } from 'vue';
import { init, createVeilMark, embedBlob } from 'veilmark';

export function useVeilMark(blockSeed: number, payloadSeed: number) {
  const ready = ref(false);
  const engine = shallowRef<ReturnType<typeof createVeilMark>>();
  const start = init().then(() => {
    engine.value = createVeilMark({ blockSeed, payloadSeed });
    ready.value = true;
  });
  return { ready, embed: async (f: Blob, p: string) => { await start; return embedBlob(f, engine.value!, p); } };
}
```

### Worker (recommended for ≥ 1080p)

```ts
import { createWorker, embedInWorker, extractInWorker, imageDataToRgba } from 'veilmark';

const worker = createWorker();
const rgba = await embedInWorker(worker, imageDataToRgba(imageData), width, height,
                                 'id-0000001', [1234, 5678], 'standard');
// The input buffer is transferred (detached) by default; pass { transfer: false } to keep it.
const result = await extractInWorker(worker, rgba, width, height, [1234, 5678], 'standard');
worker.terminate();
```

`imageData.data` is a `Uint8ClampedArray`, not a `Uint8Array`; convert it with
`imageDataToRgba` (zero-copy view). In CJS/IIFE builds `import.meta.url` does
not exist, so `createWorker({ inline: true })` needs an explicit `wasmUrl`.

### Whole page: the screen watermark

The image watermark marks a file. To mark the **page itself**, repeat one
256×256 tile over the viewport. It is one to two grey levels deep — hard to
see on flat, light backgrounds — and it is multiplied into the pixels, so a
screenshot of the page carries the id, even after it is cropped, downscaled
and JPEG-compressed.

```ts
import { init, packScreenId, screenTileBlob } from 'veilmark';

await init();
const id = packScreenId('123456');                       // 1..=8 digits → 4 bytes
const blob = await screenTileBlob(id, { blockSeed: 1234, payloadSeed: 5678 });
const url = URL.createObjectURL(blob);                   // keep it; revoke it with the overlay

const overlay = document.createElement('div');
Object.assign(overlay.style, {
  position: 'fixed', inset: '0', zIndex: String(Number.MAX_SAFE_INTEGER),
  pointerEvents: 'none', mixBlendMode: 'multiply',       // composes INTO the pixels
  backgroundImage: `url("${url}")`, backgroundRepeat: 'repeat',
  backgroundSize: '256px 256px', imageRendering: 'pixelated',
});
document.body.append(overlay);
```

- Build the tile once per id and cache it; it is a pure function of the id
  and the seeds. It takes a few ms, so a Worker is optional.
- `packScreenId` throws a `RangeError` for anything but 1–8 decimal digits;
  any `Uint8Array` of 1–4 bytes is accepted as well. Text does not fit.
- To change the id: remove the overlay, revoke the URL, build the next tile.
- Reading a screenshot back works in the browser (`screenProbeBlob`, a miss
  is not an error) and with the CLI: [verification.md](verification.md#reading-a-screenshot-screen-watermark).

## Choosing what to watermark

| Surface | How | Notes |
|---|---|---|
| One image | embed before it is saved or shown | one full-image pass |
| Every image on a page | intercept where `<img src>` is set | cost grows with area; batch in a Worker |
| A whole page (text included) | rasterise first, then `embedCanvas` | loses text selection, SEO, accessibility |
| Every **screenshot** of the page | repeat the screen tile as an overlay | a 4-byte id; reads on flat, light background only; nothing on the main thread |

Prefer embedding **when the file is produced**, not by replacing the live DOM.

## Errors

Failures are `Error` objects. `getErrorCode(err)` returns a stable code.

| Code | Meaning | What to do |
|---|---|---|
| `E_NOT_DETECTED` | no valid watermark | verification UI: "no watermark found" — not a crash |
| `E_IMAGE_TOO_SMALL` | image below the smallest payload | skip it, or use a bigger image |
| `E_IMAGE_TOO_LARGE` | more than 2²⁶ pixels | downscale first |
| `E_PAYLOAD` | empty, too long for this image, bad bitmap — or more than 4 bytes for the screen tile | shorten it / shrink the bitmap / `packScreenId` |
| `E_STRENGTH` | invalid steps, or embedding with steps below 8/4 | use a preset |
| `E_BUFFER_LENGTH` / `E_EMPTY_IMAGE` | wrong buffer length / zero dimensions | fix the call |

Bad arguments to the JS wrapper throw `RangeError` with a message starting
`veilmark:` (for example a non-integer seed). Those are programming errors, not
watermark outcomes.

## Browser constraints

- **CORS**: reading pixels needs `crossorigin="anonymous"` and
  `Access-Control-Allow-Origin`; otherwise the canvas is tainted.
- **CSP**: `script-src` must allow `'wasm-unsafe-eval'`; an inline IIFE tag
  also needs `'unsafe-inline'`.
- **EXIF**: `createImageBitmap` applies orientation, so you watermark the
  pixels the user actually sees.
- **Memory**: 1080p RGBA is 8.3 MB; the in-place API keeps one buffer.
