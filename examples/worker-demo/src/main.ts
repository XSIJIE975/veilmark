import {
  createVeilMark,
  createWorker,
  embedInWorker,
  embedRgbaInPlace,
  extractInWorker,
  extractRgba,
  getErrorCode,
  imageDataToRgba,
  init,
  rgbaToImageData,
} from 'veilmark';

const SEEDS: [number, number] = [1234, 5678];
const WIDTH = 1920;
const HEIGHT = 1080;

const canvas = document.getElementById('canvas') as HTMLCanvasElement;
const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
const out = document.getElementById('out') as HTMLPreElement;

/** A synthetic frame: gradient, text, fine grid and a little deterministic noise. */
function drawFrame(): ImageData {
  const g = ctx.createLinearGradient(0, 0, WIDTH, HEIGHT);
  g.addColorStop(0, '#0b1d3a');
  g.addColorStop(1, '#7fb3d5');
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, WIDTH, HEIGHT);
  ctx.fillStyle = '#f1faee';
  ctx.font = 'bold 120px system-ui, sans-serif';
  ctx.fillText('VeilMark 1080p', 80, 220);
  ctx.strokeStyle = '#0004';
  for (let x = 0; x < WIDTH; x += 16) {
    ctx.beginPath();
    ctx.moveTo(x, 0);
    ctx.lineTo(x, HEIGHT);
    ctx.stroke();
  }
  const frame = ctx.getImageData(0, 0, WIDTH, HEIGHT);
  for (let i = 0; i < frame.data.length; i += 4) frame.data[i] ^= i & 0xff; // deterministic "noise"
  return frame;
}

/** `Extracted.text` is `string | undefined` (wasm class); the worker result uses `null`. */
function describe(r: { text: string | null | undefined; classBytes: number; ber: number; confidence: number }) {
  return `text: ${JSON.stringify(r.text)}  classBytes: ${r.classBytes}  ber: ${r.ber.toFixed(4)}  confidence: ${r.confidence.toFixed(3)}`;
}

async function run() {
  const payload = (document.getElementById('payload') as HTMLInputElement).value;
  const inline = (document.getElementById('inline') as HTMLInputElement).checked;
  const lines: string[] = [];
  const log = (s: string) => {
    lines.push(s);
    out.textContent = lines.join('\n');
  };

  await init();
  const frame = drawFrame();

  // --- main thread, for comparison
  const mainRgba = imageDataToRgba(frame).slice(); // keep `frame` intact
  const wm = createVeilMark({ blockSeed: SEEDS[0], payloadSeed: SEEDS[1] });
  let t0 = performance.now();
  embedRgbaInPlace(wm, mainRgba, WIDTH, HEIGHT, payload);
  let t1 = performance.now();
  const mainResult = extractRgba(wm, mainRgba, WIDTH, HEIGHT);
  let t2 = performance.now();
  log(`main thread      : embed ${(t1 - t0).toFixed(0)} ms, extract ${(t2 - t1).toFixed(0)} ms → ${describe(mainResult)}`);

  // --- worker
  const worker = createWorker({ inline });
  try {
    // imageDataToRgba(frame) is a *view* on the ImageData buffer; embedding in the
    // worker transfers (detaches) it, so pass a copy and keep `frame` for the canvas.
    const pixels = imageDataToRgba(frame).slice();
    t0 = performance.now();
    const marked = await embedInWorker(worker, pixels, WIDTH, HEIGHT, payload, SEEDS);
    t1 = performance.now();
    log(pixels.byteLength === 0 ? 'input buffer was transferred to the worker (detached here)' : 'input buffer kept');
    const result = await extractInWorker(worker, marked.slice(), WIDTH, HEIGHT, SEEDS);
    t2 = performance.now();
    log(`${inline ? 'worker (blob url)' : 'worker (file url)'}: embed ${(t1 - t0).toFixed(0)} ms, extract ${(t2 - t1).toFixed(0)} ms → ${describe(result)}`);
    ctx.putImageData(rgbaToImageData(marked, WIDTH, HEIGHT), 0, 0);
  } catch (err) {
    log(`worker failed: ${getErrorCode(err) ?? ''} ${err instanceof Error ? err.message : String(err)}`);
  } finally {
    worker.terminate();
  }
}

(document.getElementById('run') as HTMLButtonElement).addEventListener('click', () => {
  out.textContent = 'running…';
  run().catch((err) => {
    out.textContent = `failed: ${err instanceof Error ? err.message : String(err)}`;
  });
});

drawFrame();
