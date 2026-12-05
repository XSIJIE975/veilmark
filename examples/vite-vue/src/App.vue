<script setup lang="ts">
import { ref } from 'vue';
import { useVeilMark } from './composables/useVeilMark';

const payload = ref('id-0000001');
const strength = ref<'light' | 'standard' | 'strong'>('standard');
const file = ref<File | null>(null);
const originalUrl = ref('');
const resultUrl = ref('');
const busy = ref(false);
const report = ref('');
const error = ref('');

// One engine per component instance; the same options must be used to extract.
const { ready, initError, embed, extract } = useVeilMark(() => ({
  blockSeed: 1234,
  payloadSeed: 5678,
  strength: strength.value,
}));

function onFile(event: Event) {
  const input = event.target as HTMLInputElement;
  file.value = input.files?.[0] ?? null;
  if (originalUrl.value) URL.revokeObjectURL(originalUrl.value);
  if (resultUrl.value) URL.revokeObjectURL(resultUrl.value);
  originalUrl.value = file.value ? URL.createObjectURL(file.value) : '';
  resultUrl.value = '';
  report.value = '';
  error.value = '';
}

async function runEmbed() {
  if (!file.value) return;
  busy.value = true;
  error.value = '';
  try {
    const t0 = performance.now();
    const blob = await embed(file.value, payload.value);
    resultUrl.value = URL.createObjectURL(blob);
    report.value = `embedded in ${(performance.now() - t0).toFixed(0)} ms → ${(blob.size / 1024) | 0} KB ${blob.type}`;
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function runExtract() {
  if (!resultUrl.value) return;
  busy.value = true;
  error.value = '';
  try {
    const blob = await fetch(resultUrl.value).then((r) => r.blob());
    const r = await extract(blob);
    report.value =
      `text: ${JSON.stringify(r.text)}\n` +
      `classBytes: ${r.classBytes}   ber: ${r.ber.toFixed(4)}   confidence: ${r.confidence.toFixed(3)}\n` +
      `hex: ${r.payloadHex}`;
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function extractFromOriginal() {
  if (!file.value) return;
  busy.value = true;
  error.value = '';
  try {
    const r = await extract(file.value);
    error.value = `unexpected: the original decoded as ${JSON.stringify(r.text)}`;
  } catch (err) {
    report.value = `original image (no watermark): ${err instanceof Error ? err.message : String(err)}`;
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <main>
    <h1>VeilMark · Vue 3 + Vite</h1>
    <p v-if="!ready" class="status">{{ initError ? `init failed: ${initError}` : 'loading wasm…' }}</p>

    <label>
      Image
      <input type="file" accept="image/*" @change="onFile" />
    </label>
    <label>
      Payload
      <input v-model="payload" :maxlength="256" />
    </label>
    <label>
      Strength
      <select v-model="strength">
        <option value="light">light</option>
        <option value="standard">standard</option>
        <option value="strong">strong</option>
      </select>
    </label>
    <button :disabled="!file || busy" @click="runEmbed">Embed → preview</button>
    <button :disabled="!resultUrl || busy" @click="runExtract">Extract from preview</button>
    <button :disabled="!file || busy" @click="extractFromOriginal">Extract from ORIGINAL (should fail)</button>

    <div class="row">
      <figure v-if="originalUrl">
        <figcaption>Original</figcaption>
        <img :src="originalUrl" alt="original" />
      </figure>
      <figure v-if="resultUrl">
        <figcaption>Watermarked (right-click to save)</figcaption>
        <img :src="resultUrl" alt="watermarked" />
      </figure>
    </div>
    <pre v-if="report">{{ report }}</pre>
    <pre v-if="error" class="error">{{ error }}</pre>
  </main>
</template>

<style>
  body { font-family: system-ui, sans-serif; margin: 2rem; color-scheme: light dark; }
  label { display: block; margin: .5rem 0; }
  button { margin: .25rem .5rem .25rem 0; }
  img { max-width: 45vw; border: 1px solid #8885; }
  .row { display: flex; gap: 1rem; flex-wrap: wrap; }
  pre { background: #8882; padding: .5rem 1rem; white-space: pre-wrap; }
  .error { color: #c0392b; }
  .status { opacity: .7; }
</style>
