/**
 * IIFE entry (`dist/veilmark.iife.js`): a single classic-script file that
 * exposes `window.VeilMark` and carries the wasm binary inline as base64, so
 * it works from `file://`, a CDN or any page without a bundler or fetch.
 *
 * The wasm is compiled synchronously at load (a few ms for ~120 KB), so every
 * helper is usable immediately; `init()` / `initSync()` stay available and
 * are no-ops once ready.
 */

import { initSync as wasmInitSync, type SyncInitInput } from '../pkg/veilmark_wasm.js';
import {
  bitmapCapacity,
  bitmapFromImage,
  bitmapToImageData,
  capacity,
  createVeilMark,
  packBitmap,
  packScreenId,
  unpackBitmap,
  embedBlob,
  embedCanvas,
  embedImage,
  embedRgba,
  embedRgbaInPlace,
  embedUrl,
  Extracted,
  extractBlob,
  extractCanvas,
  extractImage,
  extractRgba,
  extractUrl,
  getErrorCode,
  imageDataToRgba,
  isReady,
  maxPayloadLen,
  minImageSize,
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
  VeilMark,
  version,
} from './core';
import { markReady } from './ready';

/** Injected by `build.mjs`: the wasm binary as base64. */
declare const __VEILMARK_WASM_B64__: string;

export type {
  EncodeOptions,
  CreateVeilMarkOptions,
  Payload,
  ScreenRead,
  ScreenReadOptions,
  ScreenTileOptions,
  StrengthSpec,
} from './core';

function base64ToBytes(base64: string): Uint8Array {
  if (typeof atob !== 'function') throw new Error('veilmark: this environment has no atob() to decode the inline wasm.');
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

/** Compiles the inline wasm (or `module`, when given). Idempotent. */
export function initSync(module?: SyncInitInput): void {
  wasmInitSync({ module: module ?? base64ToBytes(__VEILMARK_WASM_B64__) });
  markReady();
}

/** Resolves immediately; kept for API parity with the ESM build. */
export async function init(): Promise<void> {
  if (!isReady()) initSync();
}

// Auto-initialize: the bytes are already in this file, there is nothing to wait for.
try {
  initSync();
} catch (err) {
  // e.g. CSP without 'wasm-unsafe-eval'; the first helper call reports "not initialized".
  console.error('veilmark: automatic wasm initialization failed:', err);
}

export {
  bitmapCapacity,
  bitmapFromImage,
  bitmapToImageData,
  capacity,
  createVeilMark,
  packBitmap,
  packScreenId,
  unpackBitmap,
  embedBlob,
  embedCanvas,
  embedImage,
  embedRgba,
  embedRgbaInPlace,
  embedUrl,
  Extracted,
  extractBlob,
  extractCanvas,
  extractImage,
  extractRgba,
  extractUrl,
  getErrorCode,
  imageDataToRgba,
  isReady,
  maxPayloadLen,
  minImageSize,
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
  VeilMark,
  version,
};
