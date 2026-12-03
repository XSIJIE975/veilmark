#!/usr/bin/env node
// Keeps one version across the three places that carry it:
//   package.json (release version, managed by changesets)
//   web/package.json (npm package)
//   Cargo.toml ([workspace.package] and the internal dependency pins)
//
// `node scripts/sync-versions.mjs`        rewrite web/Cargo to match package.json
// `node scripts/sync-versions.mjs --check` fail (exit 1) if they disagree
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const check = process.argv.includes('--check');
const read = (p) => readFileSync(resolve(root, p), 'utf8');
const write = (p, s) => writeFileSync(resolve(root, p), s, 'utf8');

const version = JSON.parse(read('package.json')).version;
if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error(`package.json has a non-semver version: ${version}`);
  process.exit(1);
}

const problems = [];
const sync = (path, before, after, what) => {
  if (before === after) return after;
  if (check) problems.push(`${path}: ${what} is out of sync (expected ${version})`);
  else {
    write(path, after);
    console.log(`updated ${path}: ${what} -> ${version}`);
  }
  return after;
};

// --- web/package.json -------------------------------------------------------
{
  const path = 'web/package.json';
  const before = read(path);
  const pkg = JSON.parse(before);
  if (pkg.version !== version) {
    pkg.version = version;
    // Preserve the 2-space layout the file already uses.
    sync(path, before, JSON.stringify(pkg, null, 2) + '\n', 'version');
  }
}

// --- Cargo.toml -------------------------------------------------------------
{
  const path = 'Cargo.toml';
  const before = read(path);
  let after = before.replace(
    /(\[workspace\.package\][\s\S]*?\nversion = ")[^"]+(")/,
    `$1${version}$2`,
  );
  after = after.replace(
    /(veilmark-(?:core|attacks|recover) = \{ path = "[^"]+", version = ")[^"]+(")/g,
    `$1${version}$2`,
  );
  sync(path, before, after, '[workspace.package] / dependency pins');
}

// --- Cargo.lock -------------------------------------------------------------
// A version bump makes Cargo.lock stale, and the MSRV job runs with --locked.
// `cargo update --workspace` only re-resolves the workspace members (no
// third-party churn); in check mode `cargo metadata --locked` fails if stale.
try {
  if (check) {
    execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'], {
      cwd: root,
      stdio: ['ignore', 'ignore', 'pipe'],
    });
  } else {
    execFileSync('cargo', ['update', '--workspace'], {
      cwd: root,
      stdio: ['ignore', 'ignore', 'pipe'],
    });
  }
} catch (err) {
  if (check) problems.push('Cargo.lock is stale — run `npm run version` and commit the lock');
  else {
    console.error(err.stderr?.toString() ?? err.message);
    process.exit(1);
  }
}

if (problems.length) {
  console.error(`version check failed:\n  ${problems.join('\n  ')}`);
  process.exit(1);
}
console.log(check ? `versions agree: ${version}` : `synced to ${version}`);
