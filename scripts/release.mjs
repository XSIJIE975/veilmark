#!/usr/bin/env node
// Publishes one release: npm package + Rust crates, in dependency order.
// Idempotent — a version already on the registry is skipped, so a retried
// workflow does not fail. Set DRY_RUN=1 to do everything except upload.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { compareVersions } from './lib/semver.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const dryRun = process.env.DRY_RUN === '1';
const version = JSON.parse(readFileSync(resolve(root, 'package.json'), 'utf8')).version;
const crates = ['veilmark-core', 'veilmark-attacks', 'veilmark-recover', 'veilmark-wasm', 'veilmark-cli'];
// `npm` is a .cmd shim on Windows; Node refuses to exec it directly, and
// `shell: true` triggers a deprecation warning (args are concatenated). Go
// through cmd.exe instead, which keeps args as an array.
const win = process.platform === 'win32';
const NPM = 'npm';

const run = (cmd, args, opts = {}) =>
  execFileSync(cmd, args, { cwd: root, stdio: 'inherit', ...opts });
const capture = (cmd, args, opts = {}) =>
  execFileSync(cmd, args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], ...opts }).trim();
const runNpm = (args, opts = {}) =>
  win
    ? run(process.env.ComSpec ?? 'cmd.exe', ['/d', '/s', '/c', NPM, ...args], opts)
    : run(NPM, args, opts);
const captureNpm = (args, opts = {}) => {
  const trimmed = win
    ? capture(process.env.ComSpec ?? 'cmd.exe', ['/d', '/s', '/c', NPM, ...args], opts)
    : capture(NPM, args, opts);
  return trimmed;
};
const sleep = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

function step(name) {
  console.log(`\n== ${name}`);
}

// 1. One version everywhere, and a tag that matches it.
step('version check');
run('node', ['scripts/sync-versions.mjs', '--check']);
const ref = process.env.GITHUB_REF_NAME ?? '';
if (ref.startsWith('v') && ref !== `v${version}`) {
  console.error(`tag ${ref} does not match version ${version}`);
  process.exit(1);
}
console.log(`releasing ${version}${dryRun ? ' (dry run)' : ''}`);

// 2. Gates. CI already runs these; a release re-checks because publishing is
//    irreversible.
step('tests');
run('cargo', ['test', '--workspace', '--release']);

step('build wasm + web package');
run('wasm-pack', ['build', 'crates/veilmark-wasm', '--release', '--target', 'web', '--out-dir', '../../web/pkg']);
runNpm(['install', '--no-audit', '--no-fund'], { cwd: resolve(root, 'web') });
runNpm(['run', 'build'], { cwd: resolve(root, 'web') });
runNpm(['test'], { cwd: resolve(root, 'web') });

// 3. npm: skip when the exact version is already published.
step(`npm publish veilmark@${version}`);
let npmHas = false;
try {
  npmHas = captureNpm(['view', `veilmark@${version}`, 'version']) === version;
} catch {
  npmHas = false;
}
if (npmHas) console.log(`veilmark@${version} already on npm, skipping`);
else if (dryRun) console.log('dry run: would run npm publish');
else runNpm(['publish', '--access', 'public'], { cwd: resolve(root, 'web') });

// 4. crates.io, dependency order. The index lags a few seconds between
//    crates, so a dependent's first attempt can fail with "no matching
//    package"; retry instead of failing the release.
for (const name of crates) {
  step(`cargo publish ${name}@${version}`);
  let existing = null;
  try {
    const body = capture('curl', ['-sf', '-A', 'veilmark-release', `https://crates.io/api/v1/crates/${name}`]);
    const info = JSON.parse(body);
    existing = (info.versions ?? []).find((v) => v.num === version)?.num ?? null;
    const max = info.crate?.max_stable_version || info.crate?.max_version;
    // Only refuse when the registry is *ahead* of us — a plain bump
    // (0.1.0 -> 0.1.1) is exactly what we are here to publish.
    if (max && !existing && compareVersions(max, version) > 0) {
      console.error(`${name} is at ${max} on crates.io, newer than ${version}; refusing to publish`);
      process.exit(1);
    }
  } catch {
    existing = null; // 404: first publish
  }
  if (existing) {
    console.log(`${name}@${version} already on crates.io, skipping`);
    continue;
  }
  if (dryRun) {
    console.log('dry run: would run cargo publish');
    continue;
  }
  let published = false;
  for (let attempt = 1; attempt <= 6 && !published; attempt += 1) {
    try {
      // Capture instead of inherit so a failure can be classified below.
      const out = execFileSync(
        'cargo',
        ['publish', '-p', name, '--registry', 'crates-io', '--locked'],
        { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] },
      );
      if (out.trim()) console.log(out.trim());
      published = true;
    } catch (err) {
      const output = `${err.stdout ?? ''}\n${err.stderr ?? ''}`;
      console.error(output.trim());
      // Index propagation ("no matching package") is transient; an
      // unverified email, a bad token or a taken name is not — retrying it
      // just wastes two minutes and buries the real message.
      const transient = [
        /no matching package/i,
        /failed to select a version/i,
        /could not connect/i,
        /timed? ?out/i,
        /status 5\d\d/i,
      ].some((re) => re.test(output));
      if (!transient) {
        console.error(`${name}: non-retryable failure (see above); stopping`);
        process.exit(1);
      }
      if (attempt === 6) throw new Error(`cargo publish ${name} failed after 6 attempts`);
      console.log(`retrying ${name} in 20 s (index propagation)…`);
      sleep(20_000);
    }
  }
  // Give the index a moment before the next crate depends on this one.
  if (published && name !== crates[crates.length - 1]) sleep(15_000);
}

step('done');
console.log(dryRun ? `dry run complete for ${version}` : `published ${version}`);
