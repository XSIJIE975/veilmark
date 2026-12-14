# Development guide

Everything needed to build, test, change and release VeilMark. The
contribution workflow — issues, pull requests, changesets, the ADR process —
is in [CONTRIBUTING.md](../CONTRIBUTING.md); this guide is about the code.

## Prerequisites

| Tool | Version | Why |
|---|---|---|
| Rust | 1.84+ (CI uses 1.92) | edition 2021, `f32::round_ties_even`; `rust-version` 1.84 is the minimum |
| `wasm32-unknown-unknown` target | — | browser build (`rustup target add wasm32-unknown-unknown`) |
| [wasm-pack](https://rustwasm.github.io/wasm-pack/) | 0.14+ | builds `web/pkg` and caches a matching `wasm-bindgen` |
| Node.js | 20+ | `web/` build + smoke tests + wasm test runner |
| `wasm-opt` (optional) | binaryen | smaller wasm (wasm-pack uses it when present) |

No Python is needed — the repository contains none, by design. The upstream
`blind_watermark` project is referenced for the algorithm only
(`docs/adr/0001-single-format-dithered-qim.md`).

## Workspace layout

```
crates/veilmark-core      image watermark + screen watermark (algorithm, format); zero dependencies
crates/veilmark-wasm      wasm-bindgen surface (thin: validation + error mapping)
crates/veilmark-recover   crop/scale estimation by multi-scale NCC against the original
crates/veilmark-attacks   attack generators used by the CLI and tests
crates/veilmark-cli       the `veilmark` binary (embed/extract/attack/robustness/recover/...)
web/                      the `veilmark` npm package (ESM, CJS, IIFE, Worker) + smoke tests
examples/                 vanilla script tag, Vite + Vue, Vite + React, Worker demo
docs/                     this guide, usage, integration, format, security, robustness, ADRs
GLOSSARY.md               canonical terms
```

Dependency policy (ADR-0003): **core has none**, wasm has `wasm-bindgen` +
`console_error_panic_hook`, the CLI/tools may use `clap` and `image`, the web
package has **zero runtime dependencies** (esbuild/TypeScript are build-time).

## Core module map

| Module | Responsibility | Notes |
|---|---|---|
| `dims.rs` | every size computation, checked | `MAX_PIXELS = 2²⁶`; `block_num = ⌊W/8⌋·⌊H/8⌋` on the even-padded `W`, `H` |
| `rng.rs` | MT19937 (legacy numpy seeding) | the stream layout is **part of the format** |
| `color.rs` | BT.601 YUV on `f32` 0..255, U/V centred at 127.5 | exact inverse matrix |
| `dwt.rs` | one-level orthonormal Haar, `dwt2_full` / `dwt2_ll` / `idwt2` | extraction skips detail bands |
| `dct.rs` | orthonormal 4×4 DCT-II, f64 accumulation | constant basis table |
| `svd.rs` | top-2 singular triplets via Jacobi on `AᵀA` | relative tolerance; eigenvalues-only mode |
| `qim.rs` | dithered QIM: `embed_value` / `embed_value_capped` / `embed_value_lowest` / `extract_frac` / `soft_metric` | `docs/format.md` §4 |
| `crc.rs` | CRC-16/CCITT-FALSE | envelope integrity gate |
| `conv.rs` | rate-½ K=7 convolutional code + soft Viterbi | 133/171, 6 tail bits |
| `payload.rs` | envelope and payload classes (S8…S256) | `docs/format.md` §6 |
| `image.rs` | `Gray8`/`Rgb8`/`Rgba8`, area/bilinear resize, crop/paste, `document_like` | shared by recover/attacks/CLI |
| `watermarker.rs` | `Watermarker`, `Strength`, `ExtractReport`, block loops, parallel bands | the only stateful type |
| `error.rs` | `Error` with stable `code()` (`E_*`) | used verbatim by the wasm layer |
| `fft.rs` | radix-2 complex FFT for power-of-two lengths, strided | only the screen reader's pilot lock uses it; crate-private |
| `screen/mod.rs` | the screen tile: chip layout from the keys, tile rendering, the 4-byte envelope, `ScreenReader`'s public types | `docs/format.md` Part II; draw order is **part of the format** |
| `screen/deficit.rs` | flat-background deficit map (morphological range gate, 33×33 local mean) | the reader's front end |
| `screen/reader.rs` | fold modulo the tile period, FFT pilot lock, soft decode, period search | shared by the CLI and the wasm exports `screenProbeRgba` / `screenExtractRgba` (ADR-0005) |

## Invariants — do not break these

1. **The format is versioned, not incidental.** Any change to the draw order in
   `rng.rs`, the lattice in `qim.rs`, the envelope in `payload.rs` or the
   permutation in `watermarker.rs` changes what images decode; the same goes
   for the chip layout and envelope in `screen/mod.rs` and what screenshots
   decode. Bump `payload::VERSION`, update `docs/format.md`, and record an
   ADR — the process is in
   [CONTRIBUTING.md](../CONTRIBUTING.md#architecture-decision-records).
2. **Bit-exact determinism across platforms.** No `-C target-cpu=native` in
   anything that must agree with wasm; no fused operations we do not control;
   tests assert sequential == parallel byte for byte.
3. **No panics on caller input.** Every public entry validates dimensions,
   buffer length, payload size and class capacity and returns `Error`. Panics
   are reserved for internal invariant violations (`debug_assert!`).
4. **Zero dependencies in core**, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`.
5. **Capacity arithmetic is checked** (`Dims`), because `usize` is 32-bit on
   wasm32 — see the regression test `rejects_overflowing_dimensions_on_wasm32`.

## Build and test

```console
# native: unit + doc tests of every crate (1 long-running test is ignored by default)
cargo test --workspace --release

# core only, with the parallel block path compiled and its identity test
cargo test -p veilmark-core --features parallel

# wasm: needs a test runner whose version matches the wasm-bindgen crate
cargo test -p veilmark-wasm --target wasm32-unknown-unknown
# (.cargo/config.toml uses the bare `wasm-bindgen-test-runner`, so install the
#  matching CLI first: cargo install wasm-bindgen-cli --version 0.2.130.
#  If PATH resolves an older runner, override it for one command with
#  CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=/path/to/runner.)

# lint gates (CI fails on any warning)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings

# wasm bundle + web package. NOTE: --out-dir is resolved relative to the
# *crate*, not the cwd — `../../web/pkg`, never `web/pkg`.
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
cd web && npm install && npm run build && npm test
```

`scripts/build-wasm.sh` / `.ps1` wrap the wasm-pack step.

### Test strategy

| Layer | Where | What it proves |
|---|---|---|
| Numeric kernels | `core` unit tests | MT19937 against numpy reference vectors, SVD against a numpy SVD, DCT/DWT round trips and energy, QIM round trip incl. clipping caps |
| Format | `core` unit tests | every single-bit flip in an envelope is rejected; every class round-trips; random bits pass the CRC ≈ once in 65 536 |
| Pipeline | `core` unit tests | RGBA/RGB round trip, odd sizes, minimum images, flat/dark/white images, wrong keys/seeds/strength/dither → `NotDetected`, payload sizes 1…256, PSNR floor |
| Screen tile | `core` unit tests | the tile is **pixel-identical to an independent reference** written from `docs/format.md` alone (numpy's RandomState for MT19937) — FNV-1a fingerprints of four (payload, keys) pairs in `tile_matches_the_independent_reference`; every single-bit flip of the envelope is rejected; blind reads of synthetic screenshots: native scales, crops from any offset (origin reported), rescaled (period search), wrong keys and clean pages → `NotDetected`; a region thinner than a tile keeps its true scale at 1.5× and 2× (it used to be stretched to a full tile) |
| Parallelism | `core` test (feature) | parallel bands are **byte-identical** to sequential (this test caught a lost-channel bug) |
| wasm boundary | `crates/veilmark-wasm/tests/wasm.rs` | embed/extract in wasm, overflow rejection on wasm32, helper semantics |
| Attacks | `veilmark-attacks` | JPEG PSNR at several qualities, resize/crop/pad invariants, determinism of seeded noise, rotate 90/180/360 |
| Recovery | `veilmark-recover` | 10 seeded crop+scale cases ≤ 1 px, degenerate inputs, end-to-end watermark → crop+scale → restore → extract |
| Package | `web/test/smoke.mjs` | CJS/ESM/IIFE/Worker surfaces, browser helpers' errors, bitmap packing, end-to-end logo round trip, `packScreenId` and the screen tile's payload limit |
| CLI | CI job | gen → inspect → embed → extract → clean image rejected → attack → recover → robustness → sweep → bench → screen-tile → screen-extract → clean page rejected |

The robustness **numbers** are not tests: they are produced by
`veilmark robustness` / `veilmark sweep` on the machine at hand, so the
documented tables can be regenerated instead of trusted.

## Changing things

### Add or retune a strength preset

`Strength` lives in `crates/veilmark-core/src/watermarker.rs`
(`LIGHT`, `STANDARD`, `STRONG`, `parse`). Adding one requires: the constant,
an arm in `parse`, an entry in `name`, a line in the `Strength::parse` test,
and — if you publish numbers — a row in `docs/robustness.md` measured with
`veilmark sweep --strength <name>`.

### Add a payload class

`PayloadClass` in `payload.rs` is an enum whose discriminant is the byte
capacity. Add a variant, add it to `ALL` (ascending), extend the class table
test, and check `min_image_for_blocks` still yields sane sizes. Extractors
try every class in ascending order, so old images stay decodable.

### Change the embedded format

1. Write an ADR (`docs/adr/NNNN-*.md`, from
   [the template](adr/TEMPLATE.md)) with the measurement that motivates it.
2. Bump `payload::VERSION`.
3. Update `docs/format.md` (normative) — a third party must be able to write a
   decoder from it alone.
4. Regenerate the documented robustness tables; keep the old numbers in the
   ADR as the "before".
5. Consider whether `with_dither(false)` measurements still make sense.

### Performance work

`veilmark bench -i image.png --iterations 5` prints embed/extract ms, PSNR and
the thread count. The hot path is per-block DCT + Jacobi SVD; the extraction
path skips detail bands and eigenvectors. `[profile.release] opt-level = 3` for
native, `opt-level = "s"` for the wasm package. Parallelism is band-based
(`std::thread::scope`, feature `parallel`, default for the CLI, never for
wasm32) and only engages above 8 192 blocks.

## Code style

- English comments and rustdoc; every public item documented (`missing_docs` is
  denied).
- `cargo fmt` is the formatting authority; no manual formatting debates.
- Numeric kernels may use index loops; add a scoped
  `#[allow(clippy::needless_range_loop)]` with a one-line reason rather than
  contorting the maths.
- Errors are values, not strings, in core; the wasm layer maps them to
  `CODE: message`.
- Tests name the behaviour, not the function (`rejects_overflowing_dimensions_on_wasm32`).

## CI

`.github/workflows/ci.yml`:

| Job | What it runs |
|---|---|
| `rust` (ubuntu + windows) | fmt check, clippy `-D warnings`, workspace tests (release), core without default features, install `wasm-bindgen-cli` 0.2.130, wasm32 tests |
| `msrv` | `cargo check --workspace --all-targets --locked` on the declared `rust-version` |
| `wasm` | wasm-pack build + **size budget**: gzip ≤ 96 KiB (raised from 64 KiB by ADR-0005) |
| `web` | wasm build, `npm install && npm run build && npm test` |
| `examples` | builds the package, checks the plain `<script>` example, builds all three Vite examples (catches SFC/TS and `.d.ts` drift) |
| `cli` | full command-line round trip: gen → embed → extract → attack → recover → robustness → sweep → bench → screen-tile → screen-extract |
| `release-scripts` | `npm test` at the root — the only place the publish script's version guards run before a real release |

`.github/workflows/version.yml` (push to `main`) opens the changesets version
PR; `.github/workflows/release.yml` (tag `v*`, or manual dispatch with a dry
run by default) publishes to npm + crates.io. The steps to cut a release are
the [release checklist](#release-checklist) below. The settings on the
registry and repository accounts belong to whoever publishes; they are not
kept in the repository.

## Release checklist

Versions are managed by changesets; do not edit them by hand.

1. `cargo fmt --all --check`, clippy, all tests, web tests, CI green.
2. Regenerate `docs/robustness.md` numbers and the README table on a quiet
   machine.
3. `npm run changeset` → choose `patch` / `minor` / `major` → commit it.
4. `Version packages` opens a PR running `changeset version` +
   `scripts/sync-versions.mjs` (Cargo.toml, web/package.json, Cargo.lock).
   Review and merge it.
5. Push the tag: `git tag vX.Y.Z && git push origin vX.Y.Z`. `Release` builds,
   tests, publishes to npm and crates.io in dependency order (idempotent) and
   creates the GitHub release.
6. Rehearse with `DRY_RUN=1 node scripts/release.mjs` locally, or run the
   workflow with `dry_run: true`.

## Debugging aids

| Tool | Use |
|---|---|
| `veilmark inspect --size 1280x720` | capacity per class, minimum image size, max payload |
| `veilmark bench -i img.png` | ms + PSNR + thread count |
| `veilmark sweep -i orig.png --payload …` | coded-bit BER per JPEG quality, dithered vs not |
| `Watermarker::block_soft_rgba` | per-block soft metric map (find which region is damaged) |
| `Watermarker::coded_metrics_rgba/rgb` | per-coded-bit metrics for a class — compute BER against a known codeword |
| `veilmark attack -i marked.png -a jpeg:30 --save out.jpg` | produce a specific attacked artefact |
| `veilmark screen-extract -i shot.png --json` | read a screenshot: payload, tile period, origin, pilot z-score, flat coverage, periods tried |
