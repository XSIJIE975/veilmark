# Security model

VeilMark is a **leak-tracing** tool. It answers *"which copy of this image
is this?"* after a leak. It is not access control, not encryption, not DRM.

## What it does

| Threat | Effective? |
|---|---|
| An insider screenshots or saves a watermarked image and it leaks | **Yes** — the payload (a user / session / document identifier) is recoverable from the leaked pixels if the image was not heavily re-encoded. |
| A leaked image is cropped or resized before release | **With the original image**, yes (template recovery). Without it, no. |
| A leaked image is re-encoded as low-quality JPEG | Only down to a documented quality floor (see `robustness.md`). Below it the watermark is destroyed — and the tool says *not detected*, it does not invent an answer. |
| Copy-pasting text out of the page | No — a bitmap watermark does not cover text unless the page is rasterised. |
| Removing the watermark with DevTools | The watermark is in the pixels, not the DOM, so DevTools cannot remove it. But the embedder can be *prevented* from running (a modified client) — see below. |
| An attacker with the client bundle recovers the seeds | **Yes, they can.** Seeds in the browser are white-box. |
| Proving in court that a specific person leaked a specific image | Only together with server-side records that map payload → user → document → time, and a documented extraction procedure. |

## What it does not do

- It does **not** stop anyone from reading, copying or sharing the image.
- It does **not** keep the payload secret. The payload is an opaque
  identifier; never embed personal data, tokens or secrets.
- It does **not** survive a determined attacker who controls the client:
  they can read the seeds from the bundle, embed a different payload, or
  skip embedding entirely.

## Design choices that follow

1. **Payloads are opaque identifiers.** Resolve them to a person only on the
   server. A leaked watermark therefore leaks nothing on its own.
2. **Seeds are batch keys.** Rotate `block_seed` / `payload_seed` per tenant
   or per release window and keep the mapping server-side. Treat a seed as
   "public to anyone who reads JavaScript", because it is.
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

- [ ] Payload = opaque ID, resolved server-side; no PII in the image.
- [ ] Seeds rotated per tenant/batch; mapping stored server-side.
- [ ] Watermarked exports are PNG/WebP-lossless, or JPEG quality ≥ 75.
- [ ] The embedder runs on every path that produces a downloadable or
      previewable image (intercept at the data layer, not in a component).
- [ ] The server keeps `{payload, user, document, time, seeds}` for the
      retention period the investigation requires.
- [ ] Users are informed that images are watermarked (policy and, in some
      jurisdictions, law).
- [ ] A visible overlay ("confidential — user X") is used alongside the
      blind watermark: it deters casual leaks; the blind mark survives where
      the overlay is cropped away.
