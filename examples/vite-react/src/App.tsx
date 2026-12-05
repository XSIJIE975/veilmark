import { useEffect, useState, type ChangeEvent } from 'react';
import { getErrorCode } from 'veilmark';
import { useVeilMark } from './hooks/useVeilMark';

type Strength = 'light' | 'standard' | 'strong';

export default function App() {
  const [payload, setPayload] = useState('id-0000001');
  const [strength, setStrength] = useState<Strength>('standard');
  const [file, setFile] = useState<File | null>(null);
  const [originalUrl, setOriginalUrl] = useState('');
  const [resultUrl, setResultUrl] = useState('');
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState('');
  const [error, setError] = useState('');

  const { ready, initError, embed, extract } = useVeilMark({ blockSeed: 1234, payloadSeed: 5678, strength });

  // Revoke object URLs when they are replaced / on unmount.
  useEffect(() => () => {
    if (originalUrl) URL.revokeObjectURL(originalUrl);
    if (resultUrl) URL.revokeObjectURL(resultUrl);
  }, [originalUrl, resultUrl]);

  function onFile(event: ChangeEvent<HTMLInputElement>) {
    const next = event.target.files?.[0] ?? null;
    setFile(next);
    setOriginalUrl(next ? URL.createObjectURL(next) : '');
    setResultUrl('');
    setReport('');
    setError('');
  }

  async function run(label: string, fn: () => Promise<void>) {
    setBusy(true);
    setError('');
    try {
      const t0 = performance.now();
      await fn();
      setReport((r) => `${label} (${(performance.now() - t0).toFixed(0)} ms)\n${r}`);
    } catch (err) {
      const code = err instanceof Error ? getErrorCode(err) : undefined;
      setError(`${code ? `${code}: ` : ''}${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setBusy(false);
    }
  }

  const onEmbed = () =>
    run('embed', async () => {
      if (!file) throw new Error('choose an image first');
      const blob = await embed(file, payload);
      setResultUrl(URL.createObjectURL(blob));
      setReport(`${(blob.size / 1024) | 0} KB ${blob.type}`);
    });

  const onExtract = () =>
    run('extract', async () => {
      const blob = await fetch(resultUrl).then((r) => r.blob());
      const r = await extract(blob);
      setReport(
        `text: ${JSON.stringify(r.text)}\nclassBytes: ${r.classBytes}   ber: ${r.ber.toFixed(4)}   confidence: ${r.confidence.toFixed(3)}\nhex: ${r.payloadHex}`,
      );
    });

  const onExtractOriginal = () =>
    run('extract from ORIGINAL', async () => {
      if (!file) throw new Error('choose an image first');
      const r = await extract(file);
      setReport(`unexpected: decoded ${JSON.stringify(r.text)}`);
    });

  return (
    <main>
      <h1>VeilMark · React 18 + Vite</h1>
      {!ready && <p className="status">{initError ? `init failed: ${initError}` : 'loading wasm…'}</p>}

      <label>
        Image <input type="file" accept="image/*" onChange={onFile} />
      </label>
      <label>
        Payload <input value={payload} maxLength={256} onChange={(e) => setPayload(e.target.value)} />
      </label>
      <label>
        Strength{' '}
        <select value={strength} onChange={(e) => setStrength(e.target.value as Strength)}>
          <option value="light">light</option>
          <option value="standard">standard</option>
          <option value="strong">strong</option>
        </select>
      </label>
      <button disabled={!file || busy} onClick={onEmbed}>Embed → preview</button>{' '}
      <button disabled={!resultUrl || busy} onClick={onExtract}>Extract from preview</button>{' '}
      <button disabled={!file || busy} onClick={onExtractOriginal}>Extract from ORIGINAL (should fail)</button>

      <div className="row">
        {originalUrl && (
          <figure>
            <figcaption>Original</figcaption>
            <img src={originalUrl} alt="original" />
          </figure>
        )}
        {resultUrl && (
          <figure>
            <figcaption>Watermarked (right-click to save)</figcaption>
            <img src={resultUrl} alt="watermarked" />
          </figure>
        )}
      </div>
      {report && <pre>{report}</pre>}
      {error && <pre className="error">{error}</pre>}
    </main>
  );
}
