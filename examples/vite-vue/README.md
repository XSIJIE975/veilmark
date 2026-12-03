# VeilMark — Vue 3 + Vite example

Minimal app: pick an image, embed a payload with `embedBlob`, preview the
watermarked PNG, read it back with `extractBlob`. The wasm loading / engine
lifecycle lives in `src/composables/useVeilMark.ts`.

```bash
npm install        # installs vue, vite and the local package ("veilmark": "file:../../web")
npm run dev        # http://localhost:5173
```

Requires `web/dist` to exist: `cd ../../web && npm install && npm run build` once.

Note `optimizeDeps.exclude: ['veilmark']` in `vite.config.ts`: the package finds its
wasm and worker via `new URL('./x', import.meta.url)`, which must resolve relative to the
real files in `node_modules/veilmark/dist` (see `web/README.md` → *Bundler notes*).
