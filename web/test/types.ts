/**
 * Type-level consumer test: imports the package by name, exactly as an
 * application would (`import … from 'veilmark'`), so `tsc` resolves
 * `package.json#exports → dist/index.d.ts` and checks the shipped declarations.
 * Compiled by `npm test` via `tsc -p tsconfig.types.json --noEmit`.
 */
import {
  Extracted,
  VeilMark,
  capacity,
  createVeilMark,
  createWorker,
  embedBlob,
  embedCanvas,
  embedImage,
  embedInWorker,
  embedRgba,
  embedRgbaInPlace,
  embedUrl,
  extractBlob,
  extractCanvas,
  extractImage,
  extractInWorker,
  extractRgba,
  extractUrl,
  getErrorCode,
  imageDataToRgba,
  init,
  initSync,
  isReady,
  maxPayloadLen,
  minImageSize,
  packScreenId,
  presetSteps,
  rgbaToImageData,
  SCREEN_MAX_PAYLOAD,
  SCREEN_MAX_PIXELS,
  SCREEN_MAX_TILE_PX,
  SCREEN_MIN_TILE_PX,
  SCREEN_TILE_PX,
  screenExtractBlob,
  screenExtractRgba,
  screenProbeBlob,
  screenProbeCanvas,
  screenProbeImage,
  screenProbeRgba,
  screenProbeUrl,
  screenTileBlob,
  screenTileImageData,
  screenTileRgba,
  toPayloadBytes,
  version,
  type CreateVeilMarkOptions,
  type EncodeOptions,
  type ErrorCode,
  type InitOptions,
  type Payload,
  type ScreenRead,
  type ScreenReadOptions,
  type ScreenTileOptions,
  type Seeds,
  type StrengthSpec,
  type WorkerExtracted,
  type WorkerRequest,
  type WorkerResponse,
} from 'veilmark';

