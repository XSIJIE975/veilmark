# 0009 — One version number, managed by changesets

- **Status**: accepted
- **Date**: 2026-12-01

## Context

VeilMark is published as five crates and one npm package, and they must agree
version for version: `veilmark-cli` embeds the same code as the npm package,
and the release workflow publishes one version of everything. Bumping six
version fields by hand drifts, and a mismatch is found only when a crate
fails to build against a version that was never published.

## Decision

The root `package.json` is the single source of the version. [changesets](https://github.com/changesets/changesets)
collects a description of every user-visible change and opens a *Version
Packages* pull request that applies them; `scripts/sync-versions.mjs` copies
the resulting number into `web/package.json`, `Cargo.toml` (the workspace
version and the internal dependency pins) and refreshes `Cargo.lock`.

Releases are cut by tag: pushing `vX.Y.Z` runs the release workflow, which
tests, builds the wasm and the web package, publishes to npm and crates.io in
dependency order, and creates the GitHub release. Publishing to npm uses
Trusted Publishing (OIDC); nothing long-lived is stored for it.

## Consequences

- There is one version to state in a bug report, and no combination of crate
  and npm versions can exist.
- Every user-visible change carries a description that becomes the changelog
  entry; a change without a changeset does not change the version.
- All packages move together, so a patch to one crate publishes all six
  artifacts. That is the price of the single number.
- A release is a tag on a commit whose tests have already run; the workflow
  is idempotent, so a failed run can be re-run.
- The release checklist is in
  [development.md](../development.md#release-checklist). The settings on the
  npm, crates.io and GitHub accounts belong to whoever publishes and are not
  kept in the repository.
