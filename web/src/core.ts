/**
 * Public core of the `veilmark` package: wasm re-exports, the engine factory
 * and the canvas / blob / URL helpers.
 *
 * Everything here is environment-agnostic except the browser helpers, which
 * guard on `document` / `OffscreenCanvas` and throw a clear error elsewhere.
 * The `init` / `initSync` pair lives in `init-esm.ts`, `init-cjs.ts` and
 * `legacy.ts`, because each output format locates the wasm binary differently.
 */

import {
  Extracted,
  VeilMark,
  capacity,
  maxPayloadLen,
  minImageSize,
  presetSteps,
  screenExtractRgba as wasmScreenExtract,
  screenProbeRgba as wasmScreenProbe,
  screenTileRgba as wasmScreenTile,
  version,
} from '../pkg/veilmark_wasm.js';
import type { ScreenReadJs as WasmScreenRead } from '../pkg/veilmark_wasm.js';
import { ensureReady, isReady } from './ready';

export { Extracted, VeilMark, capacity, maxPayloadLen, minImageSize, presetSteps, version };
export type { InitInput, InitOutput, SyncInitInput } from '../pkg/veilmark_wasm.js';
export { isReady };

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/** Stable codes thrown by the wasm core (first token of `Error.message`). */
export type ErrorCode =
  | 'E_EMPTY_IMAGE'
  | 'E_IMAGE_TOO_LARGE'
  | 'E_BUFFER_LENGTH'
  | 'E_IMAGE_TOO_SMALL'
  | 'E_PAYLOAD'
  | 'E_STRENGTH'
  | 'E_TILE_PERIOD'
  | 'E_NOT_DETECTED';

const ERROR_CODE_RE = /^(E_[A-Z_]+)(?::|\s|$)/;

/**
 * Returns the `E_*` code of an error thrown by this library, or `undefined`
 * when the error is unrelated (or a plain JS `TypeError` / `RangeError`).
 */
export function getErrorCode(err: unknown): ErrorCode | undefined {
  const message = err instanceof Error ? err.message : typeof err === 'string' ? err : '';
  const match = ERROR_CODE_RE.exec(message);
  return match ? (match[1] as ErrorCode) : undefined;
}

// ---------------------------------------------------------------------------
// Engine factory
// ---------------------------------------------------------------------------

/** Named preset or custom QIM steps `{ d1, d2 }` (`0 < d2 <= d1`; embedding additionally needs `d1 >= 8`, `d2 >= 4`). */
export type StrengthSpec = 'light' | 'standard' | 'strong' | { d1: number; d2: number };

export interface CreateVeilMarkOptions {
  /** Seed for the per-block permutation (`u32`). */
  blockSeed: number;
  /** Seed for the coded-bit permutation (`u32`). */
  payloadSeed: number;
  /** Embedding strength. Defaults to `'standard'`. */
  strength?: StrengthSpec;
}

const MAX_U32 = 0xffffffff;
/** Largest image the core accepts, in pixels (`veilmark_core::dims::MAX_PIXELS`). */
const MAX_PIXELS = 1 << 26;

function assertSeed(value: number, name: string): void {
  if (!Number.isInteger(value) || value < 0 || value > MAX_U32) {
    throw new RangeError(
      `veilmark: ${name} must be an integer in [0, 2^32-1], got ${String(value)}`,
    );
  }
}

/**
 * Creates a watermarking engine. The same `blockSeed` / `payloadSeed` /
 * `strength` must be used for extraction.
 *
 * @throws `E_STRENGTH` for an unknown preset or invalid custom steps.
 */
export function createVeilMark(options: CreateVeilMarkOptions): VeilMark {
  ensureReady('createVeilMark');
  assertSeed(options.blockSeed, 'blockSeed');
  assertSeed(options.payloadSeed, 'payloadSeed');
  const { blockSeed, payloadSeed, strength = 'standard' } = options;

  if (typeof strength === 'string') {
    if (strength === 'standard') return new VeilMark(blockSeed, payloadSeed);
    // Resolve the preset through the wasm so the numbers never drift from the core.
    const [d1, d2] = presetSteps(strength);
    if (d1 === undefined || d2 === undefined) {
      throw new Error(
        `E_STRENGTH: unknown strength preset "${strength}" (expected "light", "standard" or "strong")`,
      );
    }
    return VeilMark.withStrength(blockSeed, payloadSeed, d1, d2);
  }
  return VeilMark.withStrength(blockSeed, payloadSeed, strength.d1, strength.d2);
}

// ---------------------------------------------------------------------------
// Raw pixel buffers
// ---------------------------------------------------------------------------

