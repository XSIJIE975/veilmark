---
"veilmark-workspace": minor
---

Add the **screen watermark**: a 256×256 tile that a web page repeats over its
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
