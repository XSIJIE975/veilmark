# Contributing to VeilMark

Thanks for considering a contribution. This document covers how to report
problems, how changes are proposed and reviewed, and what a pull request
needs before it can be merged. How the code is organised is in
[docs/development.md](docs/development.md); how a release is made is in
[docs/releasing.md](docs/releasing.md).

This project follows the [Contributor Covenant](CODE_OF_CONDUCT.md) code of
conduct. By participating, you agree to uphold it.

## Ways to contribute

- **Report a bug** — open an issue with the *Bug report* template: what you
  ran, what happened, what you expected. A minimal reproduction (the exact
  image or an equivalent synthetic one, the seeds, the strength) is worth
  more than a long description.
- **Suggest an enhancement** — the *Feature request* template. Scope is
  deliberately narrow; say what you need rather than how to build it.
- **Improve the documentation** — typos, unclear passages and missing
  examples are fixed like code, through a pull request. English is the
  primary language; user-facing documents have a Chinese companion under
  `docs/zh/` and `README.zh-CN.md`. Keep both in sync when the behaviour
  they describe changes.
- **Send code** — bug fixes, performance work and new capabilities, as pull
  requests against `main`.

Questions about usage that are not bugs can be asked in an issue as well.

## Development setup

| Tool | Version | Why |
|---|---|---|
| Rust | 1.92 (pinned in `rust-toolchain.toml`) | the pinned toolchain for CI; `rust-version` 1.84 is the minimum the crates promise |
| `wasm32-unknown-unknown` target | — | `rustup target add wasm32-unknown-unknown` |
| [wasm-pack](https://rustwasm.github.io/wasm-pack/) | 0.14+ | builds `web/pkg` |
| Node.js | 20+ | `web/` build, smoke tests, release tooling |

```console
git clone https://github.com/XSIJIE975/veilmark.git
cd veilmark

cargo test --workspace --release                 # Rust: unit + doc tests
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
cd web && npm install && npm run build && npm test   # npm package
cd .. && npm install && npm test                      # release scripts
```

`--out-dir` is resolved relative to the *crate*, not the working directory —
`../../web/pkg`, never `web/pkg`. The examples in `examples/` link the
package with `"veilmark": "file:../../web"`, so build `web/dist` once before
running them. `scripts/build-wasm.sh` / `.ps1` wrap the wasm-pack step.

## Before you open a pull request

```console
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
cd web && npm run build && npm test
```

CI runs the same gates on Ubuntu and Windows, plus the MSRV build, the wasm
size budget, the examples and a command-line round trip. It fails on any
warning. If a change only touches documentation, these still take seconds.

The `wasm-bindgen` crate version in `Cargo.toml` is tied to the
`wasm-bindgen-cli` version installed in `.github/workflows/ci.yml` and named
in `.cargo/config.toml`. Bump them together.

## What a pull request should contain

- **A description of the change and why.** Link the issue it fixes, if any.
- **Tests** for bug fixes (a test that fails before the fix) and for new
  behaviour. The test layers are described in
  [docs/development.md](docs/development.md#test-strategy); add to the layer
  that matches the change — numeric kernels are pinned against reference
  values, the format against single-bit flips, the pipeline against round
  trips.
- **Documentation** for everything user-visible: the parameter tables in
  `docs/usage.md`, the API table in `web/README.md`, and the Chinese
  companions where the behaviour is described there.
- **A changeset** for every user-visible change (see below).
- **An ADR and a format version bump** if the change alters what images or
  screenshots decode (see [docs/format.md](docs/format.md)). Measured
  claims — robustness, speed, size — need the command that reproduces them.

Commit messages follow the existing style, `type: subject` — for example
`fix(recover): …`, `feat(wasm): …`, `docs: …`, `ci: …`. They are not parsed
by tooling, but the prefix keeps the history readable.

### Changesets

Versions are managed by [changesets](https://github.com/changesets/changesets);
do not edit version numbers by hand.

```console
npm run changeset          # at the repository root: pick patch / minor / major, describe the change
git add .changeset && git commit -m "chore: changeset"
```

Merging to `main` opens a *Version Packages* pull request that applies every
pending changeset to `package.json`, `web/package.json`, `Cargo.toml` and
`CHANGELOG.md`. Use `patch` for fixes, `minor` for new capabilities, `major`
for breaking changes of the API or the embedded format.

Pull requests are reviewed by a maintainer. Reviews may take a few days; a
`changes requested` is a normal part of the process, not a rejection.

## Changing the embedded format

The format is versioned, not incidental. Any change to the draw order in
`rng.rs`, the lattice in `qim.rs`, the envelope in `payload.rs`, the
permutation in `watermarker.rs`, or the chip layout and envelope in
`screen/mod.rs` changes what existing images decode:

1. Write an ADR first (below), with the measurement that motivates the change.
2. Bump `payload::VERSION`.
3. Update [docs/format.md](docs/format.md) — a third party must be able to
   write a decoder from it alone.
4. Regenerate the documented robustness tables; keep the old numbers in the
   ADR as the "before".

## Architecture decision records

Decisions that are expensive to reverse are recorded in
[docs/adr/](docs/adr/) — the single embedded format, recovery against the
original image, the zero-dependency core, the screen watermark and its
reader. A new ADR is needed when a change adds, replaces or contradicts one
of them; a bug fix or a refactoring does not need one.

Write it as `docs/adr/NNNN-short-title.md`, numbered sequentially, with the
sections the existing records use:

- **Status** — `proposed` while it is discussed, `accepted` once adopted; an
  ADR that replaces part of an earlier one says so in both files.
- **Date** — the day it was accepted.
- **Context** — the forces at play, the alternatives considered.
- **Decision** — what was chosen, in the present tense.
- **Evidence** — the measurements, when a measurement motivated it.
- **Consequences** — what becomes easier, harder or out of scope.

An accepted ADR is not edited to match a later change; a new record
supersedes it and the old one gains a pointer to its successor. A wording
that never matched the recorded measurements may be corrected, with a note
under the record's date saying what was reworded.

## Security in scope

Before filing an issue about the watermark being removable, the seeds being
readable, or a page that simply does not embed it: those are the documented
boundaries of the tool, not defects. [docs/security-model.md](docs/security-model.md)
says what VeilMark does and does not protect against.

## Licence

VeilMark is released under the [MIT License](LICENSE). Contributions are
assumed to be licensed under the same terms unless stated otherwise; no
contributor licence agreement is required. The algorithm originates from
[`blind_watermark`](https://github.com/guofei9987/blind_watermark) (MIT);
see [NOTICE](NOTICE).
