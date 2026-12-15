---
"veilmark-workspace": minor
---

Format version 2 for neutral content:

- **Per-block chroma gate.** Neutral blocks (greyscale, white backgrounds)
  carry the watermark in the luma plane only, so they no longer get colour
  mottling: a flat grey image goes from ΔE76 3.0 / 36.5 dB to 0.61 / 42.3 dB,
  a document page from 40.1 to 43.0 dB, and a colour photo is unchanged.
- **Near-white cap.** The cap is now `s0 + (255 − luma) · 8` instead of
  `252`, so pure white is no longer darkened: 32.9 dB → 38.7 dB, mean luma
  250.5 → 252.6.
- **Decoder brightness retry.** On a mostly neutral image a failed verified
  read retries inverse brightness factors (0.5–2.0, 0.4 % steps, CRC-gated),
  so a darkened image still decodes. `Watermarker::with_brightness_retry(false)`
  turns it off for measurements.
- **Compatibility:** the decoder accepts version 1 and 2 images; version 1
  decoders reject version 2. Neutral content has one third of the samples
  (white JPEG floor q38 → q32; use about √3 larger dimensions or shorter
  payloads). Full numbers and trade-offs are in ADR-0011 and
  `docs/robustness.md`.
