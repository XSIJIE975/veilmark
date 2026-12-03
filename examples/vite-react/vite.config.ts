import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  // Keep veilmark out of dependency pre-bundling: the package locates its wasm and
  // its worker with `new URL('./x', import.meta.url)`, which must stay relative to
  // the real files in node_modules/veilmark/dist (see web/README.md → Bundler notes).
  optimizeDeps: { exclude: ['veilmark'] },
});
