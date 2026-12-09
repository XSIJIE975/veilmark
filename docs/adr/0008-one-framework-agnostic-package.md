# 0008 — One framework-agnostic npm package

- **Status**: accepted
- **Date**: 2026-12-01

## Context

The watermark must be reachable from any frontend architecture: bundlers,
plain `<script>` pages, and off the main thread. A package per framework
(React hook, Vue composable, …) would multiply the surface to test and to
document, and would tie the release to each framework's release cycle.

## Decision

One npm package, `veilmark`, with no runtime dependencies and no framework
dependency. It ships the same JavaScript core as:

- an **ESM** build for bundlers,
- a **CommonJS** build for Node,
- a single-file **IIFE** build with the wasm inlined, for `<script>` tags,
- a module **Worker** build and a small client for it.

Framework integration is a dozen lines at the call site — initialise once,
create an engine, embed. The repository shows them as examples (`vite-react`,
`vite-vue`, `worker-demo`, `vanilla-script-tag`); it does not publish
wrappers.

## Consequences

- One API, one test suite and one document set serve every stack; a new
  framework needs no new package.
- The package has nothing to re-bundle: `esbuild` and `typescript` are
  build-time only, so nothing of a user's dependency tree is constrained.
- Users of a framework get an example to copy rather than a package to
  install, and the engine lifecycle in their components is their own code.
- The IIFE build works from `file://` and needs no bundler; the ESM build
  lets bundlers emit the `.wasm` as an asset.
