#!/usr/bin/env node
/**
 * Builds `dist/` for the `veilmark` package with esbuild + tsc.
 *
 *   index.mjs          ESM bundle; init() fetches ./veilmark_wasm_bg.wasm next to it
 *   index.cjs          CommonJS bundle; init() reads the wasm from __dirname (Node >= 18)
 *   worker.mjs         module worker (embed / extract off the main thread)
 *   veilmark.iife.js   single classic-script file, wasm inlined as base64
 *   *.d.ts             `tsc --emitDeclarationOnly` (strict)
 *   veilmark_wasm_bg.wasm, veilmark_wasm.d.ts   copied from pkg/ (never modified)
 *   LICENSE, NOTICE                    copied from the repository root
 *
 * Usage: node build.mjs
 */

import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';
import { build } from 'esbuild';

const root = path.dirname(fileURLToPath(import.meta.url));
const dist = path.join(root, 'dist');
const pkgDir = path.join(root, 'pkg');
const wasmFile = path.join(pkgDir, 'veilmark_wasm_bg.wasm');
const wasmTypes = path.join(pkgDir, 'veilmark_wasm.d.ts');
const require = createRequire(import.meta.url);
// TypeScript 7 does not export './bin/tsc' from its package; resolve the
// shim through the `bin` entry that both 5.x and 7.x declare.
const tscCli = path.resolve(
  path.dirname(require.resolve('typescript/package.json')),
  require('typescript/package.json').bin.tsc,
);

/** Shared esbuild options. `platform: 'neutral'` keeps the output free of Node/browser assumptions. */
const shared = {
  absWorkingDir: root,
  bundle: true,
  minify: true,
  target: 'es2020',
  platform: 'neutral',
  sourcemap: true,
  legalComments: 'none',
  charset: 'utf8',
  // The wasm glue references `import.meta.url` for its own default path, which the
  // cjs/iife builds never take (they always pass an explicit module). Silence the
  // "import.meta is not available" warnings for those two formats.
  logOverride: { 'empty-import-meta': 'silent' },
};

function runTsc(args) {
  execFileSync(process.execPath, [tscCli, ...args], { stdio: 'inherit', cwd: root });
}

/** Rewrites `../pkg/veilmark_wasm.js` type imports to the d.ts copied into dist/. */
function fixTypeImports(file) {
  const before = readFileSync(file, 'utf8');
  const after = before.replaceAll("'../pkg/veilmark_wasm.js'", "'./veilmark_wasm.js'");
  if (after !== before) writeFileSync(file, after);
}

function sizeTable() {
  const rows = [];
  for (const name of readdirSync(dist).sort()) {
    const file = path.join(dist, name);
    if (!statSync(file).isFile()) continue;
    const data = readFileSync(file);
    rows.push({ name, raw: data.length, gzip: gzipSync(data, { level: 9 }).length });
  }
  const w = Math.max(...rows.map((r) => r.name.length), 4);
  const pad = (n) => n.toLocaleString('en-US').padStart(10);
  console.log(`\n  ${'file'.padEnd(w)}  ${'raw (B)'.padStart(10)}  ${'gzip (B)'.padStart(10)}`);
  for (const r of rows) console.log(`  ${r.name.padEnd(w)}  ${pad(r.raw)}  ${pad(r.gzip)}`);
}

async function main() {
  console.log('> tsc (strict typecheck)');
  runTsc(['-p', 'tsconfig.json']);

  console.log('> clean dist/');
  rmSync(dist, { recursive: true, force: true });
  mkdirSync(dist, { recursive: true });

  console.log('> tsc --emitDeclarationOnly');
  runTsc(['-p', 'tsconfig.build.json']);
  for (const name of readdirSync(dist)) {
    if (name.endsWith('.d.ts')) fixTypeImports(path.join(dist, name));
  }
  copyFileSync(wasmTypes, path.join(dist, 'veilmark_wasm.d.ts'));

  console.log('> esbuild worker.mjs');
  // Built first: its text is inlined into index.mjs / index.cjs for the Blob-worker fallback.
  await build({
    ...shared,
    entryPoints: ['src/worker.ts'],
    outfile: path.join(dist, 'worker.mjs'),
    format: 'esm',
    define: { __VEILMARK_WORKER_SOURCE__: '""' },
  });
  const workerSource = readFileSync(path.join(dist, 'worker.mjs'), 'utf8')
    .replace(/^\/\/# sourceMappingURL=.*$/m, '')
    .trimEnd();

  for (const [entry, outfile, format] of [
    ['src/index.ts', 'index.mjs', 'esm'],
    ['src/index.cjs.ts', 'index.cjs', 'cjs'],
  ]) {
    console.log(`> esbuild ${outfile}`);
    await build({
      ...shared,
      entryPoints: [entry],
      outfile: path.join(dist, outfile),
      format,
      define: { __VEILMARK_WORKER_SOURCE__: JSON.stringify(workerSource) },
    });
  }

  console.log('> esbuild veilmark.iife.js (wasm inlined as base64)');
  const wasmBase64 = readFileSync(wasmFile).toString('base64');
  await build({
    ...shared,
    entryPoints: ['src/legacy.ts'],
    outfile: path.join(dist, 'veilmark.iife.js'),
    format: 'iife',
    globalName: 'VeilMark',
    define: { __VEILMARK_WASM_B64__: JSON.stringify(wasmBase64) },
  });

  console.log('> copy wasm, licence and notice');
  copyFileSync(wasmFile, path.join(dist, 'veilmark_wasm_bg.wasm'));
  // The npm tarball is `files: ["dist", "README.md"]`. LICENSE and NOTICE live
  // at the repository root, so they are copied in here: the published package
  // has to carry the licence text and the upstream attribution with it.
  const repoRoot = path.join(root, '..');
  copyFileSync(path.join(repoRoot, 'LICENSE'), path.join(dist, 'LICENSE'));
  copyFileSync(path.join(repoRoot, 'NOTICE'), path.join(dist, 'NOTICE'));

  sizeTable();
}

main().catch((err) => {
  console.error(err instanceof Error ? err.message : err);
  process.exit(1);
});
