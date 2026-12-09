<!-- Thanks for contributing. CONTRIBUTING.md explains the workflow; the checklist below mirrors CI. -->

## What does this change, and why?

Fixes #

## Type of change

- [ ] Bug fix
- [ ] New capability
- [ ] Documentation
- [ ] Build, CI or release tooling
- [ ] Other

## Checklist

- [ ] Tests cover the change, or the description says why none are needed.
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace --release` pass.
- [ ] `cd web && npm run build && npm test` pass, when the npm package or its README changed.
- [ ] User-visible behaviour is documented — in English, and in `docs/zh/` or `README.zh-CN.md` where those pages describe it.
- [ ] A changeset describes the change (`npm run changeset`). Not needed for typos or formatting; a documentation fix that changes what users are told does need one.
- [ ] A change to the embedded format has an ADR in `docs/adr/`, a `payload::VERSION` bump and an updated `docs/format.md`.
- [ ] Examples, tests and documentation use placeholder identifiers only — no real ids, hostnames or personal data.

## Measurements

<!-- For claims about robustness, speed or size: the command that reproduces them, and on what. -->
