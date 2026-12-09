# VeilMark user guide

VeilMark hides a short identifier inside an image so that it can be read back
later, after the image has been saved, re-compressed, cropped or scaled. It
runs in the browser (WebAssembly, no server) and ships a CLI for reading
watermarks back.

**What it is for:** marking images with an opaque id, so that a copy can be
traced back to it.
**What it is not:** access control, DRM, or proof of ownership.
The keys live in your client bundle.

## 5-minute quickstart

### Browser (bundler)

```console
npm install veilmark
```

```ts
import { init, createVeilMark, embedBlob, extractBlob } from 'veilmark';

await init();                                                   // once
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });

const marked = await embedBlob(file, wm, 'id-0000001|id-0001');  // PNG Blob
const result = await extractBlob(marked, wm);
console.log(result.text, result.confidence);                     // 0.82
```

### Browser (no build step)

```html
<script src="veilmark.iife.js"></script>
<script>
  (async () => {
    await VeilMark.init();                       // wasm is inlined
    const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
    const out = await VeilMark.embedBlob(file, wm, 'id-0000001');
  })();
</script>
```

The IIFE build works from `file://` because it fetches nothing.

### Command line

```console
cargo install veilmark-cli                           # installs the `veilmark` binary

veilmark embed   -i original.png -o marked.png \
  --payload "id-0000001|id-0001" --block-seed 1234 --payload-seed 5678
veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
```

To mark **screenshots** of a page rather than files, the page repeats a
hard-to-see tile instead (`screenTileBlob`); a screenshot is read back with
`veilmark screen-extract -i screenshot.jpg …`, or in the browser with
`screenProbeBlob`.

## The three rules

1. **Keep `blockSeed` and `payloadSeed`.** Extraction without the exact pair
   reports "not detected". When you change them, keep the record of which
   pair was used when on your server.
2. **Keep the payload short.** 8–32 bytes is comfortable; 256 bytes is the
   hard maximum and survives much less. Prefer an id, not a sentence.
3. **Export PNG when you can.** A JPEG at quality 20 destroys the watermark;
   at quality ≥ 32 it usually survives.

## Where to go next

| Document | Read it when |
|---|---|
| [embedding.md](embedding.md) | you are integrating the browser package (React, Vue, plain HTML, Worker) |
| [verification.md](verification.md) | you have an image and need to read the payload back |
| [limits.md](limits.md) | you need to know what survives what, and what to promise |
| [FAQ](#faq) | capacity, CORS, alpha, false positives |

## FAQ

**How many bytes fit?** `maxPayloadLen(width, height)` returns the answer for
a given image; `minImageSize(bytes)` the smallest image for a payload. On
640×480 an 8-byte payload repeats 19× per channel; 256 bytes barely fits and
is fragile. `veilmark inspect --size WxH` prints the whole table.

**Is the watermark visible?** Mean pixel change is ≈1.5/255 (PSNR ≈40 dB).
On large flat white areas a faint 8-pixel grid can be visible; add texture or
use the `light` strength.

**Can it be removed?** Yes: crop and re-scale the image beyond recovery, or
paint over the marked area. This is leak *tracing*, not copy protection.

**Are the seeds secret?** No. They live in your JavaScript bundle. Treat
seeds and payload as public.

**What if the image is clean?** You get `E_NOT_DETECTED` (or exit code 3 from
the CLI). A clean image never decodes by accident: the payload carries a
checksum and the decoder verifies it.

**Does it support image (logo) watermarks?** Yes, as a 1-bit bitmap up to
2048 pixels (`packBitmap`). The original Python project allows larger logos;
the trade-off is explained in [limits.md](limits.md).

**Does it work offline?** Yes. No requests after the wasm has loaded.

**Can it mark a whole page?** Yes: the *screen watermark*. The page repeats
one 256×256 tile over the viewport — one to two grey levels deep, hard to
see on flat light background — and `veilmark screen-extract` reads a 4-byte
id back from a screenshot that was cropped, downscaled and JPEG-compressed.
The id is packed with `packScreenId` (up to eight decimal digits). It reads
only where the page is flat and light. Start in
[embedding.md](embedding.md#whole-page-the-screen-watermark); what survives
is in [limits.md](limits.md#screenshots-the-screen-watermark).

**Can it read a screenshot in the browser?** Yes, since 0.3.0:
`screenProbeBlob` (and the canvas / image / URL wrappers) run the same
reader as the CLI. A miss returns `detected: false` instead of throwing. The
call is synchronous and can be slow, so put it in a Worker.
