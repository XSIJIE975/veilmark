/**
 * `veilmark` — CommonJS entry (`dist/index.cjs`): same surface as `index.ts`
 * with the Node-oriented wasm loader (`fs.readFileSync` + `initSync`).
 */

export * from './core';
export { init, initSync } from './init-cjs';
export type { InitOptions } from './init-cjs';
export * from './worker-client';