/** Payload to embed: raw bytes or a UTF-8 string (1..=256 bytes). */
export type Payload = Uint8Array | string;

/** Encodes a string payload as UTF-8 bytes; passes byte arrays through. */
export function toPayloadBytes(payload: Payload): Uint8Array {
  return typeof payload === 'string' ? new TextEncoder().encode(payload) : payload;
}

function assertDimensions(width: number, height: number, fn: string): void {
  if (!Number.isInteger(width) || !Number.isInteger(height) || width <= 0 || height <= 0) {
    throw new Error(`E_EMPTY_IMAGE: ${fn}() needs positive integer dimensions, got ${width}x${height}`);
  }
}

function assertBufferLength(rgba: Uint8Array, width: number, height: number, fn: string): void {
  const expected = width * height * 4;
  if (rgba.length !== expected) {
    throw new Error(`E_BUFFER_LENGTH: buffer holds ${rgba.length} bytes, expected ${expected} (${width}x${height} RGBA) in ${fn}()`);
  }
}

/**
 * Validates the payload against the image capacity with a message that names
 * the limit for *this* image (the wasm only knows the 256-byte class maximum).
 */
function prepareEmbed(rgba: Uint8Array, width: number, height: number, payload: Payload, fn: string): Uint8Array {
  ensureReady(fn);
  assertDimensions(width, height, fn);
  const pixels = width * height;
  if (pixels > MAX_PIXELS) {
    throw new Error(
      `E_IMAGE_TOO_LARGE: a ${width}x${height} image is ${pixels} pixels, more than the ${MAX_PIXELS}-pixel limit in ${fn}()`,
    );
  }
  assertBufferLength(rgba, width, height, fn);
  const bytes = toPayloadBytes(payload);
  if (bytes.length === 0) throw new Error('E_PAYLOAD: payload must not be empty');
  const max = maxPayloadLen(width, height);
  if (max === 0) {
    const min = minImageSize(1);
    throw new Error(
      `E_IMAGE_TOO_SMALL: a ${width}x${height} image cannot carry any payload (minimum about ${min[0]}x${min[1]} px)`,
    );
  }
  if (bytes.length > max) {
    throw new Error(
      `E_PAYLOAD: payload of ${bytes.length} bytes exceeds the ${max}-byte capacity of a ${width}x${height} image; ` +
        `use a larger image (see minImageSize(${bytes.length})) or a shorter payload`,
    );
  }
  return bytes;
}

/**
 * Embeds `payload` into an RGBA8 buffer and returns the watermarked copy
 * (alpha is preserved). Thin wrapper over `VeilMark.embedRgba` with payload
 * pre-checks and string payloads.
 */
export function embedRgba(wm: VeilMark, rgba: Uint8Array, width: number, height: number, payload: Payload): Uint8Array {
  const bytes = prepareEmbed(rgba, width, height, payload, 'embedRgba');
  return wm.embedRgba(rgba, width, height, bytes);
}

/**
 * Embeds `payload` into an RGBA8 buffer in place (no allocation).
 * Thin wrapper over `VeilMark.embedRgbaInPlace`.
 */
export function embedRgbaInPlace(wm: VeilMark, rgba: Uint8Array, width: number, height: number, payload: Payload): void {
  const bytes = prepareEmbed(rgba, width, height, payload, 'embedRgbaInPlace');
  wm.embedRgbaInPlace(rgba, width, height, bytes);
}

/** Extracts the payload from an RGBA8 buffer. Thin wrapper over `VeilMark.extractRgba`. */
export function extractRgba(wm: VeilMark, rgba: Uint8Array, width: number, height: number): Extracted {
  ensureReady('extractRgba');
  assertDimensions(width, height, 'extractRgba');
  assertBufferLength(rgba, width, height, 'extractRgba');
  return wm.extractRgba(rgba, width, height);
}

// ---------------------------------------------------------------------------
// Screen watermark (the whole page)
// ---------------------------------------------------------------------------
//
// `VeilMark` hides a payload in one image. The screen tile hides one in a
// *page*: a web page repeats the tile over the whole viewport
//
//   .overlay {
//     position: fixed; inset: 0; z-index: 2147483647; pointer-events: none;
//     background-image: url(blobUrlOf(screenTileBlob(...))); background-size: 256px 256px;
//     mix-blend-mode: multiply; image-rendering: pixelated;
//   }
//
// and every screenshot of the page carries the payload: four bytes, an id
// (`packScreenId` packs up to eight decimal digits, two per byte). The tile
// is one luma level deep (two in its tinted cells): hard to see on flat,
// light backgrounds, and carrying no signal anywhere else. Screenshots are
// read back with the CLI (`veilmark screen-extract`) or with
// `screenProbeRgba` below, with the same seeds.
//
// `mix-blend-mode: multiply` is what puts the tile *into* the captured
// pixels (page × tile / 255); a translucent overlay would only cover them,
// and the reader measures the page itself.

