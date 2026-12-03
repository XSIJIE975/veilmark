# VeilMark — vanilla `<script>` tag example

No build step, no bundler, no server: open `index.html` directly from disk
(`file://`). The single script `web/dist/veilmark.iife.js` carries the wasm
inline as base64 and exposes `window.VeilMark` (auto-initialised on load).

```html
<script src="../../web/dist/veilmark.iife.js"></script>
<script>
  const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
  VeilMark.embedCanvas(canvas, wm, 'user-10086');          // in place
  const { text, confidence } = VeilMark.extractCanvas(canvas, wm);
</script>
```

Prerequisite: build the package once (`cd web && npm install && npm run build`), or point
the `<script src>` at a published copy of `veilmark/dist/veilmark.iife.js`.
