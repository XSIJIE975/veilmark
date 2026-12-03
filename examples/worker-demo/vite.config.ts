import { defineConfig } from 'vite';

export default defineConfig({
  // Keep veilmark out of dependency pre-bundling: the package locates its wasm and
  // its worker with `new URL('./x', import.meta.url)`, which must stay relative to
  // the real files in node_modules/veilmark/dist (see web/README.md → Bundler notes).
  optimizeDeps: { exclude: ['veilmark'] },
  // `createWorker()` builds a *module* worker (`new Worker(url, { type: 'module' })`),
  // so the worker bundle must be ESM rather than Vite's default IIFE.
  worker: { format: 'es' },
});
