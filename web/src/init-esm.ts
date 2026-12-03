/**
 * ESM loader: fetches `veilmark_wasm_bg.wasm` next to this module
 * (`new URL('./veilmark_wasm_bg.wasm', import.meta.url)`) unless the caller
 * passes `wasmUrl`. Bundlers recognise the `new URL(..., import.meta.url)`
 * form and emit the file as an asset.
 */

import wasmInit, { initSync as wasmInitSync, type InitInput, type SyncInitInput } from '../pkg/veilmark_wasm.js';
import { isReady, markReady } from './ready';

export type { InitInput, SyncInitInput };

export interface InitOptions {
  /**
   * Where to load the wasm from: a URL / path, a `Request`, a `Response`,
   * raw bytes or a precompiled `WebAssembly.Module`. Defaults to the file
   * shipped next to this module.
   */
  wasmUrl?: InitInput;
}

let initPromise: Promise<void> | null = null;

/** The wasm URL bundled next to this module. */
function defaultWasmUrl(): URL {
  const url = new URL('./veilmark_wasm_bg.wasm', import.meta.url);
  if (url.protocol === 'file:') {
    throw new Error(
      `veilmark: init() cannot fetch the wasm from a file:// URL (${url.href}). Serve the page over http(s), ` +
        "use the inline build ('veilmark/iife'), or load the bytes yourself: initSync(bytes) / init({ wasmUrl: 'https://…/veilmark_wasm_bg.wasm' }).",
    );
  }
  return url;
}

/**
 * Loads and instantiates the wasm module. Idempotent: concurrent and repeated
 * calls share one promise; a failed load can be retried.
 */
export async function init(options: InitOptions = {}): Promise<void> {
  if (isReady()) return;
  if (!initPromise) {
    const source = options.wasmUrl ?? defaultWasmUrl();
    initPromise = wasmInit({ module_or_path: source }).then(
      () => {
        markReady();
      },
      (err: unknown) => {
        initPromise = null; // allow retrying after a network failure
        throw err;
      },
    );
  }
  return initPromise;
}

/** Synchronous alternative to `init()` for raw bytes or a compiled module. */
export function initSync(module: SyncInitInput): void {
  wasmInitSync({ module });
  markReady();
}
