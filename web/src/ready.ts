/**
 * Module-level "wasm is instantiated" flag shared by every entry format.
 *
 * The generated glue keeps its own `wasm` variable private, so the package
 * tracks readiness itself; `init-esm.ts`, `init-cjs.ts` and `legacy.ts` call
 * `markReady()` once the instance exists. Kept in its own file so that it is
 * not part of the public surface (`core.ts` re-exports `isReady` only).
 */

let ready = false;

/** True once `init()` resolved or `initSync()` returned. */
export function isReady(): boolean {
  return ready;
}

/** Called by the format-specific loaders after instantiation. */
export function markReady(): void {
  ready = true;
}

/** Throws a uniform "not initialized" error when the wasm is not loaded yet. */
export function ensureReady(fn: string): void {
  if (!ready) {
    throw new Error(
      `veilmark: wasm is not initialized. Await init() (or call initSync(bytes)) before ${fn}().`,
    );
  }
}
