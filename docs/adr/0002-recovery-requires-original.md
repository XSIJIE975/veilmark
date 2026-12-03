# 0002 — Crop and scale recovery needs the original image

- **Status**: accepted
- **Date**: 2026-12-01

## Context

The watermark is position-keyed: every 4×4 block of the low-frequency
sub-band is addressed by its coordinates. A crop shifts the grid, a resample
changes the block size; after either, extraction reads noise (~50 % bit
errors). The upstream Python project handles this with `recover.py` —
template-match the attacked image against the *original* at many scales,
then paste it back where it came from — and its README shows "crop" and
"resize" attacks surviving *with that step*.

Alternatives:

1. Make the watermark itself invariant (embed a synchronisation template in
   the image, or use a Fourier-domain watermark). Changes the algorithm
   fundamentally; much weaker against JPEG; months of work.
2. Recover from the attacked image alone (search for the grid by brute
   force). A 0.6–2× scale range on a megapixel image is a 4-D search with no
   reference signal; not feasible in a browser.
3. Port `recover.py`: estimate the placement against the original, invert it,
   then extract. Needs the original — which a forensic workflow has, because
   the server issued the image.

## Decision

Option 3, in its own crate (`veilmark-recover`), with a pyramid search over
scale and position using normalised cross-correlation computed from
integral images (no OpenCV). The core wasm does not include it; the CLI
exposes it as `veilmark recover` and as the `--original` flag of `attack` /
`robustness`.

## Consequences

- **Honest robustness envelope**: without the original, geometric attacks
  are out of scope and the documentation says so. With it, crop + arbitrary
  scale in [0.5, 2] is recovered to ≤1 px and the payload reads cleanly.
- Recovery is a *forensic* step (seconds per image), not a browser feature.
  The browser only embeds.
- Pure rotation is still unsupported (the search is translation + scale
  only). Rotation by a known angle can be undone by the attacker model
  before recovery; unknown-angle rotation is documented as out of scope.
