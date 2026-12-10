# veilmark-workspace

## 0.3.1

### Patch Changes

- a034dbd: Prepare the public release. From this version on the npm package ships its
  licence: `LICENSE` and `NOTICE` are copied into `dist/` at build time, so the
  published tarball carries the MIT text and the upstream attribution. Earlier
  versions declared the licence in `package.json` but did not include the files.
  The five crates ship the `LICENSE` file in their archives as well, and list
  their keywords and categories on crates.io. The documentation was rewritten
  for the public repository — the README in English and Chinese, the package
  READMEs and the user guides — and the `veilmark-cli` registry description was
  reworded to match. No API or format change.

## 0.3.0

### Minor Changes

- 191f5d0: Read a **screenshot** of a page that carries the screen watermark, in the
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

## 0.2.0

### Minor Changes

- ff50ea1: Add the **screen watermark**: a 256×256 tile that a web page repeats over its
  whole viewport, one to two grey levels deep. It puts a four-byte id into
  every screenshot of the page, and the id can still be read after the
  screenshot is cropped, downscaled and JPEG-compressed.

  - Web package: `screenTileRgba`, `screenTileImageData`, `screenTileBlob`,
    `packScreenId`, `SCREEN_TILE_PX`, `SCREEN_MAX_PAYLOAD`.
  - CLI: `veilmark screen-tile` renders the tile; `veilmark screen-extract`
    reads a screenshot blind — it finds the tile's period and origin on its own,
    takes `--tile-px` when the scale is known and `--json` for the record.
  - Rust: `veilmark_core::screen` (`screen_tile_rgba`, `ScreenReader`,
    `ScreenReport`, `ScreenProbe`) and the error code `E_TILE_PERIOD`.
  - The sample ids in the documentation and the examples are neutral
    placeholders now; `veilmark robustness` and `veilmark sweep` default to the
    payload `id-0000001|id-0001`.

## 0.1.1

### Patch Changes

- f41a511: Harden the release pipeline: fail fast on permanent registry errors, publish
  the npm package through Trusted Publishing (OIDC) with no long-lived token, and
  document the first-release rejections.