/** Side of the screen tile, in CSS pixels. */
export const SCREEN_TILE_PX = 256;
/** Largest payload the screen tile carries, in bytes. */
export const SCREEN_MAX_PAYLOAD = 4;

export interface ScreenTileOptions {
  /** Seed for the chip layout: which chips are pilots, their pattern, the inversions (`u32`). */
  blockSeed: number;
  /** Seed for the tinted cells and the coded-bit permutation (`u32`). */
  payloadSeed: number;
}

/**
 * Packs a decimal id for the screen tile: two digits per byte, zero-padded
 * on the left (`'123456'` → `[0x00, 0x12, 0x34, 0x56]`).
 * `veilmark screen-extract` prints these bytes as hex (`00123456`), so the
 * id is read off its end; leading zeros of an id are kept.
 *
 * @throws `RangeError` for anything but 1..=8 decimal digits.
 */
export function packScreenId(id: string): Uint8Array {
  if (!/^[0-9]{1,8}$/.test(id)) {
    throw new RangeError(`veilmark: the screen id must be 1..=8 decimal digits, got ${JSON.stringify(id)}`);
  }
  const digits = id.padStart(2 * SCREEN_MAX_PAYLOAD, '0');
  const bytes = new Uint8Array(SCREEN_MAX_PAYLOAD);
  for (let i = 0; i < bytes.length; i++) {
    bytes[i] = (Number(digits[2 * i]) << 4) | Number(digits[2 * i + 1]); // one digit per nibble
  }
  return bytes;
}

/**
 * Renders the screen watermark tile: an opaque, grey 256×256 RGBA8 buffer
 * (256 × 256 × 4 bytes) carrying `payload` (1..=4 bytes — an id, see
 * `packScreenId`; shorter payloads are padded with zero bytes to four).
 * Render it once per payload and cache it — it is a pure function of the
 * payload and the seeds.
 *
 * @throws `E_PAYLOAD` for an empty payload or more than 4 bytes; `RangeError` for non-integer seeds.
 */
export function screenTileRgba(payload: Payload, options: ScreenTileOptions): Uint8Array {
  ensureReady('screenTileRgba');
  assertSeed(options.blockSeed, 'blockSeed');
  assertSeed(options.payloadSeed, 'payloadSeed');
  const bytes = toPayloadBytes(payload);
  if (bytes.length === 0 || bytes.length > SCREEN_MAX_PAYLOAD) {
    throw new Error(
      `E_PAYLOAD: the screen tile carries 1..=${SCREEN_MAX_PAYLOAD} bytes, got ${bytes.length}` +
        (bytes.length === 0 ? '' : ' (an id fits; longer payloads need the image watermark)'),
    );
  }
  return wasmScreenTile(bytes, options.blockSeed, options.payloadSeed);
}

/** The screen tile as an `ImageData` (for a canvas, or `putImageData`). */
export function screenTileImageData(payload: Payload, options: ScreenTileOptions): ImageData {
  return rgbaToImageData(screenTileRgba(payload, options), SCREEN_TILE_PX, SCREEN_TILE_PX);
}

/**
 * Browser: the screen tile as a lossless PNG `Blob` — what a CSS
 * `background-image` needs (`URL.createObjectURL(blob)`; revoke the URL when
 * the overlay goes away).
 */
export async function screenTileBlob(payload: Payload, options: ScreenTileOptions): Promise<Blob> {
  assertCanvasApi('screenTileBlob');
  const canvas = createCanvas(SCREEN_TILE_PX, SCREEN_TILE_PX);
  get2dContext(canvas).putImageData(screenTileImageData(payload, options), 0, 0);
  return encodeCanvas(canvas, 'image/png', undefined);
}

// ---------------------------------------------------------------------------
// Reading a screenshot (screen watermark)
// ---------------------------------------------------------------------------
//
// The reader folds the screenshot modulo the tile period and cross-correlates
// the fold with the key-derived pilot pattern, so the crop and scale are
// found, not assumed. With `tilePx` known the search is skipped; without it
// the common device pixel ratios are tried, then the full 96..=768 px range.
//
// The wasm call is synchronous and cannot be interrupted from inside: put it
// in a Web Worker for large screenshots, and cancel by terminating the
// worker. A miss is not an error — check `detected` and the diagnostics.

