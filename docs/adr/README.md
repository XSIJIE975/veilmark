# Architecture decision records

An ADR records a decision that is expensive to reverse: what was chosen,
what else was on the table, and what follows from it. Bug fixes and
refactorings do not need one; a change that adds to, replaces or contradicts
a record here does.

The template is [`TEMPLATE.md`](TEMPLATE.md); the rules for writing and
superseding a record are in [CONTRIBUTING.md](../../CONTRIBUTING.md#architecture-decision-records).
Accepted records are not rewritten to match a later decision — a new record
supersedes them — except to correct a wording that never matched the
measurements, which is noted under the record's date.

## Index

| ADR | Decision | Status |
|---|---|---|
| [0001](0001-single-format-dithered-qim.md) | One embedded format: dithered QIM with a CRC-protected, convolutionally coded envelope — not compatible with the Python original | accepted |
| [0002](0002-recovery-requires-original.md) | Crop and scale are undone by template matching against the original image; without the original they are out of scope | accepted |
| [0003](0003-zero-dependency-core.md) | Zero dependencies in the core; codecs, CLI and recovery live around it | accepted |
| [0004](0004-screen-watermark.md) | A second signal, the screen watermark: a tile one to two levels deep that a page repeats over its viewport | accepted; decision 3 superseded by ADR-0005 |
| [0005](0005-screen-reader-in-wasm.md) | The screen reader ships in the wasm package; the size budget rises to 96 KiB | accepted |
| [0006](0006-pure-rust-no-python-runtime.md) | Pure Rust, no Python runtime; numpy only as a reference for test vectors | accepted |
| [0007](0007-whole-image-and-whole-page-only.md) | Whole images and whole pages only: no region-of-interest watermark | accepted |
| [0008](0008-one-framework-agnostic-package.md) | One framework-agnostic npm package; frameworks get examples, not adapters | accepted |
| [0009](0009-single-version-changeset-release.md) | One version number for the five crates and the npm package, managed by changesets | accepted |
| [0010](0010-mit-license-no-cla.md) | MIT licence, no contributor licence agreement, upstream attribution kept | accepted |
| [0011](0011-neutral-content-format.md) | Neutral-content format: per-block chroma gate, near-white cap, brightness retry; format version 2 | accepted |
