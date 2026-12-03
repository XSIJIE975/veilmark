/**
 * CommonJS loader (Node >= 18): reads `veilmark_wasm_bg.wasm` from the
 * directory of this file and instantiates it synchronously, so
 * `require('veilmark')` + `await init()` works with no further setup.
 *
 * `fs` / `path` are pulled through a guarded `require` inside a function so
 * that browser bundlers which resolve the CommonJS build do not try (and
 * fail) to polyfill Node builtins at build time; those callers get a clear
 * error pointing at `init({ wasmUrl })` / `initSync(bytes)` instead.
 */

import wasmInit, { initSync as wasmInitSync, type InitInput, type SyncInitInput } from '../pkg/veilmark_wasm.js';
import { isReady, markReady } from './ready';

export type { InitInput, SyncInitInput };

export interface InitOptions {
  /**
   * Optional wasm source (URL, `Request`, `Response`, bytes or module).
   * When omitted, the wasm shipped next to this file is read from disk.
   */
  wasmUrl?: InitInput;
}

let initPromise: Promise<void> | null = null;

type NodeRequire = (id: string) => unknown;

function loadNodeModule(id: string): unknown {
  const req: NodeRequire | undefined = typeof require === 'function' ? require : undefined;
  if (!req) return undefined;
  try {
    return req(id);
  } catch {
    return undefined;
  }
}

function readBundledWasm(): Uint8Array {
  const fs = loadNodeModule('node:fs') as { readFileSync(path: string): Uint8Array } | undefined;
  const path = loadNodeModule('node:path') as { join(...parts: string[]): string } | undefined;
  if (!fs || !path || typeof __dirname === 'undefined') {
    throw new Error(
      'veilmark: init() could not read veilmark_wasm_bg.wasm from disk because Node fs is unavailable here. ' +
        'In Node, require the package normally (npm i veilmark). In a browser bundler that resolves the CommonJS ' +
        "build, pass the wasm explicitly: await init({ wasmUrl: new URL('veilmark/dist/veilmark_wasm_bg.wasm', import.meta.url) }) or initSync(bytes).",
    );
  }
  return fs.readFileSync(path.join(__dirname, 'veilmark_wasm_bg.wasm'));
}

/** Idempotent; loads from disk by default, or from `options.wasmUrl`. */
export async function init(options: InitOptions = {}): Promise<void> {
  if (isReady()) return;
  if (options.wasmUrl !== undefined) {
    if (!initPromise) {
      initPromise = wasmInit({ module_or_path: options.wasmUrl }).then(
        () => {
          markReady();
        },
        (err: unknown) => {
          initPromise = null;
          throw err;
        },
      );
    }
    return initPromise;
  }
  const bytes = readBundledWasm();
  wasmInitSync({ module: bytes });
  markReady();
}

/** Synchronous alternative to `init()` for raw bytes or a compiled module. */
export function initSync(module: SyncInitInput): void {
  wasmInitSync({ module });
  markReady();
}
