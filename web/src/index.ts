/**
 * `veilmark` — ESM entry (`dist/index.mjs`).
 *
 * Everything public is re-exported from `core.ts`; the wasm loader is the
 * ESM one (`init()` fetches the wasm next to this file). The CommonJS build
 * uses the same core with `init-cjs.ts`; see `legacy.ts` for the IIFE build.
 */

export * from './core';
export { init, initSync } from './init-esm';
export type { InitOptions } from './init-esm';
export * from './worker-client';
