# 0011 — Neutral-content format: per-block chroma gate, white cap, brightness retry

- **Status**: accepted
- **Date**: 2026-12-15
- **Supersedes**: ADR-0001, format behaviour for neutral content (the single-format decision stands; this changes the format version)

## Context

Version 1 embedded the watermark in Y, U and V of every block and averaged
the three planes at extraction. On neutral content (greyscale images, white
page backgrounds, UI themes) the U/V planes are flat at 127.5, so the QIM
there produced visible colour mottling: measured on a flat grey image, ΔE76
mean 3.0 / max 12, PSNR 36.5 dB. The near-white cap also forced white blocks
down by ≈ 4.5 levels (pure white PSNR 32.9 dB). These are the commonest
backgrounds in system-wide embedding, so the issue is a requirement, not a
cosmetic.

Alternatives considered:

- **Lower the chroma step.** With equal-weight averaging a smaller chroma
  step was worse, not better: the JPEG floor fell from q32 to q46 at 0.5×
  because the shorter-step chroma planes only added noise. Rejected.
- **Luma-only everywhere.** Removes chroma redundancy on colour images and
  loses brightness robustness on all content. Rejected.
- **Near-white s1-only embedding (zero-mean AC).** Pure-white PSNR rose to
  47.8 dB, but flat white blocks failed to decode and the page JPEG floor
  fell to q75. Rejected.
- **Brightness-invariant normalised QIM.** Promising, but a larger redesign
  of the lattice; deferred.

## Decision

Format version 2 (`payload::VERSION = 2`; the decoder still accepts version 1
images):

1. **Per-block chroma gate.** For each 4×4 LL block compute
   `energy = max(|U_LL − 255|, |V_LL − 255|)` over its 16 samples of both
   chroma planes (a neutral block has U = V = 127.5, so its LL samples are
   all 255). Blocks with `energy > 12` are coloured and get U and V
   embedded; neutral blocks (`≤ 12`) get only Y embedded, leaving U and V
   untouched. Extraction applies the same gate on the received image per
   block: average the Y/U/V soft values where `energy > 12`, otherwise use
   the Y soft value alone.
2. **Near-white cap.** `cap = s0 + (255 − luma) · 8` for `luma > 236`
   (was `252`), so a pure-white block's mean is no longer pushed down by
   the cap.
3. **Decoder brightness retry.** After a failed verified read on a mostly
   neutral image (at least half the blocks neutral), compute the Y block
   singular values once and scan inverse brightness factors over `[0.5,
   2.0]` in 0.4 % steps. If the scan peak (mean `|soft|`) is ≥ 0.30 and the
   direct signal margin ≥ 0.2, decode the top 8 distinct candidates; every
   candidate still passes the CRC gate. `Watermarker::with_brightness_retry
   (false)` disables it for measurements (the CLI `sweep` and the undithered
   comparison twin use it).

## Evidence

Measured 2026-12-15 on the 640×480 synthetic page, 18-byte payload,
standard strength, CLI default seeds (`veilmark gen`, `veilmark robustness
--compare-plain`, `veilmark sweep`):

| Metric | v1 | v2 |
|---|---|---|
| Grey image: PSNR / ΔE76 mean | 36.5 dB / 3.03 | 42.3 dB / 0.61 |
| White image: PSNR / ΔE76 / mean luma | 32.9 dB / 2.86 / 250.5 | 38.7 dB / 0.82 / 252.6 |
| Document page: PSNR / ΔE76 | 40.1 dB / 1.97 | 43.0 dB / 0.83 |
| Real photo: PSNR / ΔE76 | 39.2 dB / 2.16 | 39.4 dB / 2.05 |
| JPEG floor, page 18 B | q32 | q33 |
| JPEG floor, page 8 B | q28 | q30 |
| JPEG floor, grey 640×480 | q32 | q30 |
| JPEG floor, white 640×480 | q38 | q32 |
| Brightness ×0.9 / ×0.7, page | ok / ok | ok / ok (direct fails; retry recovers) |
| Salt & pepper 1 %, grey 640×480 | ok (0.71) | miss |
| Old v1 images read by v2 decoder | — | page 0.81, grey 0.90, greyscale-converted 0.86 |

The regenerated dead-zone sweep: the undithered lattice spikes to ≈ 50–60 %
at q = 28–32 and q = 44 while neighbouring settings sit near 0–1 %; the
dithered row falls smoothly and every q ≥ 33 decodes (coded-bit error
≤ 3.0 %). Full tables are in `docs/robustness.md`.

## Consequences

- **Neutral content loses 2/3 of the redundant samples** (only Y carries
  the watermark): the white JPEG floor drops q38 → q32, a small neutral
  image (e.g. 320×240 with 18 bytes) may not carry the payload, and salt &
  pepper 1 % on grey is weaker. Use about √3 larger dimensions or a shorter
  payload on neutral content.
- **Brightness darkening on neutral content depends on the retry.** The
  retry is on by default; a 640×480 clean miss costs ≈ 60 ms extra (the
  scan runs only on a failed read of a mostly neutral image).
- **Version 2 images are rejected by v1 decoders** (version gate); the v2
  decoder accepts v1 and v2. No embedded bit layout changed apart from the
  envelope version and the gate/cap rules.
- ADR-0001's dither decision stands; its version-1 format rules are
  superseded for version 2. `docs/format.md` specifies v2 and the v1
  compatibility.