/** Smallest tile period the reader accepts, in image pixels. */
export const SCREEN_MIN_TILE_PX = 96;
/** Largest tile period the reader accepts, in image pixels. */
export const SCREEN_MAX_TILE_PX = 768;
/** Largest screenshot the reader accepts, in pixels (16 777 216 ≈ 4096²). */
export const SCREEN_MAX_PIXELS = 1 << 24;

export interface ScreenReadOptions {
  /** Seed for the chip layout: which chips are pilots, their pattern, the inversions (`u32`). */
  blockSeed: number;
  /** Seed for the tinted cells and the coded-bit permutation (`u32`). */
  payloadSeed: number;
  /**
   * The tile period in image pixels (`256 × scale`), when known — `384` for a
   * page captured at 1.5× and not resized afterwards. Omitting it searches
   * (common device pixel ratios first, then the full range).
   */
  tilePx?: number;
}

export interface ScreenRead {
  /** Whether a payload passed the CRC check. */
  detected: boolean;
  /** The four payload bytes, zero-padded; empty when not detected. */
  payload: Uint8Array;
  /** Lower-case hex of the payload; `''` when not detected. */
  payloadHex: string;
  /** The payload as UTF-8 text, or `null` when it is not valid UTF-8. */
  text: string | null;
  /** The tile period the payload was read at, in image pixels. On a miss: the period with the highest `pilotZ` (a diagnostic, not a finding); `null` when nothing was folded. */
  tilePx: number | null;
  /** Where the screenshot's top-left pixel sits in the tile, in tile pixels; `null` when not detected. */
  origin: [number, number] | null;
  /** Peak pilot-correlation z-score: well above 8 when clean, about 4 when damaged. */
  pilotZ: number;
  /** Fraction of the screenshot that was flat and light enough to read, in `[0, 1]`. */
  flatCoverage: number;
  /** Fraction of coded bits whose hard decision disagreed with the codeword; `null` when not detected. */
  berEstimate: number | null;
  /** Mean `|soft metric|` over the coded bits, in `[0, 1]`. */
  confidence: number;
  /** Every tile period that was folded, in image pixels, in order. */
  tried: number[];
}

function assertScreenPixels(width: number, height: number, fn: string, max = SCREEN_MAX_PIXELS): void {
  const pixels = width * height;
  if (pixels > max) {
    throw new Error(
      `E_IMAGE_TOO_LARGE: a ${width}x${height} screenshot is ${pixels} pixels, more than the ${max}-pixel limit in ${fn}()`,
    );
  }
}

function assertTilePx(tilePx: number | null | undefined, fn: string): void {
  // The wasm glue spells "not given" as either `undefined` or `null`.
  if (tilePx === undefined || tilePx === null) return;
  const value: unknown = tilePx;
  if (
    typeof value !== 'number' ||
    !Number.isFinite(value) ||
    value < SCREEN_MIN_TILE_PX ||
    value > SCREEN_MAX_TILE_PX
  ) {
    const shown = typeof value === 'string' ? JSON.stringify(value) : String(value);
    throw new Error(
      `E_TILE_PERIOD: tilePx must be a finite number in ${SCREEN_MIN_TILE_PX}..=${SCREEN_MAX_TILE_PX} px, got ${shown} in ${fn}()`,
    );
  }
}

function prepareScreenRead(
  rgba: Uint8Array,
  width: number,
  height: number,
  options: ScreenReadOptions,
  fn: string,
): void {
  ensureReady(fn);
  assertSeed(options.blockSeed, 'blockSeed');
  assertSeed(options.payloadSeed, 'payloadSeed');
  assertDimensions(width, height, fn);
  assertScreenPixels(width, height, fn);
  assertBufferLength(rgba, width, height, fn);
  assertTilePx(options.tilePx, fn);
}

/** Copies a wasm read into a plain object and releases the wasm handle. */
function plainScreenRead(read: WasmScreenRead): ScreenRead {
  try {
    const origin = read.origin;
    const tilePx = read.tilePx;
    return {
      detected: read.detected,
      payload: read.payload,
      payloadHex: read.payloadHex,
      text: read.text ?? null,
      tilePx: tilePx === undefined ? null : tilePx,
      origin: origin.length === 2 ? [origin[0]!, origin[1]!] : null,
      pilotZ: read.pilotZ,
      flatCoverage: read.flatCoverage,
      berEstimate: read.berEstimate ?? null,
      confidence: read.confidence,
      tried: Array.from(read.tried),
    };
  } finally {
    read.free();
  }
}

