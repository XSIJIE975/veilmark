# Reading a watermark back

Two ways: in the browser for a quick check, or with the CLI for a record.

## In the browser

```ts
import { init, createVeilMark, extractBlob } from 'veilmark';

await init();
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
const result = await extractBlob(markedFile, wm);

result.text;        // the payload, or undefined if it is not UTF-8
result.payloadHex;  // always available
result.confidence;  // 0…1
```

`confidence` is the mean signal margin. Rough bands on a clean export:

| Confidence | Reading |
|---|---|
| ≥ 0.6 | pristine |
| 0.3–0.6 | real but degraded (recompressed, lightly cropped) |
| 0.1–0.3 | borderline; re-check with the CLI |
| < 0.1 | almost certainly not this watermark |

The browser is convenient but not authoritative: it cannot undo geometry and
has no attack matrix. For an authoritative read, use the CLI.

## With the CLI

```console
$ veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
id-0000001|id-0001
class=S32 bytes=18 ber=0.0000 confidence=0.824 crc=true
```

Exit codes are designed for scripting:

| Exit | Meaning |
|---|---|
| `0` | detected and verified |
| `3` | ran fine, no watermark (wrong keys/strength, clean image, destroyed) |
| `2` | usage or I/O error (bad buffer, image too small, missing file) |

`crc=true` means the payload's checksum validated — the bytes are exactly what
was embedded. `crc=false` only appears with `--best-effort` (see below).

### The image was cropped or scaled

The watermark is tied to the pixel grid. Give the CLI the original image and it
can estimate the geometry, put the content back, and read it:

```console
$ veilmark recover --original original.png -i copy.png -o restored.png
estimate: x=64 y=48 w=512 h=384 scale=1.0000 score=0.999 (350 ms)
restored 640×480 → restored.png
$ veilmark extract -i restored.png --block-seed 1234 --payload-seed 5678
id-0000001|id-0001
```

- `score` is the match quality (NCC). Below 0.5 the estimate is unreliable —
  usually because the image has margins or padding the original lacks.
- Recovery needs the original **at its embedded resolution** and at least
  ~60 % of the image area. A 5× crop cannot be recovered; the blocks that
  carried the payload no longer exist.
- Cost grows with area: 640×480 ≈ 0.25 s, 1080p ≈ 1–2 s, 4K ≈ tens of seconds.
  For very large images, downscale both files by the same factor first.

### Reproducing an attack

```console
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.9
veilmark attack -i marked.png -a croponly:0.1 --save cropped.png
veilmark robustness -i original.png --payload "id-0000001|id-0001" --compare-plain
veilmark sweep -i original.png --payload "id-0000001|id-0001" --jpeg-min 20 --jpeg-max 60
```

`robustness` and `sweep` re-embed the payload into *your* original and measure
what survives, so the numbers apply to your image rather than to a demo page.

### Best effort (damaged images)

```console
veilmark extract -i badly_damaged.png --block-seed 1234 --payload-seed 5678 --best-effort
```

This returns the strongest candidate even when the checksum fails, with
`crc=false` and a warning. It answers one question quickly: "is there any
signal left?".
A clean image also returns bytes here, so **never** record a `crc=false`
payload as a detection, and the exit status stays `3`.

## Reading a screenshot (screen watermark)

A page that repeats the screen tile is read with a different command. It
finds the tile on its own, so the screenshot may be a region, resized and
JPEG-compressed:

```console
$ veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678
00123456
pilot_z=21.40 tile_px=384.00 flat=0.590 folds=3 (511 ms) confidence=0.420 origin=(0,0) ber=0.0000
```

`00123456` is the payload as hex: the id `123456` packed two decimal digits
per byte and zero-padded on the left, so dropping the leading zeros gives the
id back (an id that itself starts with zeros reads back without them — match
on the number). The second line is the record: `tile_px` is the tile period the
screenshot was read at (`256 × scale`), `flat` how much of it was flat and
light enough to read, `folds` how many periods were tried.

- Exit codes are those of `extract`. `--json` prints the same as one object.
- If you know the scale, pass it: `--tile-px 384` for a page captured at 1.5×
  and not resized afterwards. Without it a resized screenshot costs ≈ 9 s
  instead of ≈ 0.5 s.
- A clean screenshot, a page without enough flat light background, or a
  screenshot damaged beyond the envelope gives exit `3` and no payload. What
  survives is tabulated in [limits.md](limits.md).

### In the browser (since 0.3.0)

The same reader is exported by the npm package, so a page can read a
screenshot locally:

```ts
import { screenProbeBlob } from 'veilmark';

const read = await screenProbeBlob(file, { blockSeed: 1234, payloadSeed: 5678 });
if (read.detected) console.log(read.payloadHex, read.tilePx, read.pilotZ);
else console.log('no watermark', read.flatCoverage, read.tried);
```

A miss is `detected: false`, not an exception. `tilePx` can be passed when
the scale is known. The call is synchronous and cannot be interrupted, so run
it in a Web Worker for large screenshots and cancel by terminating the
worker. The CLI stays the reference for a record: it prints the full read and
is the tool the measurements are made with.

## Reading a logo

```ts
const bits = unpackBitmap(result.payload, logoWidth, logoHeight); // 0/1
const image = bitmapToImageData(bits, logoWidth, logoHeight);      // for preview
```

You must know the bitmap dimensions; `bitmapCapacity(w, h)` tells you how many
pixels a given image can hold before you embed.

## If it does not decode

| Symptom | Likely cause | Fix |
|---|---|---|
| exit 3, confidence < 0.1 | no watermark, or different seeds/strength | confirm the pair used at embed time |
| exit 3, confidence 0.2–0.5 | watermark present but damaged | recover geometry, or accept the loss |
| exit 3 after a crop/scale | grid misaligned | `veilmark recover --original …` |
| exit 3 from `screen-extract`, `flat` below 0.2 | too little flat, light background | nothing to read on this page |
| exit 2 | bad call or unreadable file | read the message; it names the real limit |
| works as PNG, fails as JPEG q20 | below the compression floor | ask for the original export, or raise strength next time |
