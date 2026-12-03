#!/usr/bin/env node
// Validates the plain-<script> example without a browser:
//   1. every inline <script> body must parse as JavaScript;
//   2. the referenced build artifact must exist.
// Runtime behaviour (canvas, file input) needs a browser; the Vite examples
// are compiled for that, this one is a single static file.
import { readFileSync, existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const htmlPath = resolve(here, 'vanilla-script-tag/index.html');
const html = readFileSync(htmlPath, 'utf8');

let failed = 0;
const fail = (msg) => {
  console.error(`not ok - ${msg}`);
  failed += 1;
};

// 1. External scripts must point at a file that exists.
for (const m of html.matchAll(/<script[^>]*\bsrc="([^"]+)"/g)) {
  const src = m[1];
  if (/^https?:|^\/\//.test(src)) continue; // CDN path, not checked here
  const p = resolve(dirname(htmlPath), src);
  if (!existsSync(p)) fail(`missing script ${src} (resolved ${p})`);
  else console.log(`ok - script exists: ${src}`);
}

// 2. Inline scripts must parse. `new Function` compiles without executing,
// so DOM/global references are fine.
const inline = [...html.matchAll(/<script(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/g)];
if (inline.length === 0) fail('no inline <script> found');
inline.forEach((m, i) => {
  try {
    new Function(m[1]);
    console.log(`ok - inline script ${i + 1} parses (${m[1].trim().split('\n').length} lines)`);
  } catch (err) {
    fail(`inline script ${i + 1}: ${err.message}`);
  }
});

if (failed) {
  console.error(`${failed} check(s) failed`);
  process.exit(1);
}
console.log('vanilla example OK');
