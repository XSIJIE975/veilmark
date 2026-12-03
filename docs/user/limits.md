# What it survives, and what it does not

All numbers are measured with the CLI on a 640×480 test page with an 18-byte
payload unless stated otherwise. **Your images differ** — run
`veilmark robustness -i your.png --payload …` before promising anything.

## Compression and light editing

| Attack | standard | light | strong |
|---|---|---|---|
| PNG round trip | yes | yes | yes |
| JPEG quality ≥ 32 | yes | — | yes |
| JPEG quality ≥ 24 | no | — | yes |
| Brightness ×0.7 … 0.9 | yes | yes | yes |
| Salt & pepper 1 % | yes | yes | yes |
| Occlusion (3 boxes × 15 %) | yes | yes | yes |
| Rotate 45° then rotate back | yes | yes | yes |

Notes:

- **light** is for maximum invisibility, not for compression. With 18 bytes it
  has no clean quality floor (q38 works, q40–41 can fail, q42 works again).
  Use it with payloads ≤ 8 bytes, or use standard.
- **JPEG ≤ 20**, heavy blur, posterisation and down-scaling below ¼
  resolution are outside the envelope.
- **Brightness > 1.1** on an already bright image clips highlights and can
  destroy the watermark.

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
matching the leaked image inside the original; it needs the original file and
the retained area to still carry enough repeats.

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
logo. If you need bigger logos, use a bigger image — 128×128 needs at least
1456×1456.

## Security boundaries

The seeds are in your client bundle, and anyone can call the extractor. What
that means:

| Threat | Effect |
|---|---|
| Someone re-saves as JPEG q75 | watermark survives |
| Someone crops and re-posts the centre | survives if the original is available to you, otherwise often lost |
| Someone paints over the marked region | that region's signal is gone |
| Someone runs your bundle and reads the seeds | they can read or re-embed; the payload is not confidential |
| Someone claims an image is theirs | a watermark is evidence of *a* marking event, not proof of ownership |

Practical guidance:

- Put an **opaque id** in the payload (a row id, a licence key), never a name
  or an email. Keep the id → person mapping on your server.
- Rotate seeds per tenant or per release window, and log which seed was used
  for which export. An old image then still decodes with the old seed.
- Treat detection as one signal among several; record `confidence`, the seed
  pair, and the file hash.

## Performance

| Where | 640×480 | 1920×1080 |
|---|---|---|
| Browser (wasm, one thread) | ~10 ms embed | ~150 ms embed, ~75 ms extract |
| Native CLI (16 threads) | 20–30 ms | 50–60 ms |
| wasm payload size | — | ~57 KB gzipped |

1080p and above: embed in a Worker so the UI thread stays responsive.
