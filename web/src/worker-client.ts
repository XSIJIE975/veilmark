/**
 * Client side of the module worker in `worker.ts`.
 *
 * `createWorker()` prefers the idiomatic
 * `new Worker(new URL('./worker.mjs', import.meta.url), { type: 'module' })`
 * (bunders such as Vite / webpack detect this pattern and bundle the file).
 * When `import.meta.url` is unavailable in the current bundle (CommonJS or
 * IIFE output, where bundlers replace `import.meta` with `{}`) it falls back
 * to a Blob worker built from the worker source text that `build.mjs`
 * inlines into this module; `inline: true` forces that form.
 */

import type { Payload, StrengthSpec } from './core';

/**
 * Source text of `dist/worker.mjs`, injected by `build.mjs`. Empty in the
 * worker bundle itself (a worker never spawns a nested worker).
 */
declare const __VEILMARK_WORKER_SOURCE__: string;

/** `[blockSeed, payloadSeed]` pair, as sent over the worker protocol. */
export type Seeds = [blockSeed: number, payloadSeed: number];

/** Request message understood by `veilmark/worker`. */
export interface WorkerRequest {
  id: number;
  op: 'embed' | 'extract';
  seeds: Seeds;
  strength?: StrengthSpec;
  width: number;
  height: number;
  /** Transferred to the worker. */
  rgba: Uint8Array;
  payload?: Payload;
  /** Optional wasm location for the worker's first message. */
  wasmUrl?: string;
}

/** Plain (structured-clone friendly) extraction result. */
export interface WorkerExtracted {
  payload: Uint8Array;
  payloadHex: string;
  /** `null` when the payload is not valid UTF-8. */
  text: string | null;
  classBytes: number;
  ber: number;
  confidence: number;
}

export type WorkerResponse =
  | { id: number; ok: true; rgba?: Uint8Array; extracted?: WorkerExtracted }
  | { id: number; ok: false; error: string; name?: string };

export interface CreateWorkerOptions {
  /** Force the Blob (inline source) form instead of `new URL(..., import.meta.url)`. */
  inline?: boolean;
  /** Wasm URL handed to the worker (inline form only; the URL form resolves it itself). */
  wasmUrl?: string | URL;
}

export interface WorkerCallOptions {
  /**
   * Transfer the pixel buffer to the worker (zero copy, but the caller's
   * `Uint8Array` is detached afterwards). Default `true`.
   */
  transfer?: boolean;
  /** Wasm URL for the worker's first message (only needed for inline workers created without one). */
  wasmUrl?: string;
}

interface WorkerState {
  pending: Map<number, { resolve: (value: WorkerResponse) => void; reject: (err: unknown) => void }>;
  wasmUrl?: string;
}

/* @__PURE__ */ const states = new WeakMap<Worker, WorkerState>();
let nextId = 1;

function rejectAll(state: WorkerState, err: Error): void {
  for (const entry of state.pending.values()) entry.reject(err);
  state.pending.clear();
}

function stateOf(worker: Worker): WorkerState {
  const existing = states.get(worker);
  if (existing) return existing;

  const state: WorkerState = { pending: new Map() };
  states.set(worker, state);
  worker.addEventListener('message', (event: MessageEvent<WorkerResponse>) => {
    const data = event.data as WorkerResponse | undefined;
    if (!data || typeof data.id !== 'number') return;
    const entry = state.pending.get(data.id);
    if (!entry) return;
    state.pending.delete(data.id);
    if (data.ok) entry.resolve(data);
    else {
      const err = new Error(data.error) as Error & { name?: string };
      if (data.name) err.name = data.name;
      entry.reject(err);
    }
  });
  worker.addEventListener('error', (event: ErrorEvent) => {
    rejectAll(state, new Error(`veilmark: worker error: ${event.message || 'unknown error'}`));
  });
  worker.addEventListener('messageerror', () => {
    rejectAll(state, new Error('veilmark: worker message could not be deserialized'));
  });
  return state;
}

function request(worker: Worker, message: WorkerRequest, transfer: Transferable[]): Promise<WorkerResponse> {
  const state = stateOf(worker);
  return new Promise<WorkerResponse>((resolve, reject) => {
    state.pending.set(message.id, { resolve, reject });
    try {
      worker.postMessage(message, transfer);
    } catch (err) {
      state.pending.delete(message.id);
      throw err;
    }
  });
}

