# 0010 — MIT licence, no contributor licence agreement

- **Status**: accepted
- **Date**: 2026-12-01

## Context

The project is published under a permissive licence, and the algorithm comes
from `blind_watermark`, also MIT. A project can ask contributors to sign a
contributor licence agreement on top of its licence; that adds a step to
every contribution and an administrator to every merge.

## Decision

VeilMark is released under the MIT licence. Contributions are accepted under
the same terms, with no contributor licence agreement: a pull request is
taken as consent to the licence of the files it touches.

The upstream attribution is kept in `NOTICE`: the algorithm originates from
`blind_watermark` (MIT, © 2019 郭飞), and the third-party components linked
into the npm package's WebAssembly module are listed with their licences.

## Consequences

- A contribution needs no paperwork beyond the pull request itself.
- The licence text and the attribution travel with the npm package from the
  next release on: the build copies `LICENSE` and `NOTICE` into the published
  directory. Versions published before that copy existed carry the licence
  field in `package.json` but not the files.
- Removing either file from a distribution would break the licence's
  conditions; both are held in the repository and in the tarball.
