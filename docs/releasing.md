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
| `NPM_TOKEN` | npm **Granular Access Token** (classic Automation tokens are being retired) | see below |
| `GITHUB_TOKEN` | provided by Actions | no secret needed |

**Creating `NPM_TOKEN`** (npmjs.com → Access Tokens → Generate New Token → Granular Access Token):

| Field | Value |
|---|---|
| Token name | `veilmark-github-actions` |
| Bypass two-factor authentication | **checked** — CI cannot answer an OTP |
| Permissions | **Read and write (publish and stage)** — `stage only` cannot publish |
| Select packages | **All packages** for the first release (`veilmark` does not exist yet, so it cannot be selected) |
| Organizations | No access |
| Expiration | **90 days** (the maximum for write tokens) |

After the first successful publish, tighten it: a token with **Only select
packages and scopes → `veilmark`** (or Trusted Publishing, below).

### Trusted Publishing (recommended after the first release)

A granular token expires within 90 days. Once `veilmark` exists on npm, switch
to OIDC so there is no token to rotate:

1. npmjs.com → package `veilmark` → **Settings → Trusted publishing → Add
   trusted publisher**;
2. fill exactly — **these fields cannot be edited after creation**:

   | Field | Value |
   |---|---|
   | Publisher | GitHub Actions |
   | Organization or user | `XSIJIE975` |
   | Repository | `veilmark` |
   | Workflow filename | `release.yml` |
   | Environment name | empty |
   | Allowed actions | **Allow npm publish** (dist-tag not needed) |

3. delete the `NPM_TOKEN` secret. npm shows **Pending validation** until one
   release publishes through OIDC; the workflow logs
   `npm auth: OIDC (trusted publishing)` on success. If OIDC ever fails,
   re-create the secret and the same workflow falls back to it automatically.

`release.yml` requests `id-token: write`, upgrades npm to 11, and writes the
`.npmrc` auth line only when a token is actually used — so the same workflow
publishes with a token today and with OIDC afterwards, no code change.

### 3. Branch protection (recommended)

**Settings → Rules → New branch ruleset** (or **Settings → Branches → Add
rule**) for `main`:

- require a pull request before merging;
- require the `CI` checks to pass (`Rust (ubuntu-latest)`, `Rust
  (windows-latest)`, `MSRV (rust-version)`, `wasm bundle + size budget`,
  `Web package`, `Examples build`, `CLI end-to-end`, `Release scripts`);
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
index propagation) → GitHub release attached to the tag, with this version's
`CHANGELOG.md` section as its body and the generated "What's Changed" list
below it.

### Rehearsal and recovery

- Dry run from the Actions tab: **Release → Run workflow → dry_run: true**.
  It builds and tests, prints what it would publish, and uploads nothing.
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
gh release view v0.1.1
```

Install what users will install, once:

```console
mkdir /tmp/verify && cd /tmp/verify && npm init -y
npm i veilmark@X.Y.Z --registry=https://registry.npmjs.org
node -e "const v=require('veilmark'); console.log(v.version())"
```

## First-release troubleshooting

These two rejections are account settings, not code, and retrying does not
help (the release script now stops immediately on both):

| Error | Cause | Fix |
|---|---|---|
| `400 A verified email address is required to publish crates to crates.io` | the crates.io account has no verified email | crates.io → Settings → Profile → set the email → click the link in the inbox |
| `403 this token does not have the required permissions to perform this action` | the API token is restricted to a **crate list** that does not include this crate | create a new token with **Crates left empty** (or all five names listed) and update `CARGO_REGISTRY_TOKEN`; editing the list in place is not offered |

Other first-release notes:

- `npm` warns about `repository.url` unless it is written
  `git+https://github.com/OWNER/REPO.git`; a publish still succeeds but the
  metadata is rewritten.
- crates.io index propagation can take ~15 s; `no matching package named
  veilmark-core` on the next crate is transient and is retried.
- The npm package name was free on registry.npmjs.org when this was written,
  but a mirror may show an unrelated older version; always check
  `curl -s https://registry.npmjs.org/veilmark`.
- After the first publish, tighten everything: crates.io token scopes → the
  five names; npm → Trusted Publishing (no token to rotate).
