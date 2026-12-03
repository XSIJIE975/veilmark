import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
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
 * Small hook around the `veilmark` browser helpers.
 *
 * - loads the wasm once on mount (`init()` is idempotent, so several components can use it)
 * - keeps one engine per distinct options object (the same options must be used to extract)
 * - `embed` / `extract` take image `Blob`s (e.g. from `<input type=file>`)
 */
export function useVeilMark(options: CreateVeilMarkOptions) {
  const [ready, setReady] = useState(isReady());
  const [initError, setInitError] = useState<string | null>(null);
  const engineRef = useRef<{ engine: VeilMark; key: string } | null>(null);

  // Options objects are new on every render; key the engine on their content.
  const key = JSON.stringify(options);
  const opts = useMemo(() => options, [key]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    let alive = true;
    init()
      .then(() => {
        if (alive) setReady(true);
      })
      .catch((err: unknown) => {
        if (alive) setInitError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      alive = false;
    };
  }, []);

  // Release the wasm-side object when the component unmounts.
  useEffect(() => () => engineRef.current?.engine.free(), []);

  const getEngine = useCallback((): VeilMark => {
    if (!isReady()) throw new Error(initError ?? 'veilmark is still loading the wasm');
    const current = engineRef.current;
    if (!current || current.key !== key) {
      current?.engine.free();
      const engine = createVeilMark(opts);
      engineRef.current = { engine, key };
      return engine;
    }
    return current.engine;
  }, [key, opts, initError]);

  /** Embeds `payload` into an image `Blob`; returns a new PNG (or JPEG) `Blob`. */
  const embed = useCallback(
    async (file: Blob, payload: Uint8Array | string, encode: EncodeOptions = {}): Promise<Blob> =>
      embedBlob(file, getEngine(), payload, encode),
    [getEngine],
  );

  /** Extracts the payload from an image `Blob`. Throws `E_NOT_DETECTED` if absent. */
  const extract = useCallback(async (file: Blob): Promise<Extracted> => extractBlob(file, getEngine()), [getEngine]);

  return { ready, initError, embed, extract };
}
