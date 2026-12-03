import { onBeforeUnmount, ref } from 'vue';
import {
  createVeilMark,
  embedBlob,
  extractBlob,
  init,
  isReady,
  type CreateVeilMarkOptions,
  type EncodeOptions,
  type Extracted,
  type VeilMark,
} from 'veilmark';

/**
 * Small composable around the `veilmark` browser helpers.
 *
 * - loads the wasm once (`init()` is idempotent, so several components can call this)
 * - keeps one engine per distinct options object (the same options must be used to extract)
 * - `embed` / `extract` work on `Blob`s (e.g. from `<input type=file>`), returning blobs/`Extracted`
 */
export function useVeilMark(options: () => CreateVeilMarkOptions) {
  const ready = ref(isReady());
  const initError = ref<string | null>(null);
  let engine: VeilMark | null = null;
  let engineKey = '';
  let disposed = false;

  init()
    .then(() => {
      ready.value = true;
    })
    .catch((err: unknown) => {
      initError.value = err instanceof Error ? err.message : String(err);
    });

  onBeforeUnmount(() => {
    disposed = true;
    engine?.free();
    engine = null;
  });

  function requireEngine(): VeilMark {
    if (!isReady()) throw new Error(initError.value ?? 'veilmark is still loading the wasm');
    const opts = options();
    const key = JSON.stringify(opts);
    if (!engine || key !== engineKey) {
      engine?.free();
      engine = createVeilMark(opts);
      engineKey = key;
    }
    return engine;
  }

  /** Embeds `payload` into an image `Blob`; returns a new PNG (or JPEG) `Blob`. */
  async function embed(file: Blob, payload: Uint8Array | string, encode: EncodeOptions = {}): Promise<Blob> {
    if (disposed) throw new Error('useVeilMark: component unmounted');
    return embedBlob(file, requireEngine(), payload, encode);
  }

  /** Extracts the payload from an image `Blob`. Throws `E_NOT_DETECTED` if absent. */
  async function extract(file: Blob): Promise<Extracted> {
    if (disposed) throw new Error('useVeilMark: component unmounted');
    return extractBlob(file, requireEngine());
  }

  return { ready, initError, embed, extract };
}
