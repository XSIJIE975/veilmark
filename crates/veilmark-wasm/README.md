# veilmark-wasm

WebAssembly bindings for [`veilmark-core`](https://crates.io/crates/veilmark-core)
(wasm-bindgen): embed a payload into RGBA pixels, extract it, build the
screen-watermark tile and read a page screenshot — the same implementation the
CLI uses, compiled for the browser.

Most callers want the npm package [`veilmark`](https://www.npmjs.com/package/veilmark),
which wraps this crate with a framework-free JavaScript/TypeScript layer (ESM,
CommonJS, a single-file IIFE build and a Worker client). Depend on this crate
directly only if you drive `wasm-bindgen` yourself.

Part of [VeilMark](https://github.com/XSIJIE975/veilmark). The crate depends
on `wasm-bindgen` and `console_error_panic_hook` only; its size is held to a
budget in CI. See the [integration guide](https://github.com/XSIJIE975/veilmark/blob/main/docs/integration.md)
and [web/README.md](https://github.com/XSIJIE975/veilmark/blob/main/web/README.md).
License: MIT.
