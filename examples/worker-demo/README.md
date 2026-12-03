# VeilMark — Web Worker demo (Vite, vanilla TS)

Embeds a payload into a generated 1920×1080 frame and extracts it back, timing the
main thread against `createWorker()` + `embedInWorker()` / `extractInWorker()`.
Toggle *inline* to use the Blob-worker form instead of `new URL('./worker.mjs', import.meta.url)`.

```bash
npm install        # installs vite and the local package ("veilmark": "file:../../web")
npm run dev        # http://localhost:5173
```

Requires `web/dist` to exist: `cd ../../web && npm install && npm run build` once.

Two Vite settings matter here (see `vite.config.ts`):

- `optimizeDeps.exclude: ['veilmark']` — the package finds its wasm and worker through
  `new URL('./x', import.meta.url)`, which must resolve relative to the real files in
  `node_modules/veilmark/dist`.
- `worker.format: 'es'` — `createWorker()` creates a *module* worker, so the worker bundle
  must be ESM instead of Vite's default IIFE.
