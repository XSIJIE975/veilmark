# Releasing

Maintainer runbook: the one-time repository configuration, and what to do per
release. Versions themselves are managed by changesets — the checklist is in
[development.md](development.md#release-checklist), the day-to-day flow in
[`.changeset/README.md`](../.changeset/README.md).

## One-time repository configuration

These steps need repository admin rights; they cannot be automated from the
command line with a normal `repo` token. Steps 1 and 2 are done for this
repository; step 3 is a recommendation that only takes effect once the
repository is on a plan that offers it. The list is here so another
maintainer, or a fork, can reproduce them.

### 1. Workflow permissions

**Settings → Actions → General → Workflow permissions**

- select **Read and write permissions** (the version workflow pushes a branch
  and opens a pull request; the release workflow writes a GitHub release);
- tick **Allow GitHub Actions to create and approve pull requests** —
  without it `changesets/action` cannot open the "Version Packages" PR and
  the version job fails with `Resource not accessible by integration`.

### 2. Registry authentication

| Registry | Credential | Where it lives |
|---|---|---|
| npm | none — Trusted Publishing (OIDC) | configured once on npmjs.com; `release.yml` requests `id-token: write` |
| crates.io | `CARGO_REGISTRY_TOKEN` | Settings → Secrets and variables → Actions → New repository secret |
| GitHub | `GITHUB_TOKEN` | provided by Actions; no secret needed |

**crates.io token** — crates.io → Account Settings → API Tokens → New Token,
scopes **publish-new** and **publish-update**, restricted to the five
`veilmark-*` crate names. The crate list of a token cannot be edited after
creation.

**npm Trusted Publishing** — npmjs.com → package `veilmark` → **Settings →
Trusted publishing**. These fields cannot be edited after creation:

| Field | Value |
|---|---|
| Publisher | GitHub Actions |
| Organization or user | `XSIJIE975` |
| Repository | `veilmark` |
| Workflow filename | `release.yml` |
| Environment name | empty |
| Allowed actions | **Allow npm publish** (dist-tag not needed) |

No npm token is stored in the repository. `release.yml` upgrades npm to 11
(11.5+ is required for Trusted Publishing) and writes the `.npmrc` auth line
only when an `NPM_TOKEN` secret exists — so the workflow publishes with OIDC
by default and falls back to a token if one is re-created:

**Fallback token** (npmjs.com → Access Tokens → Generate New Token →
Granular Access Token): name `veilmark-github-actions`, **Bypass
two-factor authentication** checked (CI cannot answer an OTP), permissions
**Read and write (publish and stage)**, packages **Only select packages →
`veilmark`**, expiration 90 days. Store it as the `NPM_TOKEN` secret, and
delete the secret again once OIDC works.

### 3. Branch protection (recommended)

Rulesets are available for public repositories on every plan; a private
repository needs GitHub Pro or a paid plan for them, so this step may have to
wait until the repository is public.

**Settings → Rules → New branch ruleset** (or **Settings → Branches → Add
rule**) for `main`:

- require a pull request before merging;
- require the `CI` checks to pass (`Rust (ubuntu-latest)`, `Rust
  (windows-latest)`, `MSRV (rust-version)`, `wasm bundle + size budget`,
  `Web package`, `Examples build`, `CLI end-to-end`, `Release scripts`);
- require branches to be up to date.

This keeps the version PR from merging on a broken tree.

### 4. Package ownership

The npm name `veilmark` and the five `veilmark-*` crates belong to the
maintainer's registry accounts. Moving them is an account operation on
npmjs.com / crates.io, not a repository setting; whoever holds publish rights
must also be a member of the trusted-publisher organisation or be the user
named above.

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
git tag vX.Y.Z
git push origin vX.Y.Z
```

`Release` runs: version check → full tests → wasm + web build → `npm publish`
→ `cargo publish` for `veilmark-core`, `veilmark-attacks`, `veilmark-recover`,
`veilmark-wasm`, `veilmark-cli` (dependency order, 15 s spacing, retries on
index propagation) → GitHub release attached to the tag, with this version's
`CHANGELOG.md` section as its body and the generated "What's Changed" list
below it.

### Rehearsal and recovery

- Dry run from the Actions tab: **Release → Run workflow → dry_run: true**.
  It builds and tests, prints what it would publish, and uploads nothing.
  Locally: `DRY_RUN=1 node scripts/release.mjs`.
- `scripts/release.mjs` is idempotent: versions already on npm/crates.io are
  skipped, so re-running a failed release is safe. It also refuses to publish
  a version *lower* than the registry's newest.
- A failed tag run can be **re-run** as-is for a transient failure (index
  propagation, network). Re-running reuses the original commit, so when the
  fix is a code change: push it to `main`, then **Release → Run workflow**
  with `dry_run` off. That run publishes what is still missing from `main`
  and attaches the GitHub release to the existing `vX.Y.Z` tag.
- If crates.io index propagation outpaces the 6 × 20 s retries, re-run the
  workflow after a minute; already-published crates are skipped.

### Verifying a release

```console
npm view veilmark version
cargo search veilmark-core --limit 1
gh release view vX.Y.Z
```

Install what users will install, once:

```console
mkdir /tmp/verify && cd /tmp/verify && npm init -y
npm i veilmark@X.Y.Z
node -e "(async () => { const v = require('veilmark'); await v.init(); console.log(v.version()); })()"
```

## Troubleshooting

**Account and token errors.** These are registry settings, not code, and
retrying does not help (the release script stops immediately on both):

| Error | Cause | Fix |
|---|---|---|
| `400 A verified email address is required to publish crates to crates.io` | the crates.io account has no verified email | crates.io → Settings → Profile → set the email → click the link in the inbox |
| `403 this token does not have the required permissions to perform this action` | the API token is restricted to a **crate list** that does not include this crate | create a new token with **Crates left empty** (or all five names listed) and update `CARGO_REGISTRY_TOKEN` |

**Registry and network errors.**

- `no matching package named veilmark-core` on the next crate: crates.io
  index propagation, transient, retried by the script.
- `npm` warns about `repository.url` unless it is written
  `git+https://github.com/OWNER/REPO.git`; a publish still succeeds but the
  metadata is rewritten.
- A package mirror may lag behind registry.npmjs.org; check the registry
  itself (`curl -s https://registry.npmjs.org/veilmark`) before concluding
  that a publish is missing.
- After the first publish from a new account, tighten everything: crates.io
  token scopes → the five names; npm → Trusted Publishing (no token to
  rotate).
