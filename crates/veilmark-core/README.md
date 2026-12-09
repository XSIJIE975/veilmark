# veilmark-core

Blind watermarking in pure Rust, with **no dependencies**: a payload of up to
256 bytes is spread over the low-frequency sub-band of an image (DWT → DCT →
SVD → dithered QIM, protected by a CRC and a convolutional code) so that it
survives re-compression and light editing. The same crate carries the
**screen watermark**: a 256×256 tile a web page repeats over its viewport, so
that every screenshot of the page carries a four-byte id.

```rust
use veilmark_core::{Keys, Strength, Watermarker};

let wm = Watermarker::new(Keys::new(1234, 5678), Strength::STANDARD)?;
let marked = wm.embed_rgba(&rgba, width, height, b"id-0000001")?;
let report = wm.extract_rgba(&marked, width, height)?;
assert_eq!(report.payload, b"id-0000001");
```

- `Watermarker` — embed and extract the image watermark; the payload needs no
  out-of-band shape or length, the envelope carries both.
- `screen_tile_rgba` / `ScreenReader` — build the screen tile, read a
  screenshot without knowing its crop or scale.
- No `unsafe`, no panics on caller input: every public entry validates and
  returns an `Error` with a stable code.

Part of [VeilMark](https://github.com/XSIJIE975/veilmark), a from-scratch Rust
re-implementation of the algorithm behind
[`blind_watermark`](https://github.com/guofei9987/blind_watermark) (not
wire-compatible with it). Read the [format specification](https://github.com/XSIJIE975/veilmark/blob/main/docs/format.md)
to write an independent decoder, the [robustness envelope](https://github.com/XSIJIE975/veilmark/blob/main/docs/robustness.md)
for what survives what, and the [security model](https://github.com/XSIJIE975/veilmark/blob/main/docs/security-model.md)
before relying on it. License: MIT.