/**
 * Reads the screen watermark from an RGBA8 screenshot. A miss is **not** an
 * error: `detected` is `false` and the diagnostics say what was searched.
 *
 * **Synchronous and not interruptible inside wasm**: call it in a Web Worker
 * for large screenshots; cancel by terminating the worker. Searching an
 * unknown period is much slower than reading at a known `tilePx`.
 *
 * @throws `E_EMPTY_IMAGE`, `E_IMAGE_TOO_LARGE`, `E_BUFFER_LENGTH`,
 * `E_TILE_PERIOD`; `RangeError` for invalid seeds.
 */
export function screenProbeRgba(
  rgba: Uint8Array,
  width: number,
  height: number,
  options: ScreenReadOptions,
): ScreenRead {
  const fn = 'screenProbeRgba';
  prepareScreenRead(rgba, width, height, options, fn);
  return plainScreenRead(
    wasmScreenProbe(rgba, width, height, options.blockSeed, options.payloadSeed, options.tilePx),
  );
}

/** Browser: decodes `blob` (PNG/JPEG/WebP…) and reads the screen watermark. */
export async function screenProbeBlob(blob: Blob, options: ScreenReadOptions): Promise<ScreenRead> {
  const imageData = await sourceToImageData(blob, 'screenProbeBlob', SCREEN_MAX_PIXELS);
  return screenProbeRgba(imageDataToRgba(imageData), imageData.width, imageData.height, options);
}

/** Reads the screen watermark from a canvas (its pixels are not modified). */
export function screenProbeCanvas(canvas: AnyCanvas, options: ScreenReadOptions): ScreenRead {
  const fn = 'screenProbeCanvas';
  assertCanvasApi(fn);
  const { width, height } = canvas;
  assertDimensions(width, height, fn);
  assertScreenPixels(width, height, fn);
  const imageData = readPixels(get2dContext(canvas), width, height, fn);
  return screenProbeRgba(imageDataToRgba(imageData), width, height, options);
}

/** Reads the screen watermark from an `HTMLImageElement` or `ImageBitmap`. */
export async function screenProbeImage(
  image: HTMLImageElement | ImageBitmap,
  options: ScreenReadOptions,
): Promise<ScreenRead> {
  const imageData = await sourceToImageData(image, 'screenProbeImage', SCREEN_MAX_PIXELS);
  return screenProbeRgba(imageDataToRgba(imageData), imageData.width, imageData.height, options);
}

/** Fetches `url` with CORS, then `screenProbeBlob`. */
export async function screenProbeUrl(url: string, options: ScreenReadOptions): Promise<ScreenRead> {
  assertCanvasApi('screenProbeUrl');
  return screenProbeBlob(await fetchBlob(url, 'screenProbeUrl'), options);
}

/**
 * [`screenProbeRgba`] that throws `E_NOT_DETECTED` on a miss, mirroring
 * `extractRgba` for the image watermark.
 */
export function screenExtractRgba(
  rgba: Uint8Array,
  width: number,
  height: number,
  options: ScreenReadOptions,
): ScreenRead {
  const fn = 'screenExtractRgba';
  prepareScreenRead(rgba, width, height, options, fn);
  return plainScreenRead(
    wasmScreenExtract(rgba, width, height, options.blockSeed, options.payloadSeed, options.tilePx),
  );
}

/** Browser: decodes `blob` and reads the screen watermark, throwing on a miss. */
export async function screenExtractBlob(blob: Blob, options: ScreenReadOptions): Promise<ScreenRead> {
  const imageData = await sourceToImageData(blob, 'screenExtractBlob', SCREEN_MAX_PIXELS);
  return screenExtractRgba(imageDataToRgba(imageData), imageData.width, imageData.height, options);
}

// ---------------------------------------------------------------------------
// ImageData utilities
// ---------------------------------------------------------------------------

/** Zero-copy `Uint8Array` view over an `ImageData`'s `Uint8ClampedArray`. */
export function imageDataToRgba(imageData: ImageData): Uint8Array {
  return new Uint8Array(imageData.data.buffer, imageData.data.byteOffset, imageData.data.byteLength);
}

/**
 * Wraps RGBA bytes as an `ImageData` without copying (the bytes are viewed as
 * a `Uint8ClampedArray`, so later writes to `rgba` show up in the result).
 */
export function rgbaToImageData(rgba: Uint8Array, width: number, height: number): ImageData {
  assertCanvasApi('rgbaToImageData');
  if (rgba.length !== width * height * 4) {
    throw new Error(`E_BUFFER_LENGTH: buffer holds ${rgba.length} bytes, expected ${width * height * 4} (${width}x${height} RGBA)`);
  }
  return new ImageData(new Uint8ClampedArray(rgba.buffer as ArrayBuffer, rgba.byteOffset, rgba.length), width, height);
}

// ---------------------------------------------------------------------------
// Browser helpers
// ---------------------------------------------------------------------------

