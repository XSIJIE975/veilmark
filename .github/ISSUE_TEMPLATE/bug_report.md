---
name: Bug report
about: Something does not behave as documented
title: "[Bug] "
labels: ["bug"]
---

**What happened?**

A clear description of the problem, including the full error message or the
exit status if there is one.

**Where did it happen?**

- Package or tool: npm `veilmark` / a Rust crate (which one) / the `veilmark` CLI
- Version:
- Environment: operating system; browser and version, or Node version

**How to reproduce it**

The exact command or code, the parameters (`strength`, payload length, image
size), and the seeds used. `veilmark gen` produces a synthetic test image if
the problem does not depend on a particular picture.

**What did you expect to happen?**

**Anything else?**

Logs, the `class=… ber=… confidence=… crc=…` line, a screenshot. An image
that reproduces the problem helps most — please use a sample that carries no
real identifiers, hostnames or personal data.

Removal, the seeds being readable or a modified client are the documented
boundaries of the tool, not defects: see
[docs/security-model.md](https://github.com/XSIJIE975/veilmark/blob/main/docs/security-model.md).
