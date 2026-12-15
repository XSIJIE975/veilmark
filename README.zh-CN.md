# VeilMark（隐印）

[![CI](https://github.com/XSIJIE975/veilmark/actions/workflows/ci.yml/badge.svg)](https://github.com/XSIJIE975/veilmark/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/veilmark)](https://www.npmjs.com/package/veilmark)
[![crates.io](https://img.shields.io/crates/v/veilmark-core)](https://crates.io/crates/veilmark-core)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**纯 Rust 实现的盲水印：浏览器里用 WebAssembly 嵌入，用 CLI 读取。**

VeilMark 把一个短标识（1–256 字节）藏进图像的低频结构，使它在 JPEG 重压缩、亮度变化、噪声、遮挡之后仍可读；**手握原图**时，裁剪和缩放之后也可读。提取只需要带水印的图和两个种子，不需要原图参与水印本身的计算。

它是 [`guofei9987/blind_watermark`](https://github.com/guofei9987/blind_watermark)（DWT → DCT → SVD → QIM）算法的从零 Rust 重写，并补上了原版没有的三件事：

- **逐块秘密抖动**：消除原版著名的压缩"死区"——在测试图上，原版格点在 JPEG q32、q36 丢掉约 22% 的比特，相邻质量却只有 1% 左右，于是这两档解不出、旁边的反而能解；
- **CRC 保护 + 卷积码的载荷**：图被破坏或根本没水印时报 *未检测到*，而不是返回乱码；
- **模板匹配还原**：有原图时，撤销裁剪/缩放攻击后再提取。

另有第二套信号——**整页水印（屏幕水印）**：标记的是*页面*而不是文件。一张 256×256 的瓦片只有 1–2 个灰阶深，平铺在整个视口上，页面截图里就带上一个 4 字节的 ID；截图被裁切、缩小、JPEG 压缩之后，这个 ID 仍然读得回来。

> 文档以英文为主（`README.md`、`docs/`），本文件是中文速览。

## 一览

| | |
|---|---|
| 核心算法 | `veilmark-core`——零依赖、`#![forbid(unsafe_code)]`；数值内核对照参考值，格式规则逐比特测试 |
| 浏览器 | `veilmark-wasm` → npm 包 `veilmark`（ESM / CJS / 单文件 IIFE / Worker） |
| 命令行 | `veilmark`：`embed`、`extract`、`screen-tile`、`screen-extract`、`attack`、`robustness`、`recover`、`bench`、`inspect`、`sweep`、`gen` |
| 性能（Node 24，单线程） | 1920×1080：嵌入 ≈ 100 ms，提取 ≈ 70 ms；320×240：约 4 ms / 3 ms |
| wasm 体积 | 原始 ≈ 180 KB，gzip ≈ 78 KB |
| 环境要求 | 浏览器：WebAssembly + ES2020；npm 包：Node ≥ 18；从源码构建：Rust 1.92（已钉住）——已发布的 crate 支持 1.84+ |

## 嵌入（前端）

前端负责嵌入图片水印，权威读取在 CLI；**页面截图**也可以在浏览器里读取（见下方 `screenProbeBlob`）。不需要任何服务端配置；种子随你的应用配置下发。

### 打包器项目（Vite / webpack / Rollup / Vue / React / Svelte …）

```ts
import { init, createVeilMark, embedBlob, extractBlob } from 'veilmark';

await init();                                    // 加载与 JS 同目录的 .wasm
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });

// 任意浏览器能解码成图片的 Blob / File
const marked: Blob = await embedBlob(file, wm, 'id-0000001|id-000000000');

// 需要时在浏览器里验证（可选）：
const result = await extractBlob(marked, wm);
console.log(result.text);                        // 'id-0000001|id-000000000'
```

Canvas 助手（`HTMLCanvasElement` / `OffscreenCanvas`）：

```ts
import { embedCanvas } from 'veilmark';
embedCanvas(canvas, wm, payload);                // 读 ImageData → 嵌入 → 放回
```

### 传统页面（`<script>` 标签，无构建）

```html
<script src="veilmark/dist/veilmark.iife.js"></script>
<script>
  (async () => {
    await VeilMark.init();                      // 该构建已内联 wasm
    const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
    const imageData = await VeilMark.embedImage(document.querySelector('img'), wm, 'id-0000001');
  })();
</script>
```

### 放进 Worker（≥1080p 建议）

```ts
import { createWorker, embedInWorker, imageDataToRgba } from 'veilmark'; // 客户端从根入口导出
const worker = createWorker();
const rgba = await embedInWorker(worker, imageDataToRgba(imageData), width, height, 'id-0000001', [1234, 5678]);
```

前提与注意：WebAssembly + ES2020；跨域图片要加 `crossorigin="anonymous"`（否则 canvas 被污染、读不到像素）；CSP 需要放行 `'wasm-unsafe-eval'`。详见 [web/README.md](web/README.md) 与 [docs/zh/integration.md](docs/zh/integration.md)。

### 载荷怎么选

用**不透明标识**，不要放个人信息。越短越稳：640×480 的图上 8 字节每通道重复 19 次；256 字节至少要 520×520 才装得下（4220 个编码比特），在 640×480 上只重复 1.1 次，抗攻击能力很弱。`veilmark inspect --size WxH` 可查任意尺寸。

种子**不是密码**：它们就在前端包里。见 [docs/security-model.md](docs/security-model.md)。

### 整页水印：给整个页面做水印

把一张瓦片平铺在视口上，页面就带上了水印。瓦片只有 1–2 个灰阶深，并且是*乘*进像素里的，所以在平坦浅色底上很难看出来：

```ts
import { init, packScreenId, screenTileBlob } from 'veilmark';

await init();
const url = URL.createObjectURL(
  await screenTileBlob(packScreenId('123456'), { blockSeed: 1234, payloadSeed: 5678 }));

const overlay = document.createElement('div');
Object.assign(overlay.style, {
  position: 'fixed', inset: '0', zIndex: String(Number.MAX_SAFE_INTEGER),
  pointerEvents: 'none', mixBlendMode: 'multiply',
  backgroundImage: `url("${url}")`, backgroundRepeat: 'repeat',
  backgroundSize: '256px 256px', imageRendering: 'pixelated',
});
document.body.append(overlay);
```

瓦片装的是**最多 4 字节的 ID**（`packScreenId`：1–8 位十进制数字，每字节两位）；文本请用图片水印。它只在平坦浅色底上承载信号。

浏览器里用与 CLI 相同的 `ScreenReader` 读回截图（也有 canvas / image / url 包装）：

```ts
import { screenProbeBlob } from 'veilmark';

const read = await screenProbeBlob(file, { blockSeed: 1234, payloadSeed: 5678 });
if (read.detected) {
  read.payloadHex;   // '00123456'，原样展示
  read.tilePx;       // 找到的瓦片周期：256、384、512 …
  read.pilotZ;       // 完好时 > 8，受损时约 4
} else {
  read.flatCoverage; // 截图中有多少平坦浅色区域可读
  read.tried;        // 没读到时：折过的每一个周期
}
```

**未命中不是错误**。知道缩放比例时传 `tilePx: 256 × scale`（1.5× 为 384，2× 为 512）可跳过搜索。该调用是同步的，wasm 内部无法中断：请放到 Worker 里，取消 = 终止 Worker。周期未知且截图被**缩放**过、或任何未命中，都会跑全量搜索（约 400 次折叠），实测 Chrome 下需要十几到二十几秒（1536×864–1920×1080 为 15–27 s）。数字与体积代价见 [docs/adr/0005-screen-reader-in-wasm.md](docs/adr/0005-screen-reader-in-wasm.md)。

## 读取（CLI）

```console
$ veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
id-0000001|id-000000000
class=S32 bytes=23 ber=0.0000 confidence=0.825 crc=true
```

退出码 `3` 表示 *未检测到*（种子错、图没水印、或水印已毁）。`confidence` 应当和载荷一起记录下来。

图片若被裁剪或缩放，提供原图：

```console
$ veilmark recover --original original.png -i copy.png -o restored.png
estimate: x=128 y=96 w=384 h=288 scale=0.8000 score=0.987 (412 ms)
restored 640x480 → restored.png
$ veilmark extract -i restored.png --block-seed 1234 --payload-seed 5678
```

带整页水印的页面截图用另一条命令读取，它自己找瓦片的裁切起点和缩放：

```console
$ veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678
00123456
pilot_z=21.40 tile_px=384.00 flat=0.590 folds=3 (511 ms) confidence=0.420 origin=(0,0) ber=0.0000
```

从源码安装：

```console
cargo install --locked --path crates/veilmark-cli
```

`veilmark screen-tile` 生成瓦片 PNG 文件。`veilmark attack` 把攻击链和提取合为一步；`veilmark robustness` 跑完整攻击矩阵，`--compare-plain` 可对照无抖动的格点；`veilmark sweep` 打印 JPEG 误码率曲线，`veilmark inspect` 打印容量表。完整参考：[docs/zh/usage.md](docs/zh/usage.md)。

## 能扛什么

在 640×480 合成测试图、18 字节载荷、standard 强度、CLI 默认种子下的实测（由 `veilmark robustness -i original.png --payload "…" --compare-plain` 生成，下表为一次抓取）：

| 攻击 | 有抖动（VeilMark） | 无抖动（原版格点） |
|---|---|---|
| 无攻击 | ok (0.84) | ok (0.84) |
| JPEG q = 90 / 75 / 60 / 50 / 40 | ok | ok |
| JPEG q = 30、20 | **未检测到** | **未检测到** |
| 缩放 ×0.8 / ×0.6 / ×0.5，不还原 | **未检测到** | **未检测到** |
| 亮度 ×0.9 / ×0.7 | ok (0.87) / ok (0.80) | **未检测到** |
| 亮度 ×1.1（高光削顶） | **未检测到** | **未检测到** |
| 灰度转换（BT.601） | ok (0.84) | ok (0.84) |
| 椒盐 1% | ok (0.76) | ok (0.76) |
| 遮挡 3 块 × 15% | ok (0.78) | ok (0.77) |
| 旋转 45° 再转回 | ok (0.48) | ok (0.52) |
| 裁掉 10% 边框后补回 | ok (0.54) | ok (0.52) |
| 只裁上下 / 只裁左右 10% 后补回 | ok (0.67) / ok (0.67) | ok (0.65) / ok (0.66) |
| 裁 10% + 缩放 ×0.80 → `recover`（ncc 0.99） | ok (0.38) | – |
| 裁 10% + 缩放 ×1.25 → `recover`（ncc 0.99） | ok (0.44) | – |

`ok (c)` = 载荷恢复，`c` 为置信度。无抖动一列是不含亮度重试的原始格点。各强度的质量下限：standard 从 JPEG q ≥ 33 起能解（8 字节载荷 q ≥ 30），strong 从 q ≥ 24 起；light 在 18 字节下从 q ≥ 45 起能解（更低质量非单调）。JPEG 扫描、死区与整页水印的实测包络见 [docs/robustness.md](docs/robustness.md)。

要诚实说清的边界：**不靠原图**则不保证缩放/裁剪/旋转后可读；JPEG 低于质量下限（standard 为 q < 33，strong 为 q < 24）、翻拍屏幕不保证；客户端被改则无从防御。盲水印是泄露溯源，不是访问控制——见 [docs/security-model.md](docs/security-model.md)。

## 目录结构

```
crates/
  veilmark-core/     算法、格式、单元测试             （零依赖）
  veilmark-wasm/     wasm-bindgen 绑定               （仅 wasm-bindgen）
  veilmark-recover/  裁剪/缩放模板匹配还原            （零依赖）
  veilmark-attacks/  JPEG/缩放/裁剪/亮度/…攻击生成     （image crate）
  veilmark-cli/      `veilmark` 命令行                （clap、image）
web/                 `veilmark` JS/TS 包 + 构建 + 冒烟测试
examples/            传统 script 标签、Vite+Vue、Vite+React、Worker 示例
docs/                格式规范、安全模型、鲁棒包络、ADR
GLOSSARY.md          术语表
```

## 构建与测试

```console
cargo test --workspace --release                       # 原生
cargo test -p veilmark-wasm --target wasm32-unknown-unknown   # wasm（Node runner）
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
cd web && npm install && npm run build && npm test
cargo run --release -p veilmark-cli -- gen -o t.png && \
cargo run --release -p veilmark-cli -- inspect --input t.png
```

`scripts/build-wasm.sh` / `.ps1` 封装了 wasm-pack 这一步。`parallel` feature（CLI 默认开）用原生线程并行处理块；wasm 构建为单线程。

## 文档

| 文档 | 解决什么 |
|---|---|
| **[docs/zh/user/README.md](docs/zh/user/README.md)** | **从这里开始使用**——五分钟上手、接入、读取、能力边界与常见问题（不含实现细节） |
| [docs/zh/integration.md](docs/zh/integration.md) | **前端接入**——ESM/CJS/IIFE/Worker、React/Vue 写法、CORS/CSP、错误码、性能 |
| [docs/zh/usage.md](docs/zh/usage.md) | **使用**——全部参数、容量表、文本与位图水印、完整 CLI 参考、排错 |
| [docs/format.md](docs/format.md) | 规范级格式说明（可据此写独立解码器） |
| [docs/robustness.md](docs/robustness.md) | 实测鲁棒包络与边界 |
| [docs/security-model.md](docs/security-model.md) | 防什么、不防什么 |
| [docs/adr/](docs/adr/README.md) | 格式为什么是这样 |
| [docs/zh/development.md](docs/zh/development.md) | 开发——模块地图、不变量、测试分层、如何改格式 |
| [GLOSSARY.md](GLOSSARY.md) | 术语表 |

文本与位图水印：载荷是 1–256 **字节**——UTF-8 字符串（文本水印）或任意字节；**图像水印**用 1 位位图打包（`packBitmap`/`unpackBitmap`，最多 2048 像素）。详见 [docs/zh/usage.md](docs/zh/usage.md)。

## 参与贡献

欢迎提 issue 和 pull request——[CONTRIBUTING.md](CONTRIBUTING.md)（英文）说明了构建、测试分层、每个可见变更所需的 changeset，以及格式变更如何记录。

## 许可证

[MIT](LICENSE)。算法源自 `blind_watermark`（MIT，© 2019 郭飞），见 [NOTICE](NOTICE)。