function assertCanvasApi(fn: string): void {
  if (typeof document === 'undefined' && typeof OffscreenCanvas === 'undefined') {
    throw new Error(
      `veilmark: ${fn}() needs a browser canvas (document or OffscreenCanvas); this runtime has neither. ` +
        'Use wm.embedRgba() / wm.extractRgba() on raw RGBA bytes, or screenProbeRgba() for a screenshot.',
    );
  }
}

type AnyCanvas = HTMLCanvasElement | OffscreenCanvas;
type Any2dContext = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

function createCanvas(width: number, height: number): AnyCanvas {
  if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(width, height);
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  return canvas;
}

function get2dContext(canvas: AnyCanvas): Any2dContext {
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw new Error('veilmark: could not create a 2D context on the canvas');
  return ctx;
}

/** Re-throws canvas `SecurityError`s with the CORS fix spelled out. */
function rewriteCanvasError(err: unknown, fn: string): unknown {
  const name = (err as { name?: unknown } | null)?.name;
  if (name === 'SecurityError') {
    const detail = err instanceof Error ? err.message : String(err);
    return new Error(
      `veilmark: ${fn}() hit a cross-origin (tainted) canvas. Load the image with crossorigin="anonymous" ` +
        `and serve it with Access-Control-Allow-Origin (or same-origin it). (${detail})`,
    );
  }
  return err;
}

function readPixels(ctx: Any2dContext, width: number, height: number, fn: string): ImageData {
  try {
    return ctx.getImageData(0, 0, width, height);
  } catch (err) {
    throw rewriteCanvasError(err, fn);
  }
}

function naturalSize(image: HTMLImageElement | ImageBitmap): { width: number; height: number } {
  const width = 'naturalWidth' in image ? image.naturalWidth : image.width;
  const height = 'naturalHeight' in image ? image.naturalHeight : image.height;
  if (!(width > 0) || !(height > 0)) {
    throw new Error(
      `veilmark: the image has no pixels (${width}x${height}); wait for its "load" event (or decode the blob first).`,
    );
  }
  return { width, height };
}

function isImageBitmap(image: HTMLImageElement | ImageBitmap): image is ImageBitmap {
  return typeof ImageBitmap !== 'undefined' && image instanceof ImageBitmap;
}

/**
 * Draws `source` into a fresh canvas and returns its pixels.
 * `createImageBitmap` failures (undecodable blob, cross-origin image) are
 * rewritten with a hint.
 */
async function sourceToImageData(
  source: ImageBitmapSource,
  fn: string,
  maxPixels?: number,
): Promise<ImageData> {
  ensureReady(fn);
  assertCanvasApi(fn);
  let bitmap: ImageBitmap;
  let owned = false;
  try {
    if (isImageBitmap(source as HTMLImageElement | ImageBitmap)) {
      bitmap = source as ImageBitmap;
    } else {
      // An <img> that has not loaded (or failed to load) has no intrinsic size.
      const el = source as Partial<HTMLImageElement>;
      if (typeof el.naturalWidth === 'number' && (el.naturalWidth === 0 || el.naturalHeight === 0)) {
        throw new Error(`veilmark: ${fn}() got an <img> with no pixels (${el.naturalWidth}x${el.naturalHeight}); wait for its "load" event before using it.`);
      }
      bitmap = await createImageBitmap(source);
      owned = true;
    }
  } catch (err) {
    throw rewriteCanvasError(err, fn);
  }
  try {
    const { width, height } = bitmap;
    // Reject an oversized screenshot before allocating the canvas and the
    // ImageData for it (the bitmap itself is already decoded at this point).
    if (maxPixels !== undefined) assertScreenPixels(width, height, fn, maxPixels);
    const canvas = createCanvas(width, height);
    const ctx = get2dContext(canvas);
    ctx.drawImage(bitmap, 0, 0);
    return readPixels(ctx, width, height, fn);
  } finally {
    if (owned) bitmap.close();
  }
}

function encodeCanvas(canvas: AnyCanvas, type: string, quality: number | undefined): Promise<Blob> {
  if ('convertToBlob' in canvas && typeof canvas.convertToBlob === 'function') {
    const offscreen = canvas as OffscreenCanvas;
    return quality === undefined ? offscreen.convertToBlob({ type }) : offscreen.convertToBlob({ type, quality });
  }
  return new Promise<Blob>((resolve, reject) => {
    (canvas as HTMLCanvasElement).toBlob(
      (blob) => (blob ? resolve(blob) : reject(new Error(`veilmark: canvas.toBlob() returned null for ${type}`))),
      type,
      quality,
    );
  });
}

