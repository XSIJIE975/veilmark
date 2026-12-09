# Changesets

Every user-visible change needs a changeset, which is what the release PR is
built from.

```console
npm run changeset        # answer 2–3 questions, commit the new .changeset/*.md
```

`npm run version` (run by CI on `main`) does three things together:

1. `changeset version` bumps `package.json`, writes `CHANGELOG.md`, and
   deletes the consumed changeset files;
2. `scripts/sync-versions.mjs` copies that version into `Cargo.toml`
   (`[workspace.package]` and the internal dependency pins) and
   `web/package.json`, then refreshes `Cargo.lock`;
3. the result lands in the "Version Packages" pull request, so the Rust and
   npm versions can never drift.

Merging that PR and pushing the `vX.Y.Z` tag runs `.github/workflows/release.yml`
(publish to crates.io + npm + GitHub Release). Running the same script locally
with `--check` verifies the three versions agree:

```console
npm run check-versions
```

Use `patch` for fixes, `minor` for new capabilities, `major` for format or API
breaks (a format break also needs `docs/format.md` and `payload::VERSION`
updated).