function defaultWasmUrl(): string | undefined {
  try {
    return new URL('./veilmark_wasm_bg.wasm', import.meta.url).href;
  } catch {
    return undefined;
  }
}

/**
 * Creates the VeilMark module worker. In Node there is no Web Worker API;
 * call `embedRgba` / `extractRgba` directly instead.
 */
export function createWorker(options: CreateWorkerOptions = {}): Worker {
  if (typeof Worker === 'undefined') {
    throw new Error(
      'veilmark: createWorker() needs the Web Worker API (browser). In Node the main thread is already off the UI thread; use embedRgba()/extractRgba() directly.',
    );
  }
  let workerUrl: URL | undefined;
  if (!options.inline) {
    try {
      workerUrl = new URL('./worker.mjs', import.meta.url);
    } catch {
      workerUrl = undefined; // import.meta.url unavailable in this bundle
    }
  }

  if (workerUrl) {
    const worker = new Worker(workerUrl, { type: 'module' });
    if (options.wasmUrl !== undefined) stateOf(worker).wasmUrl = String(options.wasmUrl);
    return worker;
  }

  const wasmUrl = options.wasmUrl !== undefined ? String(options.wasmUrl) : defaultWasmUrl();
  if (!wasmUrl) {
    throw new Error(
      'veilmark: createWorker({ inline: true }) needs options.wasmUrl in this bundle (import.meta.url is unavailable here), e.g. new URL("veilmark/dist/veilmark_wasm_bg.wasm", location.href).href',
    );
  }
  if (typeof Blob === 'undefined' || typeof URL.createObjectURL !== 'function') {
    throw new Error('veilmark: the inline worker form needs Blob and URL.createObjectURL(), which this runtime lacks.');
  }
  const url = URL.createObjectURL(new Blob([__VEILMARK_WORKER_SOURCE__], { type: 'text/javascript' }));
  const worker = new Worker(url, { type: 'module' });
  stateOf(worker).wasmUrl = wasmUrl;
  return worker;
}

/**
 * Embeds `payload` into `rgba` inside the worker and resolves with the
 * watermarked pixels (a new `Uint8Array`, transferred back).
 *
 * By default the input buffer is transferred, so `rgba` is detached on
 * return; pass `{ transfer: false }` (a copy) or a copy of the pixels to keep it.
 */
export function embedInWorker(
  worker: Worker,
  rgba: Uint8Array,
  width: number,
  height: number,
  payload: Payload,
  seeds: Seeds,
  strength?: StrengthSpec,
  options: WorkerCallOptions = {},
): Promise<Uint8Array> {
  const state = stateOf(worker);
  const id = nextId++;
  const message: WorkerRequest = {
    id,
    op: 'embed',
    seeds,
    strength,
    width,
    height,
    rgba,
    payload,
    wasmUrl: options.wasmUrl ?? state.wasmUrl,
  };
  return request(worker, message, options.transfer === false ? [] : [rgba.buffer]).then((response) => {
    if (!response.ok || !response.rgba) throw new Error('veilmark: worker returned no pixels');
    return response.rgba;
  });
}

/**
 * Extracts inside the worker and resolves with a plain result object
 * (`text` is `null` when the payload is not UTF-8).
 *
 * As with `embedInWorker`, the input buffer is transferred by default.
 */
export function extractInWorker(
  worker: Worker,
  rgba: Uint8Array,
  width: number,
  height: number,
  seeds: Seeds,
  strength?: StrengthSpec,
  options: WorkerCallOptions = {},
): Promise<WorkerExtracted> {
  const state = stateOf(worker);
  const id = nextId++;
  const message: WorkerRequest = {
    id,
    op: 'extract',
    seeds,
    strength,
    width,
    height,
    rgba,
    wasmUrl: options.wasmUrl ?? state.wasmUrl,
  };
  return request(worker, message, options.transfer === false ? [] : [rgba.buffer]).then((response) => {
    if (!response.ok || !response.extracted) throw new Error('veilmark: worker returned no extraction result');
    return response.extracted;
  });
}