async function fetchBlob(url: string, fn: string): Promise<Blob> {
  if (typeof fetch !== 'function') throw new Error(`veilmark: ${fn}() needs fetch(); this runtime has none.`);
  const response = await fetch(url, { mode: 'cors' });
  if (!response.ok) {
    throw new Error(`veilmark: ${fn}() failed: HTTP ${response.status} ${response.statusText} fetching ${url}`);
  }
  return response.blob();
}

/** Output format for `embedBlob` / `embedUrl`. */
export interface EncodeOptions {
  /** MIME type of the result. Defaults to `'image/png'`. */
  type?: 'image/png' | 'image/jpeg';
  /** JPEG quality in `[0, 1]` (ignored for PNG). */
  quality?: number;
}

/**
 * Embeds into an `HTMLImageElement` or `ImageBitmap` and returns the
 * watermarked pixels as a new `ImageData` (the image itself is untouched).
 * `HTMLImageElement`s are decoded through `createImageBitmap`.
 */
export async function embedImage(image: HTMLImageElement | ImageBitmap, wm: VeilMark, payload: Payload): Promise<ImageData> {
  const fn = 'embedImage';
  const imageData = await sourceToImageData(image, fn);
  const rgba = imageDataToRgba(imageData);
  embedRgbaInPlace(wm, rgba, imageData.width, imageData.height, payload);
  return imageData;
}

/**
 * Embeds into a canvas in place (read pixels → embed → `putImageData`) and
 * returns the `ImageData` that was written back. Works with `OffscreenCanvas`.
 */
export function embedCanvas(canvas: AnyCanvas, wm: VeilMark, payload: Payload): ImageData {
  assertCanvasApi('embedCanvas');
  const { width, height } = canvas;
  const ctx = get2dContext(canvas);
  const imageData = readPixels(ctx, width, height, 'embedCanvas');
  embedRgbaInPlace(wm, imageDataToRgba(imageData), width, height, payload);
  ctx.putImageData(imageData, 0, 0);
  return imageData;
}

/** Decodes `blob` (PNG/JPEG/WebP…), embeds, and re-encodes it. */
export async function embedBlob(blob: Blob, wm: VeilMark, payload: Payload, options: EncodeOptions = {}): Promise<Blob> {
  assertCanvasApi('embedBlob');
  const imageData = await sourceToImageData(blob, 'embedBlob');
  embedRgbaInPlace(wm, imageDataToRgba(imageData), imageData.width, imageData.height, payload);
  const canvas = createCanvas(imageData.width, imageData.height);
  get2dContext(canvas).putImageData(imageData, 0, 0);
  return encodeCanvas(canvas, options.type ?? 'image/png', options.quality);
}

/** Fetches `url` with CORS, then `embedBlob`. */
export async function embedUrl(url: string, wm: VeilMark, payload: Payload, options: EncodeOptions = {}): Promise<Blob> {
  return embedBlob(await fetchBlob(url, 'embedUrl'), wm, payload, options);
}

/** Synchronous extraction from an `HTMLImageElement` or `ImageBitmap`. */
export function extractImage(image: HTMLImageElement | ImageBitmap, wm: VeilMark): Extracted {
  assertCanvasApi('extractImage');
  const { width, height } = naturalSize(image);
  const canvas = createCanvas(width, height);
  const ctx = get2dContext(canvas);
  try {
    ctx.drawImage(image, 0, 0);
  } catch (err) {
    throw rewriteCanvasError(err, 'extractImage');
  }
  const imageData = readPixels(ctx, width, height, 'extractImage');
  return extractRgba(wm, imageDataToRgba(imageData), width, height);
}

/** Synchronous extraction from a canvas (reads its pixels, does not modify it). */
export function extractCanvas(canvas: AnyCanvas, wm: VeilMark): Extracted {
  assertCanvasApi('extractCanvas');
  const { width, height } = canvas;
  const imageData = readPixels(get2dContext(canvas), width, height, 'extractCanvas');
  return extractRgba(wm, imageDataToRgba(imageData), width, height);
}

/** Decodes `blob` and extracts. */
export async function extractBlob(blob: Blob, wm: VeilMark): Promise<Extracted> {
  assertCanvasApi('extractBlob');
  const imageData = await sourceToImageData(blob, 'extractBlob');
  return extractRgba(wm, imageDataToRgba(imageData), imageData.width, imageData.height);
}

/** Fetches `url` with CORS, then `extractBlob`. */
export async function extractUrl(url: string, wm: VeilMark): Promise<Extracted> {
  return extractBlob(await fetchBlob(url, 'extractUrl'), wm);
}

