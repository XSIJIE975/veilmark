# 0006 — Pure Rust, no Python runtime

- **Status**: accepted
- **Date**: 2026-12-01

## Context

The point of VeilMark is to run the watermark in a browser. The algorithm to
port is `blind_watermark`, a Python library on top of numpy, OpenCV and
PyWavelets. Three shapes were possible:

1. **Run the Python code** in the deployment and call it from the page —
   needs a server for every embedding, which is the opposite of "the browser
   embeds".
2. **Bridge to Python** from Rust with PyO3, or compile Python to wasm —
   ships an interpreter with every page, and the wasm module stops being
   small and auditable.
3. **Re-implement in Rust from scratch** and keep Python only as a source of
   reference values for the tests.

## Decision

Option 3. The repository contains no Python code and depends on no Python
runtime. The numeric kernels are pinned by reference vectors that were
computed once with numpy (the MT19937 stream and its legacy seeding, an SVD
of a real block) and are now constants in the tests; the screen tile is held
to a fingerprint of an independent decoder written from the format
specification alone. Running the test suite needs Rust only.

## Consequences

- Embedding runs in the page with no server and no network call; the CLI
  reads the same format natively.
- The wasm module stays small enough to hold to a size budget
  ([ADR-0003](0003-zero-dependency-core.md)).
- VeilMark is not wire-compatible with the Python library
  ([ADR-0001](0001-single-format-dithered-qim.md)): the Rust implementation
  is a new format, not a drop-in replacement.
- Anyone who needs to read images produced by the Python library keeps using
  it.
