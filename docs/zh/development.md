# 开发文档

构建、测试、修改、发布 VeilMark 所需的全部内容。贡献流程（issue、pull request、changeset、ADR 流程）见 [CONTRIBUTING.md](../../CONTRIBUTING.md)（英文）；本文只讲代码。

## 环境要求

| 工具 | 版本 | 用途 |
|---|---|---|
| Rust | 1.84+（CI 使用 1.92） | edition 2021、`f32::round_ties_even`；`rust-version` 1.84 是最低要求 |
| `wasm32-unknown-unknown` target | — | 浏览器构建（`rustup target add wasm32-unknown-unknown`） |
| wasm-pack | 0.14+ | 生成 `web/pkg`，并缓存匹配版本的 `wasm-bindgen` |
| Node.js | 20+ | `web/` 构建、冒烟测试、wasm 测试 runner |
| `wasm-opt`（可选） | binaryen | 更小的 wasm |

**不需要 Python**：仓库内不包含任何 Python 代码。上游 `blind_watermark` 只作为算法出处引用（`docs/adr/0001-single-format-dithered-qim.md`）。

## 目录与依赖策略

```
crates/veilmark-core      图片水印 + 整页水印（算法与格式），零依赖
crates/veilmark-wasm      wasm-bindgen 薄层（校验 + 错误映射）
crates/veilmark-recover   基于原图的多尺度 NCC 裁剪/缩放还原
crates/veilmark-attacks   攻击生成（CLI 与测试共用）
crates/veilmark-cli       veilmark 二进制
web/                      veilmark npm 包（ESM / CJS / IIFE / Worker）+ 冒烟测试
examples/                 传统 script、Vite+Vue、Vite+React、Worker 四个示例
docs/                     本指南、使用、接入、格式规范、安全模型、鲁棒包络、ADR
GLOSSARY.md               术语表
```

依赖策略（ADR-0003）：core **零依赖**；wasm 仅 `wasm-bindgen` + `console_error_panic_hook`；CLI/工具可用 `clap`、`image`；web 包**零运行时依赖**（esbuild/TypeScript 只在构建期）。

## 核心模块职责

| 模块 | 职责 | 备注 |
|---|---|---|
| `dims.rs` | 所有尺寸计算，全部 checked | `MAX_PIXELS = 2²⁶`；`block_num = ⌊W/8⌋·⌊H/8⌋`（W、H 为补成偶数后的尺寸） |
| `rng.rs` | MT19937（numpy legacy 播种） | 抽样顺序**属于格式** |
| `color.rs` | BT.601 YUV（f32、0..255、U/V 以 127.5 为中心） | 精确逆矩阵 |
| `dwt.rs` | 一层正交 Haar；`dwt2_full` / `dwt2_ll` / `idwt2` | 提取不算细节子带 |
| `dct.rs` | 正交 4×4 DCT-II，f64 累加 | 常量基表 |
| `svd.rs` | AᵀA 上的 Jacobi 求前两个奇异三元组 | 相对容差；可只算特征值 |
| `qim.rs` | 抖动 QIM：`embed_value*` / `extract_frac` / `soft_metric` | 规范见 `docs/format.md` §4 |
| `crc.rs` | CRC-16/CCITT-FALSE | 信封完整性门 |
| `conv.rs` | 码率½ K=7 卷积码 + 软判决 Viterbi | 133/171，6 尾比特 |
| `payload.rs` | 信封与载荷类别 S8…S256 | 规范见 §6 |
| `image.rs` | `Gray8/Rgb8/Rgba8`、面积/双线性缩放、裁剪/粘贴、`document_like` | recover/attacks/CLI 共用 |
| `watermarker.rs` | `Watermarker`、`Strength`、`ExtractReport`、分块循环、并行分带 | 唯一有状态类型 |
| `error.rs` | `Error` + 稳定 `code()`（`E_*`） | wasm 层原样复用 |
| `fft.rs` | 2 的幂长度的基-2 复数 FFT，支持跨步寻址 | 只有整页读取器的导频锁定在用；crate 私有 |
| `screen/mod.rs` | 整页瓦片：由密钥推出的小块布局、瓦片渲染、4 字节信封、`ScreenReader` 的公开类型 | 规范见 `docs/format.md` 第二部分；抽样顺序**属于格式** |
| `screen/deficit.rs` | 平坦底色的亏缺图（形态学 range 门限、33×33 局部均值） | 读取器的前端 |
| `screen/reader.rs` | 按瓦片周期折叠、FFT 导频锁定、软解码、周期搜索 | 由 CLI 与 wasm 导出（`screenProbeRgba` / `screenExtractRgba`，ADR-0005）共用 |