// ---------------------------------------------------------------------------
// Bitmap watermarks ("image watermark", like the original's mode='img')
// ---------------------------------------------------------------------------
//
// A bitmap payload is 1 bit per pixel, packed row-major, MSB first, `1` = ink
// (dark). The payload cap (256 bytes) limits it to 2048 pixels — e.g. 45×45 on
// a 640×480 image, less on smaller ones (`bitmapCapacity`). Prefer small
// bitmaps: a 45×45 bitmap needs the largest payload class, which leaves ~1
// repeat per coded bit and therefore almost no robustness margin; a 16×16
// bitmap (32 bytes) keeps ~7 repeats on 640×480.

/** Largest bitmap (in pixels) that a `width × height` image can carry. */
export function bitmapCapacity(width: number, height: number): number {
  return maxPayloadLen(width, height) * 8;
}

/**
 * Packs a 1-bit-per-pixel bitmap into payload bytes (row-major, MSB first,
 * `1` = ink). `bits` may be a `Uint8Array` of 0/1 or any truthy/falsy array;
 * only the first `width * height` entries are read.
 */
export function packBitmap(width: number, height: number, bits: ArrayLike<number | boolean>): Uint8Array {
  const pixels = width * height;
  if (!Number.isInteger(width) || !Number.isInteger(height) || width <= 0 || height <= 0) {
    throw new Error(`E_PAYLOAD: bitmap dimensions must be positive integers, got ${width}x${height}`);
  }
  if (bits.length < pixels) {
    throw new Error(`E_PAYLOAD: a ${width}x${height} bitmap needs ${pixels} pixels, got ${bits.length}`);
  }
  const out = new Uint8Array(Math.ceil(pixels / 8));
  for (let i = 0; i < pixels; i++) {
    if (bits[i]) {
      const at = i >> 3;
      out[at] = (out[at] ?? 0) | (0x80 >> (i & 7));
    }
  }
  return out;
}

/**
 * Unpacks payload bytes into a `width × height` bitmap of 0/1 values
 * (row-major). Throws `E_PAYLOAD` when the payload is too short for that size.
 */
export function unpackBitmap(payload: Uint8Array, width: number, height: number): Uint8Array {
  const pixels = width * height;
  const need = Math.ceil(pixels / 8);
  if (payload.length < need) {
    throw new Error(`E_PAYLOAD: payload holds ${payload.length} bytes, a ${width}x${height} bitmap needs ${need}`);
  }
  const out = new Uint8Array(pixels);
  for (let i = 0; i < pixels; i++) {
    const byte = payload[i >> 3] ?? 0;
    out[i] = (byte >> (7 - (i & 7))) & 1;
  }
  return out;
}

export interface BitmapOptions {
  /** Luma threshold in `[0, 255]`; pixels darker than this become ink. Default 128. */
  threshold?: number;
  /** Treat bright pixels as ink instead of dark ones. Default false. */
  invert?: boolean;
}

/**
 * Browser: turns an image into a 1-bit bitmap by thresholding its luma.
 * Useful for turning a small logo into an image watermark:
 * `packBitmap(w, h, (await bitmapFromImage(logo)).bits)`.
 */
export async function bitmapFromImage(
  image: HTMLImageElement | ImageBitmap,
  options: BitmapOptions = {},
): Promise<{ width: number; height: number; bits: Uint8Array }> {
  const { threshold = 128, invert = false } = options;
  const imageData = await sourceToImageData(image, 'bitmapFromImage');
  const { width, height, data } = imageData;
  const bits = new Uint8Array(width * height);
  for (let i = 0, p = 0; i < bits.length; i++, p += 4) {
    const luma = 0.299 * data[p]! + 0.587 * data[p + 1]! + 0.114 * data[p + 2]!;
    const ink = luma < threshold;
    bits[i] = (invert ? !ink : ink) ? 1 : 0;
  }
  return { width, height, bits };
}

/**
 * Browser: renders a 1-bit bitmap as an `ImageData` for previewing what was
 * embedded (`1` = ink = black, `0` = paper = white).
 */
export function bitmapToImageData(bits: ArrayLike<number | boolean>, width: number, height: number): ImageData {
  if (typeof ImageData !== 'function') throw new Error('veilmark: bitmapToImageData() needs ImageData (browser only)');
  const pixels = width * height;
  if (bits.length < pixels) throw new Error(`E_PAYLOAD: a ${width}x${height} bitmap needs ${pixels} pixels, got ${bits.length}`);
  const img = new ImageData(width, height);
  for (let i = 0, p = 0; i < pixels; i++, p += 4) {
    const v = bits[i] ? 0 : 255;
    img.data[p] = v;
    img.data[p + 1] = v;
    img.data[p + 2] = v;
    img.data[p + 3] = 255;
  }
  return img;
}
