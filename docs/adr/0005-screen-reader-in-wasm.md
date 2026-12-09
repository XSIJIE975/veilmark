# 0005 — The screen reader in wasm: reading a screenshot in the browser

- **Status**: accepted
- **Date**: 2026-12-09
- **Supersedes**: [ADR-0004](0004-screen-watermark.md), decision 3

## Context

ADR-0004 added the screen watermark and decided that **reading is CLI
tooling**: the screenshot reader searches hundreds of tile periods, and no
page was expected to perform that step. The wasm package exported the tile
builder only.

A real browser consumer now exists: an internal forensic page that lets an
operator drop a screenshot and see the four-byte id it carries, without
sending the image to a server. The reader itself is already in
`veilmark_core::screen::ScreenReader`; the CLI and any browser must share one
implementation, or the two can disagree about the format.

## Decision

Export the existing reader from `veilmark-wasm`:

- `ScreenReadJs` — the probe result as getters (`detected`, `payload`,
  `payloadHex`, `text`, `tilePx`, `origin`, `pilotZ`, `flatCoverage`,
  `berEstimate`, `confidence`, `tried`);
- `screenProbeRgba(rgba, w, h, blockSeed, payloadSeed, tilePx?)` — a miss is
  **not** an error; it returns `detected = false` and the search diagnostics;
- `screenExtractRgba(...)` — the same read, throwing `E_NOT_DETECTED` on a
  miss, mirroring `extractRgba` for the image watermark.

The web package wraps these with `screenProbeRgba`, `screenProbeBlob`,
`screenProbeCanvas`, `screenProbeImage`, `screenProbeUrl`, `screenExtractRgba`
and `screenExtractBlob`, mapping the wasm handle to a plain `ScreenRead` and
calling `free()`. The algorithm is **not** reimplemented in JavaScript, and
the CLI keeps using the same `ScreenReader`.

The call is synchronous and cannot be interrupted from inside wasm. The
documentation requires large reads to run in a Web Worker; cancelling means
terminating the worker.

## Evidence

**Size.** The same release build (`wasm-opt`, `opt-level = "s"`):

| | raw | gzip |
|---|---|---|
| 0.2.0 — tile builder only | 126,890 B | 58,760 B |
| 0.3.0 — tile builder + reader | 180,478 B | 78,269 B |

The gzip cost of the reader is ≈ 19.5 KB (+33 %). That exceeds the 64 KiB
budget ADR-0003 set for the tile builder, so this ADR raises the CI budget to
96 KiB (98,304 B): the reader is one FFT, a deficit filter and the period
search, not a second codec, and the new size leaves about 20 KB of headroom.

**Browser timings.** Chrome 158 on Windows 11, synthetic white-page
screenshots (one 256×256 tile repeated), release wasm. `known` passes the tile
period; `unknown` lets the reader search. The native ratios hit the seven
device-pixel-ratio trials (256, 320, 384, 448, 512, 640, 768) before the full
search, so they stay close to the known path.

| page | scale | screenshot | period | known | unknown | folds |
|---|---|---|---|---|---|---|
| 1920×1080 | 1× | 1920×1080 | 256 | 1.46 s | 1.50 s | 1 |
| 1920×1080 | 1.5× | 2880×1620 | 384 | 3.33 s | 3.50 s | 3 |
| 1920×1080 | 2× | 3840×2160 | 512 | 5.79 s | 6.57 s | 5 |
| 2560×1440 | 1× | 2560×1440 | 256 | 2.53 s | 2.70 s | 1 |
| 2560×1440 | 1.5× | 3840×2160 | 384 | 5.87 s | 8.33 s | 3 |
| 2560×1440 | 2× | 5120×2880 | 512 | 11.17 s | 12.52 s | 5 |
| 3840×2160 | 1× | 3840×2160 | 256 | 6.82 s | 8.28 s | 1 |

A screenshot that was resized after capture has a non-native period: the full
search runs (332 folds), and the cost is roughly ten to twenty times the known
path:

| screenshot | true period | known | unknown |
|---|---|---|---|
| 1536×864 (1920×1080 at 0.8×) | 204.8 | 1.64 s | 27.2 s |
| 1920×1080 (2560×1440 at 0.75×) | 192 | 1.19 s | 15.4 s |

The search reports the period it found (204.66 for a true 204.8, 191.77 for a
true 192) and the id still decodes.

The same full search runs for **any miss with an unknown period** — wrong
keys, a blank page, no watermark: the cost is dominated by the 256² FFT per
fold, not by the screenshot, so it does not shrink with the image. Measured in
Node: ≈ 10 s for 1024×768 and ≈ 6 s even for 64×64. A UI must therefore treat
"nothing found" as a long task too, not only a resized screenshot.

**Memory.** The reader keeps a deficit plane and a fold; wasm linear memory
never shrinks, so the size after a read is the high-water mark. Measured by
capturing the wasm instance's `memory` around a known-period read:

| screenshot | wasm memory before | after |
|---|---|---|
| 3840×2160 | 1.4 MB | 162.1 MB |
| 5120×2880 | 1.4 MB | 285.2 MB |

That is ≈ 1.4 MB + 19.5 bytes per screenshot pixel. The page's own RGBA buffer
adds 4 bytes per pixel. Above 2²⁴ pixels (≈ 4096²) the reader refuses with
`E_IMAGE_TOO_LARGE`; a 3840×2160 page captured at 1.5× or 2× is already over
that limit (18.6 Mpx / 33.2 Mpx) and must be downscaled first.

## Consequences

- The wasm and web packages gain the reader in 0.3.0 (minor). The 0.2.0 API
  and behaviour are unchanged; this is additive.
- Browser pages **must** treat it as a long task: run it in a Worker, show
  progress per screenshot, and cancel by `worker.terminate()`. The known-period
  path is the fast path; a resized screenshot can take tens of seconds.
- A miss carries the search diagnostics (`pilotZ`, `flatCoverage`, `tried`), so
  the UI can explain *why* nothing was read instead of only showing an error.
- The payload is still opaque: the library does not turn the four bytes into an
  id, a name or a department. Consumers display the hex / UTF-8 and resolve it
  elsewhere.
- The CLI remains the authoritative forensic tool: it adds recovery and the
  attack matrix. The browser reader is for triage.