async function consumer(): Promise<void> {
  await init();
  await init({ wasmUrl: 'https://cdn.example/veilmark_wasm_bg.wasm' });
  await init({ wasmUrl: new URL('./veilmark_wasm_bg.wasm', import.meta.url) });
  await init({ wasmUrl: new Uint8Array(8) });
  await init({ wasmUrl: new Request('https://cdn.example/x.wasm') });
  initSync(new Uint8Array(8));
  initSync(new WebAssembly.Module(new Uint8Array(8)));

  const opts: CreateVeilMarkOptions = { blockSeed: 1, payloadSeed: 2, strength: 'strong' };
  const custom: StrengthSpec = { d1: 28, d2: 16 };
  const wm: VeilMark = createVeilMark({ ...opts, strength: custom });
  const wm2: VeilMark = createVeilMark({ blockSeed: 1, payloadSeed: 2 });
  const sameKeys = wm2 === wm2;

  const bytes: Uint8Array = new Uint8Array(320 * 240 * 4);
  const text: Payload = 'hello';
  const out: Uint8Array = embedRgba(wm, bytes, 320, 240, text);
  embedRgbaInPlace(wm, bytes, 320, 240, new Uint8Array([1, 2, 3]));
  const raw: Uint8Array = wm.embedRgba(bytes, 320, 240, [1, 2, 3]);
  const extracted: Extracted = extractRgba(wm, raw, 320, 240);
  const t: string | undefined = extracted.text;
  const hex: string = extracted.payloadHex;
  const ber: number = extracted.ber;
  const conf: number = extracted.confidence;
  const cls: number = extracted.classBytes;
  const pay: Uint8Array = extracted.payload;
  extracted.free();
  wm.free();

  const canvas = null as unknown as HTMLCanvasElement;
  const imageData: ImageData = embedCanvas(canvas, wm, text);
  const ex2: Extracted = extractCanvas(canvas, wm);
  const promiseImage: Promise<ImageData> = embedImage(null as unknown as ImageBitmap, wm, text);
  const ex3: Extracted = extractImage(null as unknown as HTMLImageElement, wm);
  const encode: EncodeOptions = { type: 'image/jpeg', quality: 0.9 };
  const blob: Promise<Blob> = embedBlob(new Blob(), wm, text, encode);
  const blobUrl: Promise<Blob> = embedUrl('/x.png', wm, text);
  const ex4: Promise<Extracted> = extractBlob(new Blob(), wm);
  const ex5: Promise<Extracted> = extractUrl('/x.png', wm);
  const rgba: Uint8Array = imageDataToRgba(imageData);
  const back: ImageData = rgbaToImageData(rgba, 320, 240);

  const worker: Worker = createWorker();
  const worker2: Worker = createWorker({ inline: true, wasmUrl: '/veilmark_wasm_bg.wasm' });
  const seeds: Seeds = [1234, 5678];
  const fromWorker: Promise<Uint8Array> = embedInWorker(worker, rgba, 320, 240, 'x', seeds, 'light', { transfer: false });
  const extractedWorker: Promise<WorkerExtracted> = extractInWorker(worker, rgba, 320, 240, seeds);
  const workerText: string | null = (await extractedWorker).text;
  const req: WorkerRequest = { id: 1, op: 'embed', seeds, width: 320, height: 240, rgba, payload: 'x' };
  const res: WorkerResponse = { id: 1, ok: false, error: 'E_NOT_DETECTED: x' };
  if (!res.ok) void res.error;

  const code: ErrorCode | undefined = getErrorCode(new Error('E_PAYLOAD: x'));
  const ready: boolean = isReady();
  const cap: number = capacity(320, 240);
  const maxLen: number = maxPayloadLen(320, 240);
  const minSize: Uint32Array = minImageSize(8);
  const steps: Float64Array = presetSteps('strong');
  const ver: string = version();
  const encoded: Uint8Array = toPayloadBytes('abc');

  const tileOptions: ScreenTileOptions = { blockSeed: 1, payloadSeed: 2 };
  const id: Uint8Array = packScreenId('123456');
  const tile: Uint8Array = screenTileRgba(id, tileOptions);
  const tileImage: ImageData = screenTileImageData(new Uint8Array([0xff, 0x80]), tileOptions);
  const tileBlob: Promise<Blob> = screenTileBlob('1234', tileOptions);
  const tileSide: number = SCREEN_TILE_PX;
  const tileMax: number = SCREEN_MAX_PAYLOAD;
  if (tile.length !== tileSide * tileSide * 4 || tileMax !== 4) throw new Error('unreachable');

  const readOptions: ScreenReadOptions = { blockSeed: 1, payloadSeed: 2 };
  const readOptionsAt: ScreenReadOptions = { ...readOptions, tilePx: 384 };
  const read: ScreenRead = screenProbeRgba(bytes, 320, 240, readOptions);
  const readAt: ScreenRead = screenProbeRgba(bytes, 320, 240, readOptionsAt);
  const readBlob: Promise<ScreenRead> = screenProbeBlob(new Blob(), readOptions);
  const readCanvas: ScreenRead = screenProbeCanvas(canvas, readOptions);
  const readImage: Promise<ScreenRead> = screenProbeImage(null as unknown as ImageBitmap, readOptions);
  const readUrl: Promise<ScreenRead> = screenProbeUrl('/x.png', readOptions);
  const extractedRead: ScreenRead = screenExtractRgba(bytes, 320, 240, readOptions);
  const extractedReadBlob: Promise<ScreenRead> = screenExtractBlob(new Blob(), readOptions);
  const detected: boolean = read.detected;
  const readPayload: Uint8Array = read.payload;
  const readHex: string = read.payloadHex;
  const readText: string | null = read.text;
  const readPeriod: number | null = read.tilePx;
  const readOrigin: [number, number] | null = read.origin;
  const readPilotZ: number = read.pilotZ;
  const readFlat: number = read.flatCoverage;
  const readBer: number | null = read.berEstimate;
  const readConfidence: number = read.confidence;
  const readTried: number[] = read.tried;
  const screenLimits: number[] = [SCREEN_MIN_TILE_PX, SCREEN_MAX_TILE_PX, SCREEN_MAX_PIXELS];

  void [sameKeys, out, t, hex, ber, conf, cls, pay, id, ex2, promiseImage, ex3, blob, blobUrl, ex4, ex5, back, worker2, fromWorker, workerText, req, code, ready, cap, maxLen, minSize, steps, ver, encoded, tileImage, tileBlob,
    read, readAt, readBlob, readCanvas, readImage, readUrl, extractedRead, extractedReadBlob, detected, readPayload, readHex, readText, readPeriod, readOrigin, readPilotZ, readFlat, readBer, readConfidence, readTried, screenLimits];

  // @ts-expect-error strength must be a known preset or { d1, d2 }
  createVeilMark({ blockSeed: 1, payloadSeed: 2, strength: 'extreme' });
  // @ts-expect-error seeds are required
  createVeilMark({ blockSeed: 1 });
  // @ts-expect-error payload must be bytes or string
  embedRgba(wm, bytes, 320, 240, 42);
  // @ts-expect-error the screen tile takes an options object
  screenTileRgba('1234', 1, 2);
  // @ts-expect-error a screen id is a string of digits
  packScreenId(123456);
  // @ts-expect-error a screen read needs the seeds
  screenProbeRgba(bytes, 320, 240);
  // @ts-expect-error both seeds are required
  screenProbeRgba(bytes, 320, 240, { blockSeed: 1 });
  // @ts-expect-error tilePx is a number
  screenProbeRgba(bytes, 320, 240, { blockSeed: 1, payloadSeed: 2, tilePx: '384' });
  // @ts-expect-error init() takes an options object
  init('https://cdn.example/x.wasm');
  // @ts-expect-error op must be embed | extract
  const bad: WorkerRequest = { id: 1, op: 'decode', seeds, width: 1, height: 1, rgba };
  void bad;
}
