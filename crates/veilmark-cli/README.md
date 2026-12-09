# veilmark-cli

The `veilmark` command-line tool — the reference reader and the measurement
bench for VeilMark:

| Command | What it does |
|---|---|
| `embed` / `extract` | write and read the image watermark |
| `screen-tile` / `screen-extract` | render the screen watermark tile; read a page screenshot without knowing its crop or scale |
| `attack` / `robustness` / `sweep` | apply attacks, run the full attack matrix, sweep JPEG quality |
| `recover` | undo a crop + scale attack against the original image |
| `bench` / `inspect` / `gen` | timings, the capacity table, a synthetic test image |

```console
cargo install veilmark-cli          # installs the `veilmark` binary
veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
```

Exit status `0` means detected and verified, `3` not detected, `2` a usage or
I/O error. Full reference: [docs/usage.md](https://github.com/XSIJIE975/veilmark/blob/main/docs/usage.md).

Part of [VeilMark](https://github.com/XSIJIE975/veilmark). License: MIT.
