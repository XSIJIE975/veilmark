# Reading a watermark back

Two ways: in the browser for QA, or with the CLI for anything you may need to
show someone else.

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
has no attack matrix. For a forensic record, use the CLI.

## With the CLI

```console
$ veilmark extract -i leaked.png --block-seed 1234 --payload-seed 5678
user-10086|doc-908
class=S32 bytes=18 ber=0.0000 confidence=0.827 crc=true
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
$ veilmark recover --original original.png -i leaked.png -o restored.png
estimate: x=64 y=48 w=512 h=384 scale=1.0000 score=0.999 (350 ms)
restored 640×480 → restored.png
$ veilmark extract -i restored.png --block-seed 1234 --payload-seed 5678
user-10086|doc-908
```

- `score` is the match quality (NCC). Below 0.5 the estimate is unreliable —
  usually because the leaked image has margins or padding the original lacks.
- Recovery needs the original **at its embedded resolution** and at least
  ~60 % of the image area. A 5× crop cannot be recovered; the blocks that
  carried the payload no longer exist.
- Cost grows with area: 640×480 ≈ 0.25 s, 1080p ≈ 1–2 s, 4K ≈ tens of seconds.
  For very large images, downscale both files by the same factor first.

### Reproducing an attack for court/intake

```console
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.9
veilmark attack -i marked.png -a croponly:0.1 --save leaked.png
veilmark robustness -i original.png --payload "user-10086|doc-908" --compare-plain
veilmark sweep -i original.png --payload "user-10086|doc-908" --jpeg-min 20 --jpeg-max 60
```

`robustness` and `sweep` re-embed the payload into *your* original and measure
what survives, so the numbers apply to your image rather than to a demo page.

### Best effort (damaged images)

```console
veilmark extract -i badly_damaged.png --block-seed 1234 --payload-seed 5678 --best-effort
```

This returns the strongest candidate even when the checksum fails, with
`crc=false` and a warning. It exists to triage: "is there any signal left?".
A clean image also returns bytes here, so **never** record a `crc=false`
payload as a detection, and the exit status stays `3`.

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
| exit 2 | bad call or unreadable file | read the message; it names the real limit |
| works as PNG, fails as JPEG q20 | below the compression floor | ask for the original export, or raise strength next time |
