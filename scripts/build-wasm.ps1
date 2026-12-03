# Builds web/pkg (ESM glue + wasm) for the web package.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
