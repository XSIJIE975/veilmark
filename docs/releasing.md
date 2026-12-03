# Releasing

Operator runbook: what to configure once, and what to do per release.

## One-time repository configuration

These steps need repository admin rights; they cannot be automated from the
command line with a normal `repo` token.

### 1. Workflow permissions

**Settings → Actions → General → Workflow permissions**

- select **Read and write permissions** (the version workflow pushes a branch
  and opens a pull request; the release workflow writes a GitHub release);
- tick **Allow GitHub Actions to create and approve pull requests** —
  without it `changesets/action` cannot open the "Version Packages" PR and
  the version job fails with `Resource not accessible by integration`.

### 2. Secrets

**Settings → Secrets and variables → Actions → New repository secret**

| Secret | What it is | How to get it |
|---|---|---|
| `CARGO_REGISTRY_TOKEN` | crates.io API token | crates.io → Account Settings → API Tokens → New Token, scopes **publish-new** and **publish-update**, restricted to the five `veilmark-*` crate names |
| `NPM_TOKEN` | npm automation token | npmjs.com → Access Tokens → Generate New Token → **Automation**; the `veilmark` package must exist or be creatable by that account |

`GITHUB_TOKEN` is provided by Actions; no secret is needed for it.

### 3. Branch protection (recommended)

**Settings → Branches → Add rule** for `main`:

- require a pull request before merging;
- require the `CI` checks to pass (`Rust (ubuntu-latest)`, `MSRV`, `wasm
  bundle`, `Web package`, `Examples build`, `CLI end-to-end`);
- require branches to be up to date.

This keeps the version PR from merging on a broken tree.

### 4. npm package ownership

The first publish must come from an account that owns the `veilmark` name on
npm (checked free at the time of writing). If you publish from an
organisation, add `"publishConfig": { "access": "public" }` (already set) and
ensure the token belongs to a member with publish rights.

## Per-release procedure

```console
npm run changeset          # describe the change, pick patch/minor/major
git add .changeset && git commit -m "chore: changeset"
git push
```

CI opens/updates **chore: version packages**. Merging it bumps
`package.json`, regenerates `CHANGELOG.md`, and `scripts/sync-versions.mjs`
copies the version into `Cargo.toml` (workspace + internal pins) and
`web/package.json`, refreshing `Cargo.lock`.

Then tag the merge commit:

```console
git checkout main && git pull
git tag v0.1.1
git push origin v0.1.1
```

`Release` runs: version check → full tests → wasm + web build → `npm publish`
→ `cargo publish` for `veilmark-core`, `veilmark-attacks`, `veilmark-recover`,
`veilmark-wasm`, `veilmark-cli` (dependency order, 15 s spacing, retries on
index propagation) → GitHub release with generated notes.

### Rehearsal and recovery

- Dry run from the Actions tab: **Release → Run workflow → dry_run: true**.
  It builds and tests, prints what it would publish, and uploads nothing.
- `scripts/release.mjs` is idempotent: versions already on npm/crates.io are
  skipped, so re-running a failed release is safe. It also refuses to publish
  if the registry already has a *newer* version.
- If crates.io index propagation outpaces the 6 × 20 s retries, re-run the
  workflow after a minute; already-published crates are skipped.

### Verifying a release

```console
npm view veilmark version
cargo search veilmark-core --limit 1
gh release view v0.1.1
```
