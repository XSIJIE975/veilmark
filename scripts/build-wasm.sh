#!/usr/bin/env bash
# Builds web/pkg (ESM glue + wasm) for the web package.
set -euo pipefail
cd "$(dirname "$0")/.."
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
