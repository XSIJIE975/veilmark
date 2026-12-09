# Security model

VeilMark is a **leak-tracing** tool: after the fact, it tells one copy of an
image from another. It is not access control, not encryption, not DRM.

## What it does

| Situation | Effective? |
|---|---|
| A watermarked image is saved or screenshotted | **Yes** — the payload is recoverable from the pixels if the image was not heavily re-encoded. |
| The image is cropped or resized | **With the original image**, yes (template recovery). Without it, no. |
| The image is re-encoded as low-quality JPEG | Only down to a documented quality floor (see `robustness.md`). Below it the watermark is destroyed — and the tool says *not detected*, it does not invent an answer. |
| Copy-pasting text out of the page | No — a bitmap watermark does not cover text unless the page is rasterised. |
| Removing the watermark with DevTools | The watermark is in the pixels, not the DOM, so DevTools cannot remove it. But the embedder can be *prevented* from running (a modified client) — see below. |
| The seeds are read out of the client bundle | **Yes, anyone can.** Seeds in the browser are white-box. |
| Tying an image to one recipient on the strength of the watermark alone | Only together with server-side records of what each payload stands for and when it was issued, and a documented extraction procedure. |

Since 0.3.0 the **screen reader is also in the wasm package**, so a page can
read a screenshot locally (`screenProbeBlob`). This does not change the threat
model: the seeds and the tile format already live in the page, so anyone who
can run it can build a tile or read one. The browser reader only removes a
round-trip to the CLI; the payload is still an opaque id, never a secret, and
the CLI remains the authoritative forensic tool.

## What it does not do

- It does **not** stop anyone from reading, copying or sharing the image.
- It does **not** keep the payload secret. The payload is an opaque
  identifier; never embed personal data, tokens or secrets.
- It does **not** survive a modified client: whoever controls the page can
  read the seeds from the bundle, embed a different payload, or skip
  embedding entirely.

## Design choices that follow

1. **Payloads are opaque identifiers.** Resolve them only on the server.
   The watermark on its own therefore tells nothing about anyone.
2. **Seeds are not secrets.** When `block_seed` / `payload_seed` are changed,
   keep the record of which pair was used when on the server. Treat a seed
   as "public to anyone who reads JavaScript", because it is.
3. **Detection is explicit.** The CRC-gated decoder returns `E_NOT_DETECTED`
   rather than garbage. A forensic report must record the confidence value
   alongside the payload.
4. **The original image is a secret worth protecting.** Recovery of
   geometric attacks requires it; it also lets anyone re-run the pipeline.
   Store it where the watermarked derivatives are stored, with the same
   access control.
5. **Export formats matter.** If the application exports the watermarked
   bitmap as JPEG ≤ 30, the watermark may already be gone *inside the
   application*. Prefer PNG / WebP-lossless for anything that must remain
   traceable.

## Threat-model checklist for integrators

- [ ] Payload = opaque ID, resolved server-side; no personal data in the image.
- [ ] When seeds are changed, which pair was used when is stored server-side.
- [ ] Watermarked exports are PNG/WebP-lossless, or JPEG quality ≥ 75.
- [ ] The embedder runs on every path that produces an image (intercept at
      the data layer, not in a component).
- [ ] The server keeps, for each payload, what it stands for, when it was
      issued and with which seeds, for as long as it may be needed.
- [ ] Users are informed that images are watermarked (policy and, in some
      jurisdictions, law).
- [ ] A visible overlay can be used alongside the blind watermark: the
      overlay is seen at a glance, and the blind mark survives where the
      overlay is cropped away.