## 不可破坏的不变量

1. **格式是版本化的，不是偶然的。** 改动 `rng.rs` 的抽样顺序、`qim.rs` 的格点、`payload.rs` 的信封或 `watermarker.rs` 的置换，都会改变"哪些图能解出"；`screen/mod.rs` 里的小块布局与信封同理，改了就是"哪些截图能解出"。必须升 `payload::VERSION`、更新 `docs/format.md`、写 ADR。
2. **跨平台逐位确定。** 与 wasm 对齐的构建不得开 `-C target-cpu=native`；测试断言"并行 == 串行"逐字节相等。
3. **对调用方输入不 panic。** 所有公开入口校验尺寸/缓冲长度/载荷大小/类别容量，返回 `Error`；panic 只留给内部不变量（`debug_assert!`）。
4. **core 零依赖**、`#![forbid(unsafe_code)]`、`#![deny(missing_docs)]`。
5. **容量算术全部 checked**：wasm32 的 `usize` 是 32 位，回归测试 `rejects_overflowing_dimensions_on_wasm32` 钉住这一点。

## 构建与测试

```console
cargo test --workspace --release                     # 原生：各 crate 的单元 + 文档测试（1 个长测试默认忽略）
cargo test -p veilmark-core --features parallel      # 含并行一致性测试
cargo test -p veilmark-wasm --target wasm32-unknown-unknown   # wasm 目标测试；需匹配版本的 runner
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
cd web && npm install && npm run build && npm test   # Node 冒烟测试 + 类型检查
```

`.cargo/config.toml` 用的是裸名 `wasm-bindgen-test-runner`，所以先装匹配版本：`cargo install wasm-bindgen-cli --version 0.2.130`（CI 也是这么做的）。若本机 PATH 里是旧版 runner，用 `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=/path/to/runner` 对单条命令覆盖。

### 测试分层

| 层 | 位置 | 证明什么 |
|---|---|---|
| 数值内核 | core 单测 | MT19937 对 numpy 参考值、SVD 对 numpy 结果、DCT/DWT 往返与能量、QIM 往返（含削顶上限） |
| 格式 | core 单测 | 信封每个单比特翻转都被拒；每个类别往返；随机比特 CRC 通过率 ≈ 1/65536 |
| 管线 | core 单测 | RGBA/RGB 往返、奇数尺寸、最小图、纯色/全黑/全白、错种子/错强度/关抖动 → 未检测到、1…256 字节、PSNR 下限 |
| 并行 | core（feature） | 并行与串行**逐字节一致**（此测试抓到过丢通道 bug） |
| 整页瓦片 | core 单测 | 瓦片与**仅凭 `docs/format.md` 写出的独立参考**逐像素一致（MT19937 用 numpy RandomState）——`tile_matches_the_independent_reference` 钉住 4 组（载荷, 密钥）的 FNV-1a 指纹；信封每个单比特翻转都被拒；合成截图盲读：原生倍率、任意起点裁切（并报出起点）、缩放（周期搜索）、错密钥与干净页 → 未检测到；不足一块瓦片的条形裁切在 1.5× / 2× 下保持真实比例（曾会被拉伸成整块瓦片） |
| wasm 边界 | `veilmark-wasm/tests/wasm.rs` | wasm 内嵌入/提取、wasm32 溢出拒绝、助手语义 |
| 攻击 | `veilmark-attacks` | 多质量 JPEG PSNR、缩放/裁剪/补回不变量、噪声确定性、旋转 90/180/360 |
| 还原 | `veilmark-recover` | 10 组随机裁剪+缩放 ≤1 px、退化输入、端到端"水印→裁剪缩放→还原→提取" |
| 包 | `web/test/smoke.mjs` | CJS/ESM/IIFE/Worker 表面、浏览器助手报错、位图打包、logo 端到端、`packScreenId` 与整页瓦片的载荷上限 |
| CLI | CI | gen → inspect → embed → extract → 空图被拒 → attack → recover → robustness → sweep → bench → screen-tile → screen-extract → 干净图被拒 |

