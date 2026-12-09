# 0007 — Whole images and whole pages only

- **Status**: accepted
- **Date**: 2026-12-01

## Context

A watermark can cover a whole image or only a chosen region of it — a
"region of interest", the shape a local watermark would take. The upstream
project is sometimes used for the whole-image case only; a regional variant
would let one image carry different identifiers in different places, at the
price of fewer repeats per identifier in each region.

The request that VeilMark answers is to mark every image a page produces,
and every screenshot of the page.

## Decision

VeilMark watermarks whole images and whole pages. It has no region-of-interest
mode, and none is planned: the API has no rectangle to which the payload
would be confined.

## Consequences

- Every coded bit is repeated across the whole image or the whole viewport,
  which is the redundancy the robustness envelope relies on
  ([ADR-0001](0001-single-format-dithered-qim.md)).
- One image carries one payload. Two identifiers in one image is not
  something VeilMark does.
- The region-of-interest entry in [GLOSSARY.md](../../GLOSSARY.md) is kept
  as a definition of the term, marked out of scope.
