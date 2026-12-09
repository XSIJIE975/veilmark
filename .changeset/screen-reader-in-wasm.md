---
"veilmark-workspace": minor
---

Read a **screenshot** of a page that carries the screen watermark, in the
browser, with the same reader as `veilmark screen-extract`.

- Web package: `screenProbeRgba`, `screenProbeBlob`, `screenProbeCanvas`,
  `screenProbeImage`, `screenProbeUrl`, and the throwing forms
  `screenExtractRgba` / `screenExtractBlob`; types `ScreenRead`,
  `ScreenReadOptions`; constants `SCREEN_MIN_TILE_PX`, `SCREEN_MAX_TILE_PX`,
  `SCREEN_MAX_PIXELS`.
- wasm: `ScreenReadJs`, `screenProbeRgba`, `screenExtractRgba` — thin wrappers
  over `veilmark_core::screen::ScreenReader`, so CLI and browser share one
  implementation.
- A miss is not an error: `detected` is `false` and the diagnostics
  (`pilotZ`, `flatCoverage`, `tried`) say what was searched. Only dimension,
  buffer, size and tile-period errors throw.
- The wasm grows from ≈ 58.8 KB to ≈ 78.3 KB gzip (≈ 127 KB to ≈ 180 KB raw).
  The CI size budget rises from 64 KiB to 96 KiB to pay for it (ADR-0005).
- The call is synchronous and cannot be interrupted inside wasm: run it in a
  Worker for large screenshots; an unknown, non-native tile period — or any
  miss with an unknown period — can take tens of seconds. Measurements and the
  trade-off are in `docs/adr/0005-screen-reader-in-wasm.md`.

Target version: **0.3.0** (minor; 0.2.0 APIs and behaviour unchanged).
