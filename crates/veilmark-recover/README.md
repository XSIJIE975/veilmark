# veilmark-recover

Estimate and undo a crop + uniform-scale attack by multi-scale template
matching against the **original** image (normalised cross-correlation from
integral images — no OpenCV), so that the watermark grid lines up again and
`veilmark-core` can extract the payload.

- `estimate_crop` — where the attacked copy sits inside the original, and at
  what scale;
- `restore` — resample it back onto the original canvas;
- `estimate_and_restore` — both in one step.

The watermark is position-keyed, so this step needs the original at its
embedded resolution and is an offline step, not a browser feature. Unknown
angles of rotation are out of scope.

Part of [VeilMark](https://github.com/XSIJIE975/veilmark); the crate has no
dependencies beyond `veilmark-core`. What recovery can and cannot promise is
tabulated in the [robustness envelope](https://github.com/XSIJIE975/veilmark/blob/main/docs/robustness.md).
License: MIT.
