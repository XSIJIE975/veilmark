# 0001 — Single format: dithered QIM with a coded envelope

- **Status**: accepted
- **Date**: 2026-12-01
- **Amended**: 2026-12-09 — the motivating figure in the context was replaced
  with the measurement in the evidence table below; the decision is unchanged.

## Context

VeilMark re-implements the DWT-DCT-SVD blind watermark of
`guofei9987/blind_watermark`. Two options existed for the embedded format:

1. **Bit-compatible** with the Python project: raw payload bits, no error
   correction, no integrity check, a shared lattice in every block.
2. **A new format** that fixes the two gaps found while porting:
   (a) one wrong bit destroys the whole payload; (b) the shared lattice has
   *dead zones* — the plain lattice loses ≈ 22 % of its coded bits at JPEG
   q32 and q36 on the test image while the neighbouring qualities sit near
   1 %, so those settings fail and the ones around them pass (see the
   evidence below).

A "dual profile" (both formats) was considered and rejected: there is no
installed base of Python-extracted images to stay compatible with, and a
second format doubles the test matrix for no user-visible benefit.

## Decision

One format. It changes the embedded signal in three places:

- **Secret per-block dither** on both lattices (`s0`, `s1`). Each block's
  lattice is shifted by a key-derived offset in `[0, d)`, so an attacker's
  quantiser grid aligns with *some* blocks and not others. Errors become
  independent across blocks instead of global.
- **Envelope** `magic | version | len | payload | CRC-16`, with fixed
  payload classes (8 … 256 bytes). Detection is a CRC decision, so an
  unwatermarked image reports "not detected" rather than returning bytes.
- **Rate-½ convolutional code (K = 7)** with soft-decision Viterbi decoding
  on the per-block soft values. Soft decoding keeps ~2 dB of margin over
  hard-decision BCH at the same rate and needs no extra image samples.

The Python-compatible behaviour is retained only as an *A/B measurement
mode* (`Watermarker::with_dither(false)`) so the robustness tables can show
what the dither buys.

## Evidence (640×480 document image, 18-byte payload, standard strength)

Coded-bit error rate before decoding, measured with
`veilmark sweep --block-seed 1234 --payload-seed 5678`. The seeds change which
qualities land in a dead zone, so these rows differ from the ones in
`docs/robustness.md`, which use the CLI's default seeds:

| JPEG q | 30 | 32 | 34 | 36 | 38 | 40 | 42 | 44 |
|---|---|---|---|---|---|---|---|---|
| undithered (original lattice) | 20 % | 21 % | 1.6 % ✓ | **22 % ✗** | 0 % ✓ | 0 % ✓ | **13.7 % ✗** | 1.6 % ✓ |
| dithered | 16 % | 8.5 % ✓ | 1.1 % ✓ | 3.6 % ✓ | ✓ | ✓ | ✓ | ✓ |

The undithered lattice passes q = 34 but fails q = 36, passes 40 but fails
42: the dead zone is real and systematic. The dithered lattice is monotonic
(every q ≥ 32 decodes, every q ≤ 30 does not). On clean images the CRC gate
reports `not detected` with a signal margin ≈ 0.1 versus ≈ 0.8 for a real
watermark.

## Consequences

- Images watermarked by VeilMark cannot be read by the Python tool, and vice
  versa. The CLI is the reference extractor.
- The format is versioned by the envelope's version byte; a future format
  can be detected at read time.
- Capacity per image is lower than the raw format (one payload bit costs two
  coded bits plus 56 bits of envelope overhead: 40-bit header + CRC-16), which is why payload classes
  exist: a short identifier keeps ~10× repetition on a 640×480 image.
- Dither is a *key* parameter. An embedder and extractor must agree on it
  like on the seeds; `with_dither(false)` is for measurements only.
