/**
 * Module worker entry (`dist/worker.mjs`, also exported as `veilmark/worker`).
 *
 * Protocol (see `worker-client.ts` for the typed client):
 *
 *   request  { id, op: 'embed'|'extract', seeds: [blockSeed, payloadSeed], strength?,
 *              width, height, rgba: Uint8Array (transferred), payload?: Uint8Array|string,
 *              wasmUrl?: string }
 *   response { id, ok: true, rgba?: Uint8Array (transferred back), extracted?: {...} }
 *           | { id, ok: false, error: string, name?: string }
 *
 * The wasm is fetched next to this file by default; a `wasmUrl` on the first
 * message overrides that (needed when this script runs from a Blob URL).
 */

import { createVeilMark, embedRgbaInPlace, extractRgba, init, toPayloadBytes, type Extracted, type StrengthSpec, type VeilMark } from './index';
import type { Seeds, WorkerExtracted, WorkerRequest, WorkerResponse } from './worker-client';

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<WorkerRequest>) => void) | null;
  postMessage(message: unknown, transfer: Transferable[]): void;
};

let engine: VeilMark | undefined;
let engineKey = '';

function engineFor(seeds: Seeds, strength: StrengthSpec | undefined): VeilMark {
  const [blockSeed, payloadSeed] = seeds;
  if (typeof blockSeed !== 'number' || typeof payloadSeed !== 'number') {
    throw new RangeError('veilmark: worker request needs seeds: [blockSeed, payloadSeed]');
  }
  const key = JSON.stringify([blockSeed, payloadSeed, strength ?? 'standard']);
  if (!engine || key !== engineKey) {
    engine = createVeilMark({ blockSeed, payloadSeed, strength });
    engineKey = key;
  }
  return engine;
}

function plainResult(extracted: Extracted): WorkerExtracted {
  const result: WorkerExtracted = {
    payload: extracted.payload,
    payloadHex: extracted.payloadHex,
    text: extracted.text ?? null,
    classBytes: extracted.classBytes,
    ber: extracted.ber,
    confidence: extracted.confidence,
  };
  extracted.free();
  return result;
}

function reply(response: WorkerResponse, transfer: Transferable[] = []): void {
  scope.postMessage(response, transfer);
}

async function handle(request: WorkerRequest): Promise<void> {
  if (!request || typeof request.id !== 'number' || (request.op !== 'embed' && request.op !== 'extract')) return;
  try {
    await init({ wasmUrl: request.wasmUrl });
    const wm = engineFor(request.seeds, request.strength);
    const { width, height, rgba } = request;
    if (!(rgba instanceof Uint8Array)) throw new Error('E_BUFFER_LENGTH: worker request needs a Uint8Array rgba buffer');

    if (request.op === 'embed') {
      // In place: the transferred buffer goes straight back to the caller.
      embedRgbaInPlace(wm, rgba, width, height, toPayloadBytes(request.payload ?? ''));
      reply({ id: request.id, ok: true, rgba }, [rgba.buffer as ArrayBuffer]);
    } else {
      reply({ id: request.id, ok: true, extracted: plainResult(extractRgba(wm, rgba, width, height)) });
    }
  } catch (err) {
    const error = err instanceof Error ? err : new Error(String(err));
    reply({ id: request.id, ok: false, error: error.message, name: error.name });
  }
}

scope.onmessage = (event) => {
  void handle(event.data);
};
