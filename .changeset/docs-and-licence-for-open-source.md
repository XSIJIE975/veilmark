---
"veilmark-workspace": patch
---

Prepare the public release. From this version on the npm package ships its
licence: `LICENSE` and `NOTICE` are copied into `dist/` at build time, so the
published tarball carries the MIT text and the upstream attribution. Earlier
versions declared the licence in `package.json` but did not include the files.
The five crates ship the `LICENSE` file in their archives as well, and list
their keywords and categories on crates.io. The documentation was rewritten
for the public repository — the README in English and Chinese, the package
READMEs and the user guides — and the `veilmark-cli` registry description was
reworded to match. No API or format change.
