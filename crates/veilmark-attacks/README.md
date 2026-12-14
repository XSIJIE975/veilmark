# veilmark-attacks

Attack generators for robustness testing: JPEG re-encoding, resizing, several
kinds of crop, brightness change, greyscale conversion, salt-and-pepper noise,
occluding boxes and rotation — as plain functions on `Rgb8`, or described by
one `Attack` spec (`jpeg:30`, `crop:0.1`, …). The CLI chains them
(`veilmark attack`), runs the whole matrix (`veilmark robustness`) and sweeps
JPEG quality (`veilmark sweep`).

Part of [VeilMark](https://github.com/XSIJIE975/veilmark). The crate depends
on `veilmark-core` and the `image` crate; it is never compiled into the web
bundle. The measured results are in the [robustness envelope](https://github.com/XSIJIE975/veilmark/blob/main/docs/robustness.md).
License: MIT.
