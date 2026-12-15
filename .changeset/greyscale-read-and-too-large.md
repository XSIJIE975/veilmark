---
"veilmark-workspace": patch
---

Two fixes found while reviewing the extraction path:

- **Greyscale images are read from the luma plane only.** A colour image
  converted to greyscale had its chroma planes averaged in as noise, dropping
  the confidence from ≈ 0.85 to ≈ 0.3 (and losing the payload with some
  luma weights). The decoder now detects a neutral image (`max − min ≤ 2` on
  every pixel) and averages the luma plane alone. Colour images are read
  exactly as before. `veilmark attack` accepts `gray`, and `veilmark
  robustness` includes a greyscale row.
- **`E_IMAGE_TOO_LARGE` for oversized images in the JS wrappers.** An image
  above the 67,108,864-pixel limit was reported as `E_IMAGE_TOO_SMALL`
  because the capacity query returns 0 for both cases; `embedRgba` /
  `embedRgbaInPlace` now name the real limit.