鲁棒性**数字**不是测试，而是 `veilmark robustness` / `sweep` 在当机实测的产物，文档表格可随时重算。

## 修改指引

- **加强度预设**：改 `watermarker.rs` 的常量 + `parse` + `name` + 测试，并补 `docs/robustness.md` 实测行。
- **加载荷类别**：`payload.rs` 的枚举（判别值即字节容量）+ `ALL` + 类别表测试；提取端按升序尝试，旧图仍可解。
- **改嵌入格式**：写 ADR → 升 `VERSION` → 更新 `docs/format.md`（规范级，第三方应能据此写解码器）→ 重测鲁棒表 → 决定 `with_dither(false)` 是否还有意义。
- **性能**：`veilmark bench -i img.png` 看 ms/PSNR/线程数；热路径是逐块 DCT + Jacobi SVD；并行按块行分带（≥8192 块才启用，wasm 永远单线程）。

## 代码风格

英文注释与 rustdoc，公开项必须有文档（`missing_docs` 已 deny）；`cargo fmt` 是唯一格式权威；数值内核允许索引循环，用带一行理由的 `#[allow(clippy::needless_range_loop)]`，不要为了 lint 把数学写拧；错误用类型而不是字符串；测试名描述行为。

## CI

| Job | 内容 |
|---|---|
| `rust`（ubuntu + windows） | fmt、clippy `-D warnings`、workspace 测试、无默认 feature 的 core、安装 0.2.130 CLI、wasm32 测试 |
| `msrv` | 在声明的 `rust-version` 上 `cargo check --workspace --all-targets --locked` |
| `wasm` | wasm-pack 构建 + **体积预算 gzip ≤ 96 KiB**（ADR-0005 由 64 KiB 上调） |
| `web` | 构建 wasm、`npm install && npm run build && npm test` |
| `examples` | 构建 npm 包、检查纯 `<script>` 示例、构建三个 Vite 示例 |
| `release-scripts` | 根目录 `npm test`——发布脚本的版本守卫只在真实发布前跑这一次 |
| `cli` | 完整命令行往返（含还原、sweep 与整页水印） |

`.github/workflows/version.yml`（push 到 `main`）打开 changesets 的版本 PR；`.github/workflows/release.yml`（`v*` tag，或手动触发、默认 dry run）发布到 npm 与 crates.io。发版步骤见 [`docs/development.md` 的 Release checklist](../development.md#release-checklist)（英文）；账号与仓库侧的设置属于发布者本人，不放在仓库里。

## 发布清单

版本由 changesets 管理，不要手工改。

1. fmt/clippy/全部测试/web 测试/CI 全绿。
2. 在安静机器上重算 `docs/robustness.md` 的数字。
3. `npm run changeset` → 选 `patch` / `minor` / `major` → 提交。
4. 合并 **Version Packages** PR（`changeset version` + `scripts/sync-versions.mjs` 同步 `Cargo.toml`、`web/package.json`、`Cargo.lock`）。
5. 打 tag：`git tag vX.Y.Z && git push origin vX.Y.Z`。`Release` 构建、测试，按依赖顺序发布到 npm 与 crates.io（幂等），并创建 GitHub Release。
6. 本地可用 `DRY_RUN=1 node scripts/release.mjs` 演练，或以 `dry_run: true` 运行 workflow。

## 调试工具

| 工具 | 用途 |
|---|---|
| `veilmark inspect --size WxH` | 各类别容量、最小图尺寸、最大载荷 |
| `veilmark bench -i img.png` | ms + PSNR + 线程数 |
| `veilmark sweep -i orig.png --payload …` | 逐 JPEG 质量误码率（抖动/无抖动对照） |
| `Watermarker::block_soft_rgba` | 逐块软值图（定位受损区域） |
| `Watermarker::coded_metrics_rgba/rgb` | 指定类别的逐编码比特软值（对已知码字算 BER） |
| `veilmark attack -i marked.png -a jpeg:30 --save out.jpg` | 造特定攻击样本 |
