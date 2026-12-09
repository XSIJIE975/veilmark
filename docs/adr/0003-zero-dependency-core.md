# 0003 — Zero dependencies in the core; images and CLI live around it

- **Status**: accepted
- **Date**: 2026-12-01

## Context

The core must compile to a small wasm module that runs in any frontend stack
and can be audited end to end. Every dependency on that path (linear
algebra, image codecs, RNG, parallelism) is code a reviewer cannot read in
this repository and bytes every user downloads.

## Decision

- `veilmark-core` has **no dependencies**. It contains its own MT19937,
  Haar DWT, 4×4 DCT, Jacobi SVD, CRC-16, convolutional code, bitmap
  helpers and (optional) `std::thread::scope` parallelism behind the
  `parallel` feature.
- `veilmark-wasm` depends only on `wasm-bindgen` and
  `console_error_panic_hook`.
- Image codecs (`image` crate), CLI parsing (`clap`) and template matching
  live in `veilmark-cli`, `veilmark-attacks`, `veilmark-recover` — none of
  which are compiled into the web bundle.
- The JS package has **zero runtime dependencies**; esbuild and TypeScript
  are build-time only.

## Consequences

- The hot path is hand-written `f32`/`f64` code. It is unit-tested against
  numpy reference values (MT19937 stream, SVD of a real block) so the
  numerics are pinned, not assumed.
- Native parallelism is opt-in (`--features parallel`, default for the CLI)
  and never enabled on wasm32.
- The size budget for the core wasm is enforced in CI (gzip ≤ 64 KiB;
  raised to 96 KiB by [ADR-0005](0005-screen-reader-in-wasm.md)).
