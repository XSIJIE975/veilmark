#!/usr/bin/env node
/**
 * Smoke test for the built package (run after `npm run build`).
 *
 *   node test/smoke.mjs
 *
 * Covers, in Node >= 18:
 *   - dist/index.cjs  : default init() reads the wasm from disk; embed/extract round trip;
 *                       capacity; E_NOT_DETECTED on a clean image; other error codes
 *   - dist/index.mjs  : default init() refuses file:// with a hint; initSync(bytes|Module);
 *                       init({ wasmUrl }) over http (success, concurrency, retry after failure)
 *   - dist/worker.mjs : the worker protocol, driven through embedInWorker()/extractInWorker()
 *                       against the real worker script running in a fake `self` scope
 *   - veilmark.iife.js: evaluated as a script; auto-initialises from the inline base64
 *
 * Browser-only helpers (canvas / blob / Worker API) are checked for clear errors here and
 * exercised in a real browser separately (see README).
 */

import { createRequire } from 'node:module';
import { readFile, readFileSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const distDir = fileURLToPath(new URL('../dist/', import.meta.url));
const wasmBytes = readFileSync(path.join(distDir, 'veilmark_wasm_bg.wasm'));

let passed = 0;
let failed = 0;
const failures = [];

function check(label, condition, detail = '') {
  if (condition) {
    passed++;
    console.log(`  ok   ${label}${detail ? `  (${detail})` : ''}`);
  } else {
    failed++;
    failures.push(label);
    console.log(`  FAIL ${label}${detail ? `  (${detail})` : ''}`);
  }
}

function equal(label, actual, expected) {
  const ok = Object.is(actual, expected) || JSON.stringify(actual) === JSON.stringify(expected);
  check(label, ok, ok ? String(actual) : `got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`);
}

async function assertRejects(label, fn, pattern) {
  try {
    await fn();
    check(label, false, 'did not throw');
    return undefined;
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    check(label, pattern.test(message), message.split('\n')[0].slice(0, 110));
    return err;
  }
}

/** Deterministic RGBA test image (the same one the wasm smoke test uses). */
function makeImage(width, height) {
  const rgba = new Uint8Array(width * height * 4);
  for (let i = 0; i < rgba.length; i++) rgba[i] = (i * 7919) % 251;
  for (let i = 3; i < rgba.length; i += 4) rgba[i] = (i * 31) % 256; // non-trivial alpha
  return rgba;
}

/** A white page with the screen tile nearest-neighbour scaled to `period` px and repeated. */
function screenShot(tile, width, height, period) {
  const rgba = new Uint8Array(width * height * 4);
  const scale = 256 / period;
  for (let y = 0; y < height; y++) {
    const ty = Math.floor((y + 0.5) * scale) % 256;
    for (let x = 0; x < width; x++) {
      const tx = Math.floor((x + 0.5) * scale) % 256;
      const src = (ty * 256 + tx) * 4;
      const dst = (y * width + x) * 4;
      rgba[dst] = tile[src];
      rgba[dst + 1] = tile[src + 1];
      rgba[dst + 2] = tile[src + 2];
      rgba[dst + 3] = 255;
    }
  }
  return rgba;
}

const W = 320;
const H = 240;
const TEXT = 'id-0000001';
const SEEDS = [1234, 5678];

// ---------------------------------------------------------------------------
// Tiny static server for the fetch-based wasm paths (serves dist/).
// ---------------------------------------------------------------------------
const server = http.createServer((req, res) => {
  const pathname = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
  const file = path.join(distDir, pathname);
  if (!file.startsWith(distDir)) {
    res.writeHead(403).end();
    return;
  }
  readFile(file, (err, data) => {
    if (err) {
      res.writeHead(404).end('not found');
      return;
    }
    res.writeHead(200, { 'Content-Type': file.endsWith('.wasm') ? 'application/wasm' : 'text/javascript' });
    res.end(data);
  });
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const baseUrl = `http://127.0.0.1:${server.address().port}`;
const wasmUrl = `${baseUrl}/veilmark_wasm_bg.wasm`;

// ---------------------------------------------------------------------------
// 1. CommonJS build
// ---------------------------------------------------------------------------
console.log('\n[index.cjs] CommonJS, default init() from disk');
const cjs = require('../dist/index.cjs');
equal('exports the public API', ['init', 'initSync', 'createVeilMark', 'embedBlob', 'extractUrl', 'createWorker', 'embedInWorker', 'capacity', 'version', 'getErrorCode'].every((k) => k in cjs), true);
equal('not ready before init()', cjs.isReady(), false);
await assertRejects('createVeilMark before init() throws a clear error', () => cjs.createVeilMark({ blockSeed: 1, payloadSeed: 2 }), /not initialized/);

const t0 = performance.now();
await cjs.init();
const initMs = performance.now() - t0;
check('init() resolves and marks ready', cjs.isReady(), `${initMs.toFixed(1)} ms`);
await cjs.init();
cjs.initSync(wasmBytes);
check('init() / initSync() are idempotent after init', cjs.isReady());

const wm = cjs.createVeilMark({ blockSeed: SEEDS[0], payloadSeed: SEEDS[1] });
const original = makeImage(W, H);
const pristine = original.slice();
const t1 = performance.now();
const marked = cjs.embedRgba(wm, original, W, H, TEXT);
const embedMs = performance.now() - t1;
const t2 = performance.now();
const got = cjs.extractRgba(wm, marked, W, H);
const extractMs = performance.now() - t2;

equal('round trip: extracted text', got.text, TEXT);
equal('extracted bytes are UTF-8 of the payload', Buffer.from(got.payload).toString('utf8'), TEXT);
equal('payloadHex', got.payloadHex, Buffer.from(TEXT, 'utf8').toString('hex'));
equal('classBytes (16-byte payload class)', got.classBytes, 16);
equal('ber is 0 on a pristine watermarked image', got.ber, 0);
check('confidence is high', got.confidence > 0.9, got.confidence.toFixed(3));
check('original buffer is untouched by embedRgba', !marked.every((b, i) => b === original[i]) && original.every((b, i) => b === pristine[i]));
check('alpha channel is preserved', marked.every((b, i) => i % 4 !== 3 || b === original[i]));
check('pixels differ (watermark present)', marked.some((b, i) => i % 4 !== 3 && b !== original[i]));
console.log(`       embed ${embedMs.toFixed(1)} ms, extract ${extractMs.toFixed(1)} ms (${W}x${H})`);

equal('capacity(320,240) === 1200', cjs.capacity(W, H), 1200);
equal('maxPayloadLen(320,240) === 64', cjs.maxPayloadLen(W, H), 64);
equal('minImageSize(8) === [128,128]', Array.from(cjs.minImageSize(8)), [128, 128]);
equal('minImageSize(0) is empty (invalid)', Array.from(cjs.minImageSize(0)), []);
equal('capacity(0,10) is 0 (invalid)', cjs.capacity(0, 10), 0);
equal("presetSteps('strong') === [48,28]", Array.from(cjs.presetSteps('strong')), [48, 28]);
equal("presetSteps('nope') is empty", Array.from(cjs.presetSteps('nope')), []);
check('version() is a semver string', /^\d+\.\d+\.\d+$/.test(cjs.version()), cjs.version());

const clean = await assertRejects('unwatermarked image -> E_NOT_DETECTED', () => cjs.extractRgba(wm, original, W, H), /^E_NOT_DETECTED: no valid watermark detected/);
equal('getErrorCode(clean) === E_NOT_DETECTED', cjs.getErrorCode(clean), 'E_NOT_DETECTED');
equal('getErrorCode(new Error("x")) === undefined', cjs.getErrorCode(new Error('x')), undefined);

// Strength presets and custom steps
for (const strength of ['light', 'standard', 'strong']) {
  const engine = cjs.createVeilMark({ blockSeed: 1, payloadSeed: 2, strength });
  const out = cjs.embedRgba(engine, original, W, H, `p-${strength}`);
  equal(`preset ${strength}: round trip`, cjs.extractRgba(engine, out, W, H).text, `p-${strength}`);
}
const custom = cjs.createVeilMark({ blockSeed: 1, payloadSeed: 2, strength: { d1: 28, d2: 16 } });
equal('custom steps {28,16} behave like light', cjs.extractRgba(custom, cjs.embedRgba(cjs.createVeilMark({ blockSeed: 1, payloadSeed: 2, strength: 'light' }), original, W, H, 'x'), W, H).text, 'x');
await assertRejects('unknown preset -> E_STRENGTH', () => cjs.createVeilMark({ blockSeed: 1, payloadSeed: 2, strength: 'heavy' }), /^E_STRENGTH:/);
await assertRejects('invalid custom steps -> E_STRENGTH (from wasm)', () => cjs.createVeilMark({ blockSeed: 1, payloadSeed: 2, strength: { d1: 10, d2: 20 } }), /^E_STRENGTH:/);
await assertRejects('non-integer seed -> RangeError', () => cjs.createVeilMark({ blockSeed: 1.5, payloadSeed: 2 }), /blockSeed must be an integer/);
await assertRejects('seed > 2^32-1 -> RangeError', () => cjs.createVeilMark({ blockSeed: 2 ** 32, payloadSeed: 2 }), /blockSeed must be an integer/);

// Wrong keys never decode (CRC gate)
await assertRejects('wrong blockSeed -> E_NOT_DETECTED', () => cjs.extractRgba(cjs.createVeilMark({ blockSeed: 1235, payloadSeed: 5678 }), marked, W, H), /^E_NOT_DETECTED/);
await assertRejects('wrong payloadSeed -> E_NOT_DETECTED', () => cjs.extractRgba(cjs.createVeilMark({ blockSeed: 1234, payloadSeed: 5679 }), marked, W, H), /^E_NOT_DETECTED/);
// Strength is not part of the key: a different preset either fails or decodes with a
// clearly reduced confidence (documented core behaviour).
const wrongStrength = cjs.createVeilMark({ blockSeed: 1234, payloadSeed: 5678, strength: 'strong' });
let loose;
try {
  loose = cjs.extractRgba(wrongStrength, marked, W, H);
} catch (err) {
  loose = err;
}
check(
  'wrong strength: not detected, or detected with reduced confidence',
  loose instanceof Error ? /^E_NOT_DETECTED/.test(loose.message) : loose.confidence < got.confidence,
  loose instanceof Error ? loose.message.slice(0, 60) : `conf ${loose.confidence.toFixed(3)} < ${got.confidence.toFixed(3)}`,
);

// Raw class methods (bypassing the JS pre-checks) and RGB8 extraction
await assertRejects('raw embedRgba with huge dims -> E_IMAGE_TOO_LARGE', () => wm.embedRgba(new Uint8Array(16), 0x40000001, 4, [1]), /^E_IMAGE_TOO_LARGE:/);
await assertRejects('raw embedRgba with zero dims -> E_EMPTY_IMAGE', () => wm.embedRgba(new Uint8Array(0), 0, 0, [1]), /^E_EMPTY_IMAGE:/);
await assertRejects('raw embedRgba with 300-byte payload -> E_PAYLOAD', () => wm.embedRgba(original, W, H, new Uint8Array(300)), /^E_PAYLOAD:/);
const rgb = new Uint8Array(W * H * 3);
for (let p = 0; p < W * H; p++) {
  rgb[p * 3] = marked[p * 4];
  rgb[p * 3 + 1] = marked[p * 4 + 1];
  rgb[p * 3 + 2] = marked[p * 4 + 2];
}
equal('extractRgb (RGB8) finds the payload', wm.extractRgb(rgb, W, H).text, TEXT);
check('blockSoft returns capacity(w,h) metrics', wm.blockSoft(marked, W, H).length === 1200);

// JS-side validation messages
await assertRejects('image above the pixel limit -> E_IMAGE_TOO_LARGE', () => cjs.embedRgba(wm, new Uint8Array(0), 8193, 8192, TEXT), /^E_IMAGE_TOO_LARGE: a 8193x8192 image is 67117056 pixels, more than the 67108864-pixel limit/);
await assertRejects('wrong buffer length -> E_BUFFER_LENGTH', () => cjs.embedRgba(wm, new Uint8Array(100), W, H, TEXT), /^E_BUFFER_LENGTH:/);
await assertRejects('non-positive dims -> E_EMPTY_IMAGE', () => cjs.embedRgba(wm, new Uint8Array(0), -1, 5, TEXT), /^E_EMPTY_IMAGE:/);
await assertRejects('empty payload -> E_PAYLOAD', () => cjs.embedRgba(wm, original, W, H, ''), /^E_PAYLOAD:/);
await assertRejects('payload above the image capacity -> E_PAYLOAD naming the limit', () => cjs.embedRgba(wm, original, W, H, 'x'.repeat(65)), /^E_PAYLOAD: payload of 65 bytes exceeds the 64-byte capacity/);
const tiny = new Uint8Array(8 * 8 * 4);
await assertRejects('tiny image -> E_IMAGE_TOO_SMALL', () => cjs.embedRgba(wm, tiny, 8, 8, 'x'), /^E_IMAGE_TOO_SMALL:/);
await assertRejects('extract on a tiny image -> E_IMAGE_TOO_SMALL (from wasm)', () => cjs.extractRgba(wm, tiny, 8, 8), /^E_IMAGE_TOO_SMALL:/);

// embedRgbaInPlace
const inPlace = makeImage(W, H);
const before = inPlace.slice();
cjs.embedRgbaInPlace(wm, inPlace, W, H, TEXT);
check('embedRgbaInPlace modifies the buffer in place', inPlace.some((b, i) => b !== before[i]));
equal('in-place result extracts', cjs.extractRgba(wm, inPlace, W, H).text, TEXT);

// Max payload for the image
const maxPayload = new Uint8Array(64).map((_, i) => (i * 7 + 3) % 256);
const maxMarked = cjs.embedRgba(wm, original, W, H, maxPayload);
equal('64-byte payload round trip', Array.from(cjs.extractRgba(wm, maxMarked, W, H).payload), Array.from(maxPayload));
equal('non-UTF-8 payload has text === undefined (wasm class)', cjs.extractRgba(wm, maxMarked, W, H).text, undefined);

// Browser-only helpers: clear errors outside the browser
await assertRejects('embedCanvas outside a browser -> clear error', () => cjs.embedCanvas({}, wm, TEXT), /needs a browser canvas/);
await assertRejects('extractBlob outside a browser -> clear error', () => cjs.extractBlob(new Blob([new Uint8Array(8)]), wm), /needs a browser canvas/);
await assertRejects('createWorker outside a browser -> clear error', () => cjs.createWorker(), /needs the Web Worker API/);

// 1080p timing
const big = makeImage(1920, 1080);
const t3 = performance.now();
const bigMarked = cjs.embedRgba(wm, big, 1920, 1080, 'x'.repeat(16));
const t4 = performance.now();
const bigText = cjs.extractRgba(wm, bigMarked, 1920, 1080).text;
const t5 = performance.now();
equal('1080p round trip', bigText, 'x'.repeat(16));
console.log(`       1080p: embed ${(t4 - t3).toFixed(0)} ms, extract ${(t5 - t4).toFixed(0)} ms`);

// ---------------------------------------------------------------------------
// 2. ESM build
// ---------------------------------------------------------------------------
console.log('\n[index.mjs] ESM');
const esm = await import('../dist/index.mjs');
equal('not ready before init', esm.isReady(), false);
await assertRejects('default init() on file:// refuses with a hint (Node has no fetch for file:)', () => esm.init(), /file:\/\/.*Serve the page over http/);
equal('still not ready after the failed init', esm.isReady(), false);
esm.initSync(wasmBytes);
check('initSync(bytes) works', esm.isReady());
await esm.init();
equal('ESM round trip', esm.extractRgba(esm.createVeilMark({ blockSeed: 1, payloadSeed: 2 }), esm.embedRgba(esm.createVeilMark({ blockSeed: 1, payloadSeed: 2 }), original, W, H, 'esm'), W, H).text, 'esm');

const esmModule = await import('../dist/index.mjs?module');
esmModule.initSync(new WebAssembly.Module(wasmBytes));
check('initSync(WebAssembly.Module) works', esmModule.isReady());

const esmHttp = await import('../dist/index.mjs?http');
await esmHttp.init({ wasmUrl });
check('init({ wasmUrl }) over http works', esmHttp.isReady());

const esmConcurrent = await import('../dist/index.mjs?concurrent');
await Promise.all([esmConcurrent.init({ wasmUrl }), esmConcurrent.init({ wasmUrl }), esmConcurrent.init({ wasmUrl })]);
check('concurrent init() calls share one load', esmConcurrent.isReady());

const esmBytes = await import('../dist/index.mjs?bytes');
await esmBytes.init({ wasmUrl: wasmBytes.slice(0) });
check('init({ wasmUrl: bytes }) works', esmBytes.isReady());

const esmRetry = await import('../dist/index.mjs?retry');
await assertRejects('init({ wasmUrl: 404 }) rejects', () => esmRetry.init({ wasmUrl: `${baseUrl}/missing.wasm` }), /404/);
equal('failed init leaves the module usable for a retry', esmRetry.isReady(), false);
await esmRetry.init({ wasmUrl });
check('init() succeeds after a failed attempt', esmRetry.isReady());

// ---------------------------------------------------------------------------
// 2b. CommonJS bundle evaluated like a browser bundler would: no require / __dirname
// ---------------------------------------------------------------------------
console.log('\n[index.cjs] CommonJS in a browser-like scope (no require, no __dirname)');
const cjsModule = { exports: {} };
new Function('module', 'exports', readFileSync(path.join(distDir, 'index.cjs'), 'utf8'))(cjsModule, cjsModule.exports);
const cjsBrowser = cjsModule.exports;
await assertRejects('default init() without fs -> hint to pass wasmUrl / initSync', () => cjsBrowser.init(), /Node fs is unavailable here.*init\(\{ wasmUrl/);
equal('still usable: not marked ready', cjsBrowser.isReady(), false);
await cjsBrowser.init({ wasmUrl });
check('init({ wasmUrl }) works without fs (fetch path)', cjsBrowser.isReady());
equal('round trip through the browser-like CJS instance', cjsBrowser.extractRgba(cjsBrowser.createVeilMark({ blockSeed: 1, payloadSeed: 2 }), cjsBrowser.embedRgba(cjsBrowser.createVeilMark({ blockSeed: 1, payloadSeed: 2 }), original, W, H, 'cjs-browser'), W, H).text, 'cjs-browser');
await assertRejects('createWorker() in that scope -> needs the Web Worker API', () => cjsBrowser.createWorker(), /needs the Web Worker API/);

// ---------------------------------------------------------------------------
// 3. Worker protocol (dist/worker.mjs in a fake `self`, real client code)
// ---------------------------------------------------------------------------
console.log('\n[worker.mjs] worker protocol via embedInWorker()/extractInWorker()');

function startFakeWorker(scriptUrl) {
  // The browser worker script is an ES module that uses `self` and `import.meta.url`;
  // give it a `self` and point import.meta.url at the http server so the default
  // wasm path goes through fetch exactly as it would in a browser.
  const source = readFileSync(path.join(distDir, 'worker.mjs'), 'utf8')
    .replace(/^\/\/# sourceMappingURL=.*$/m, '')
    .replaceAll('import.meta.url', JSON.stringify(scriptUrl));
  let handler = null;
  let totalReplies = 0;
  const replies = [];
  const self = {
    get onmessage() {
      return handler;
    },
    set onmessage(fn) {
      handler = fn;
    },
    postMessage(message, transfer) {
      totalReplies++;
      replies.push({ message, transfer });
    },
  };
  new Function('self', source)(self);
  if (typeof handler !== 'function') throw new Error('worker.mjs did not install self.onmessage');
  const listeners = new Map();
  const worker = {
    postMessage(message, transfer) {
      handler({ data: structuredClone(message, { transfer }) });
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
  };
  const pump = setInterval(() => {
    for (const { message, transfer } of replies.splice(0)) {
      const data = transfer?.length ? structuredClone(message, { transfer }) : message;
      for (const fn of listeners.get('message') ?? []) fn({ data });
    }
  }, 2);
  return { worker, stop: () => clearInterval(pump), get replies() { return totalReplies; } };
}

// Default wasm path (worker resolves ./veilmark_wasm_bg.wasm relative to its own URL)
const fakeA = startFakeWorker(`${baseUrl}/worker.mjs`);
try {
  const input = makeImage(W, H);
  const buffer = input.buffer;
  const out = await cjs.embedInWorker(fakeA.worker, input, W, H, TEXT, SEEDS);
  check('embedInWorker returns watermarked pixels', out instanceof Uint8Array && out.length === W * H * 4);
  check('input buffer was transferred (detached)', input.byteLength === 0 && buffer.detached === true);
  equal('main thread extracts the worker-embedded image', cjs.extractRgba(wm, out, W, H).text, TEXT);
  const outCopy = out.slice(); // `out` is detached by the next call (default transfer)
  const result = await cjs.extractInWorker(fakeA.worker, out, W, H, SEEDS);
  equal('extractInWorker text', result.text, TEXT);
  equal('extractInWorker payloadHex', result.payloadHex, Buffer.from(TEXT).toString('hex'));
  equal('extractInWorker classBytes', result.classBytes, 16);
  check('extractInWorker ber/confidence are numbers', typeof result.ber === 'number' && typeof result.confidence === 'number');
  check('worker initialises without a wasmUrl (resolves next to its own URL)', fakeA.replies >= 2 && result.text === TEXT, `${fakeA.replies} replies`);

  const kept = makeImage(W, H);
  const out2 = await cjs.embedInWorker(fakeA.worker, kept, W, H, TEXT, SEEDS, 'strong', { transfer: false });
  check('{ transfer: false } keeps the input intact', kept.byteLength === W * H * 4);
  equal('strength passed to the worker', (await cjs.extractInWorker(fakeA.worker, out2.slice(), W, H, SEEDS, 'strong')).text, TEXT);
  const looseWorker = await cjs.extractInWorker(fakeA.worker, outCopy.slice(), W, H, SEEDS, 'light').then(
    (r) => r,
    (err) => err,
  );
  check(
    'wrong strength in worker: not detected or reduced confidence',
    looseWorker instanceof Error ? /^E_NOT_DETECTED/.test(looseWorker.message) : looseWorker.confidence < result.confidence,
  );

  await assertRejects('clean image in worker -> E_NOT_DETECTED', () => cjs.extractInWorker(fakeA.worker, makeImage(W, H), W, H, SEEDS), /^E_NOT_DETECTED/);
  await assertRejects('bad dims in worker -> E_BUFFER_LENGTH', () => cjs.embedInWorker(fakeA.worker, makeImage(16, 16), 16, 15, TEXT, SEEDS), /^E_BUFFER_LENGTH/);
  await assertRejects('oversized payload in worker -> E_PAYLOAD', () => cjs.embedInWorker(fakeA.worker, makeImage(W, H), W, H, 'x'.repeat(65), SEEDS), /^E_PAYLOAD/);
  await assertRejects('bad seeds in worker -> RangeError', () => cjs.embedInWorker(fakeA.worker, makeImage(W, H), W, H, TEXT, [1.5, 2]), /blockSeed must be an integer/);
  // Two requests in flight on one worker are correlated by id.
  const [r1, r2] = await Promise.all([
    cjs.extractInWorker(fakeA.worker, out2.slice(), W, H, SEEDS, 'strong'),
    cjs.extractInWorker(fakeA.worker, outCopy.slice(), W, H, SEEDS),
  ]);
  check('concurrent requests on one worker resolve independently', r1.text === TEXT && r2.text === TEXT);
} finally {
  fakeA.stop();
}

// Explicit wasmUrl (what the Blob-worker form sends)
const fakeB = startFakeWorker('blob:http://localhost/ignored');
try {
  const out = await cjs.embedInWorker(fakeB.worker, makeImage(W, H), W, H, TEXT, SEEDS, undefined, { wasmUrl });
  equal('inline-form worker initialises from message.wasmUrl', (await cjs.extractInWorker(fakeB.worker, out, W, H, SEEDS)).text, TEXT);
} finally {
  fakeB.stop();
}

// Inline worker source is embedded in both bundles for the Blob fallback
const workerFile = readFileSync(path.join(distDir, 'worker.mjs'), 'utf8').replace(/^\/\/# sourceMappingURL=.*$/m, '').trimEnd();
for (const name of ['index.mjs', 'index.cjs']) {
  const text = readFileSync(path.join(distDir, name), 'utf8');
  const blobLiteral = /new Blob\(\[(['"])([\s\S]*?)\1\],\{type:"text\/javascript"\}\)/.exec(text);
  check(
    `${name} embeds the worker source for the Blob fallback`,
    blobLiteral !== null && blobLiteral[2].includes('.onmessage=') && blobLiteral[2].length > workerFile.length * 0.9,
    blobLiteral ? `${blobLiteral[2].length} chars inlined` : 'no Blob literal',
  );
}

// ---------------------------------------------------------------------------
// 4. IIFE build
// ---------------------------------------------------------------------------
console.log('\n[veilmark.iife.js] classic script');
const iifeCode = readFileSync(path.join(distDir, 'veilmark.iife.js'), 'utf8');
const VeilMark = new Function(`${iifeCode}\nreturn VeilMark;`)();
check('window.VeilMark is auto-initialised from the inline wasm', VeilMark.isReady());
equal('IIFE version()', VeilMark.version(), cjs.version());
const legacyEngine = VeilMark.createVeilMark({ blockSeed: SEEDS[0], payloadSeed: SEEDS[1] });
equal('IIFE round trip', VeilMark.extractRgba(legacyEngine, VeilMark.embedRgba(legacyEngine, original, W, H, TEXT), W, H).text, TEXT);
equal('IIFE extraction matches the CJS build on the same pixels', VeilMark.extractRgba(legacyEngine, marked, W, H).text, TEXT);
await VeilMark.init();
VeilMark.initSync(wasmBytes);
check('IIFE init()/initSync() are no-ops once ready', VeilMark.isReady());
equal('IIFE error codes', VeilMark.getErrorCode(new Error('E_X: y')), 'E_X');
await assertRejects('IIFE embedCanvas outside a browser -> clear error', () => VeilMark.embedCanvas({}, legacyEngine, TEXT), /needs a browser canvas/);
for (const key of ['init', 'initSync', 'createVeilMark', 'embedCanvas', 'extractCanvas', 'embedBlob', 'extractBlob', 'embedUrl', 'extractUrl', 'capacity', 'maxPayloadLen', 'minImageSize', 'presetSteps', 'version', 'VeilMark']) {
  check(`IIFE exposes ${key}`, typeof VeilMark[key] === 'function');
}

server.close();

// --- bitmap (image watermark) helpers ------------------------------------
{
  const { packBitmap, unpackBitmap, bitmapCapacity, createVeilMark, embedRgba, extractRgba } = cjs;
  const w = 13, h = 7, bits = new Uint8Array(w * h);
  for (let i = 0; i < bits.length; i++) bits[i] = i % 3 === 0 ? 1 : 0;
  const packed = packBitmap(w, h, bits);
  check('bitmap: packed length', packed.length === Math.ceil((w * h) / 8));
  check('bitmap: MSB-first packing', packed[0] === 0b10010010, String(packed[0].toString(2)));
  const back = unpackBitmap(packed, w, h);
  check('bitmap: pack/unpack roundtrip', back.length === bits.length && back.every((v, i) => v === bits[i]));
  check('bitmap: capacity 320x240 = 512 px', bitmapCapacity(320, 240) === 512);

  // end-to-end: a 20x20 logo (400 bits = 50 bytes → S64) on a 320x240 image
  const lw = 20, lh = 20, logo = new Uint8Array(lw * lh);
  for (let y = 0; y < lh; y++) {
    for (let x = 0; x < lw; x++) {
      logo[y * lw + x] = x === 0 || y === 0 || x === lw - 1 || y === lh - 1 || x === y ? 1 : 0;
    }
  }
  const img = new Uint8Array(320 * 240 * 4);
  for (let i = 0; i < img.length; i++) img[i] = (i * 7919) % 251;
  const engine = createVeilMark({ blockSeed: 99, payloadSeed: 77 });
  const marked = embedRgba(engine, img, 320, 240, packBitmap(lw, lh, logo));
  const got = extractRgba(engine, marked, 320, 240);
  const logoBack = unpackBitmap(got.payload, lw, lh);
  check('bitmap: logo roundtrip through the image', logoBack.every((v, i) => v === logo[i]));
}

// --- screen watermark tile (the whole page) -------------------------------
{
  const seeds = { blockSeed: SEEDS[0], payloadSeed: SEEDS[1] };
  const id = cjs.packScreenId('123456');
  equal('packScreenId: two digits per byte, zero-padded on the left', Array.from(id), [0x00, 0x12, 0x34, 0x56]);
  equal('packScreenId: eight digits fill every byte', Array.from(cjs.packScreenId('12345678')), [0x12, 0x34, 0x56, 0x78]);
  equal('packScreenId: keeps the leading zeros of an id', Array.from(cjs.packScreenId('001234')), [0x00, 0x00, 0x12, 0x34]);
  await assertRejects('packScreenId: nine digits -> RangeError', () => cjs.packScreenId('123456789'), /1\.\.=8 decimal digits, got "123456789"/);
  await assertRejects('packScreenId: letters -> RangeError', () => cjs.packScreenId('a1'), /1\.\.=8 decimal digits/);
  await assertRejects('packScreenId: empty -> RangeError', () => cjs.packScreenId(''), /1\.\.=8 decimal digits/);

  const tile = cjs.screenTileRgba(id, seeds);
  equal('screenTileRgba: 256×256 RGBA', tile.length, 256 * 256 * 4);
  const levels = new Set();
  let wellFormed = true;
  for (let i = 0; i < tile.length; i += 4) {
    levels.add(tile[i]);
    if (tile[i] !== tile[i + 1] || tile[i] !== tile[i + 2] || tile[i + 3] !== 255) wellFormed = false;
  }
  check('screenTileRgba: opaque and grey', wellFormed);
  equal('screenTileRgba: only the levels 253, 254, 255', [...levels].sort(), [253, 254, 255]);
  equal('SCREEN_TILE_PX / SCREEN_MAX_PAYLOAD', [cjs.SCREEN_TILE_PX, cjs.SCREEN_MAX_PAYLOAD], [256, 4]);
  equal(
    'screenTileRgba: deterministic',
    Buffer.compare(Buffer.from(cjs.screenTileRgba(id, seeds)), Buffer.from(tile)),
    0,
  );
  equal(
    'screenTileRgba: bytes === string payload',
    Buffer.compare(Buffer.from(cjs.screenTileRgba(new TextEncoder().encode('1234'), seeds)), Buffer.from(cjs.screenTileRgba('1234', seeds))),
    0,
  );
  equal(
    'screenTileRgba: a short payload is padded with zero bytes',
    Buffer.compare(
      Buffer.from(cjs.screenTileRgba(new Uint8Array([0x12, 0x34, 0x56]), seeds)),
      Buffer.from(cjs.screenTileRgba(new Uint8Array([0x12, 0x34, 0x56, 0]), seeds)),
    ),
    0,
  );
  check(
    'screenTileRgba: payload and seeds change the tile',
    Buffer.compare(Buffer.from(tile), Buffer.from(cjs.screenTileRgba(cjs.packScreenId('123457'), seeds))) !== 0 &&
      Buffer.compare(Buffer.from(tile), Buffer.from(cjs.screenTileRgba(id, { blockSeed: 1, payloadSeed: 1 }))) !== 0,
  );
  await assertRejects('screenTileRgba: 5 bytes -> E_PAYLOAD', () => cjs.screenTileRgba('12345', seeds), /^E_PAYLOAD: the screen tile carries 1\.\.=4 bytes, got 5/);
  await assertRejects('screenTileRgba: empty -> E_PAYLOAD', () => cjs.screenTileRgba('', seeds), /^E_PAYLOAD: the screen tile carries 1\.\.=4 bytes, got 0/);
  await assertRejects('screenTileRgba: bad seed -> RangeError', () => cjs.screenTileRgba('x', { blockSeed: 1.5, payloadSeed: 1 }), /blockSeed must be an integer/);
  await assertRejects('screenTileBlob outside a browser -> clear error', () => cjs.screenTileBlob(id, seeds), /needs a browser canvas/);
  equal(
    'IIFE screenTileRgba matches the CJS build',
    Buffer.compare(Buffer.from(VeilMark.screenTileRgba(VeilMark.packScreenId('123456'), seeds)), Buffer.from(tile)),
    0,
  );
  for (const key of ['packScreenId', 'screenTileRgba', 'screenTileImageData', 'screenTileBlob']) {
    check(`IIFE exposes ${key}`, typeof VeilMark[key] === 'function');
  }

  // --- reading a screenshot (screen watermark) ---------------------------
  const shot = screenShot(tile, 1024, 768, 256);
  const read = cjs.screenProbeRgba(shot, 1024, 768, seeds);
  equal('screenProbeRgba: detected', read.detected, true);
  equal('screenProbeRgba: payloadHex', read.payloadHex, '00123456');
  equal('screenProbeRgba: payload bytes', Array.from(read.payload), [0x00, 0x12, 0x34, 0x56]);
  check('screenProbeRgba: payload is a Uint8Array', read.payload instanceof Uint8Array);
  check('screenProbeRgba: tilePx ≈ 256', Math.abs(read.tilePx - 256) < 0.5, String(read.tilePx));
  equal('screenProbeRgba: origin', read.origin, [0, 0]);
  check('screenProbeRgba: pilotZ > 8', read.pilotZ > 8, read.pilotZ.toFixed(2));
  check('screenProbeRgba: flatCoverage ≈ 1', read.flatCoverage > 0.9, read.flatCoverage.toFixed(3));
  equal('screenProbeRgba: berEstimate 0', read.berEstimate, 0);
  check('screenProbeRgba: confidence is a number', typeof read.confidence === 'number' && read.confidence > 0);
  check('screenProbeRgba: tried lists the folded periods', Array.isArray(read.tried) && read.tried.length > 0);
  check('screenProbeRgba: text is the payload as UTF-8', typeof read.text === 'string' && read.text.length === 4);

  const at = cjs.screenProbeRgba(shot, 1024, 768, { ...seeds, tilePx: 256 });
  equal('screenProbeRgba: known tilePx reads the same payload', at.payloadHex, '00123456');
  equal('screenProbeRgba: known tilePx is reported back', at.tilePx, 256);
  check('screenProbeRgba: known tilePx folds exactly once', at.tried.length === 1, String(at.tried.length));

  const scaled = screenShot(tile, 1536, 1152, 384);
  const readScaled = cjs.screenProbeRgba(scaled, 1536, 1152, seeds);
  equal('screenProbeRgba: 1.5× screenshot payload', readScaled.payloadHex, '00123456');
  check('screenProbeRgba: 1.5× screenshot period ≈ 384', Math.abs(readScaled.tilePx - 384) < 0.5, String(readScaled.tilePx));

  // Known period keeps this miss off the (slow) full search; the white page
  // below is the one case that exercises it.
  const wrong = cjs.screenProbeRgba(shot, 1024, 768, { ...seeds, blockSeed: seeds.blockSeed + 1, tilePx: 256 });
  equal('screenProbeRgba: wrong keys detect nothing', wrong.detected, false);
  equal('screenProbeRgba: miss payloadHex is empty', wrong.payloadHex, '');
  equal('screenProbeRgba: miss payload is empty', wrong.payload.length, 0);
  equal('screenProbeRgba: miss text is null', wrong.text, null);
  equal('screenProbeRgba: miss origin is null', wrong.origin, null);
  equal('screenProbeRgba: miss berEstimate is null', wrong.berEstimate, null);

  const white = new Uint8Array(512 * 384 * 4).fill(255);
  const blank = cjs.screenProbeRgba(white, 512, 384, seeds);
  equal('screenProbeRgba: plain white page detects nothing', blank.detected, false);
  check('screenProbeRgba: plain white page is flat', blank.flatCoverage > 0.9, blank.flatCoverage.toFixed(3));
  check('screenProbeRgba: plain white page has no pilot lock', blank.pilotZ < 8, blank.pilotZ.toFixed(2));
  check('screenProbeRgba: a miss still lists what was tried', blank.tried.length > 0);

  await assertRejects('screenProbeRgba: zero dims -> E_EMPTY_IMAGE', () => cjs.screenProbeRgba(new Uint8Array(0), 0, 0, seeds), /^E_EMPTY_IMAGE:/);
  await assertRejects('screenProbeRgba: wrong buffer length -> E_BUFFER_LENGTH', () => cjs.screenProbeRgba(new Uint8Array(100), 10, 10, seeds), /^E_BUFFER_LENGTH:/);
  await assertRejects('screenProbeRgba: over 2^24 pixels -> E_IMAGE_TOO_LARGE', () => cjs.screenProbeRgba(new Uint8Array(0), 4096, 4097, seeds), /^E_IMAGE_TOO_LARGE:/);
  await assertRejects('screenProbeRgba: tilePx 50 -> E_TILE_PERIOD', () => cjs.screenProbeRgba(shot, 1024, 768, { ...seeds, tilePx: 50 }), /^E_TILE_PERIOD:/);
  await assertRejects('screenProbeRgba: tilePx NaN -> E_TILE_PERIOD', () => cjs.screenProbeRgba(shot, 1024, 768, { ...seeds, tilePx: Number.NaN }), /^E_TILE_PERIOD:/);
  await assertRejects(
    'screenProbeRgba: tilePx as a string -> E_TILE_PERIOD naming the value',
    () => cjs.screenProbeRgba(shot, 1024, 768, { ...seeds, tilePx: '256' }),
    /^E_TILE_PERIOD: tilePx must be a finite number in 96\.\.=768 px, got "256"/,
  );
  equal(
    'screenProbeRgba: tilePx null means "not given" (auto-search)',
    cjs.screenProbeRgba(shot, 1024, 768, { ...seeds, tilePx: null }).payloadHex,
    '00123456',
  );
  await assertRejects('screenProbeRgba: bad seed -> RangeError', () => cjs.screenProbeRgba(shot, 1024, 768, { ...seeds, blockSeed: 1.5 }), /blockSeed must be an integer/);

  equal('screenExtractRgba: hit', cjs.screenExtractRgba(shot, 1024, 768, seeds).payloadHex, '00123456');
  await assertRejects('screenExtractRgba: miss -> E_NOT_DETECTED', () => cjs.screenExtractRgba(white, 512, 384, seeds), /^E_NOT_DETECTED:/);

  await assertRejects('screenProbeBlob outside a browser -> clear error', () => cjs.screenProbeBlob(new Blob(), seeds), /needs a browser canvas/);
  await assertRejects('screenExtractBlob outside a browser -> clear error', () => cjs.screenExtractBlob(new Blob(), seeds), /needs a browser canvas/);
  await assertRejects('screenProbeCanvas outside a browser -> clear error', () => cjs.screenProbeCanvas({}, seeds), /needs a browser canvas/);
  await assertRejects('screenProbeImage outside a browser -> clear error', () => cjs.screenProbeImage({}, seeds), /needs a browser canvas/);
  await assertRejects('screenProbeUrl outside a browser -> clear error', () => cjs.screenProbeUrl('/x.png', seeds), /needs a browser canvas/);
  equal(
    'SCREEN_MIN_TILE_PX / SCREEN_MAX_TILE_PX / SCREEN_MAX_PIXELS',
    [cjs.SCREEN_MIN_TILE_PX, cjs.SCREEN_MAX_TILE_PX, cjs.SCREEN_MAX_PIXELS],
    [96, 768, 1 << 24],
  );
  equal(
    'IIFE screenProbeRgba matches the CJS build',
    VeilMark.screenProbeRgba(shot, 1024, 768, seeds).payloadHex,
    '00123456',
  );
  for (const key of ['screenProbeRgba', 'screenProbeBlob', 'screenProbeCanvas', 'screenProbeImage', 'screenProbeUrl', 'screenExtractRgba', 'screenExtractBlob']) {
    check(`IIFE exposes ${key}`, typeof VeilMark[key] === 'function');
  }
}

// Summary last: every assertion above must be able to fail the run.
console.log(`\n${passed} passed, ${failed} failed`);
if (failed) {
  console.log('failures:\n  ' + failures.join('\n  '));
  process.exit(1);
}
