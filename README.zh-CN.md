# VeilMark（隐印）

**纯 Rust 实现的盲水印：浏览器里用 WebAssembly 嵌入，离线用 CLI 提取取证。**

VeilMark 把一个短标识（1–256 字节）藏进图像的低频结构，使它在 JPEG 重压缩、亮度变化、噪声、遮挡之后仍可读；**手握原图**时，裁剪和缩放之后也可读。提取只需要带水印的图和两个种子，不需要原图参与水印本身的计算。

它是 [`guofei9987/blind_watermark`](https://github.com/guofei9987/blind_watermark)（DWT → DCT → SVD → QIM）算法的从零 Rust 重写，并补上了原版没有的三件事：

- **逐块秘密抖动**：消除原版著名的压缩"死区"（某一 JPEG 质量下 40% 比特翻转，更低质量反而恢复）；
- **CRC 保护 + 卷积码的载荷**：图被破坏或根本没水印时报 *未检测到*，而不是返回乱码；
- **模板匹配还原**：有原图时，撤销裁剪/缩放攻击后再提取。

另有第二套信号——**整页水印（屏幕水印）**：标记的是*页面*而不是文件。一张 256×256 的瓦片只有 1–2 个灰阶深，平铺在整个视口上，页面截图里就带上一个 4 字节的 ID；截图被裁切、缩小、JPEG 压缩之后，这个 ID 仍然读得回来。

> 文档以英文为主（`README.md`、`docs/`），本文件是中文速览。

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

前提与注意：WebAssembly + ES2020；跨域图片要加 `crossorigin="anonymous"`（否则 canvas 被污染、读不到像素）；CSP 需要放行 `'wasm-unsafe-eval'`。详见 `web/README.md`。

### 载荷怎么选

用**不透明标识**，不要放个人信息。越短越稳：640×480 的图上 8 字节每通道重复 19 次；256 字节至少要 520×520 才装得下（4220 个编码比特），在 640×480 上只重复 1.1 次，抗攻击能力很弱。`veilmark inspect --size WxH` 可查任意尺寸。

### 整页水印：给整个页面做水印

把一张瓦片平铺在视口上，页面就带上了水印。瓦片只有 1–2 个灰阶深，并且是*乘*进像素里的，所以在平坦浅色底上很难看出来；截图被裁切、缩小、JPEG 压缩之后，ID 仍然读得回来：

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

瓦片装的是**最多 4 字节的 ID**（`packScreenId`：1–8 位十进制数字，每字节两位）；文本请用图片水印。它只在平坦浅色底上承载信号；能扛什么见 `docs/robustness.md`。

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

**未命中不是错误**。知道缩放比例时传 `tilePx: 256 × scale`（1.5× 为 384，2× 为 512）可跳过搜索。该调用是同步的，wasm 内部无法中断：请放到 Worker 里，取消 = 终止 Worker。周期未知且截图被**缩放**过、或任何未命中，都会跑全量搜索（约 400 次折叠），实测 Chrome 下需要十几到二十几秒（15–27 s）；原生设备像素比命中时接近已知周期的快路径。数字与体积代价见 `docs/adr/0005-screen-reader-in-wasm.md`。

## 提取与取证（CLI）

```console
$ veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
id-0000001|id-000000000
class=S32 bytes=23 ber=0.0000 confidence=0.825 crc=true
```

退出码 `3` 表示 *未检测到*（种子错、图没水印、或水印已毁）。`confidence` 应写进取证记录。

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

`veilmark screen-tile` 生成瓦片 PNG 文件。`veilmark attack` 把攻击链和提取合为一步；`veilmark robustness` 跑完整攻击矩阵，`--compare-plain` 可对照无抖动的格点。

## 能扛什么

在 640×480 文档页测试图、18 字节载荷、standard 强度下的实测（由 `veilmark robustness -i original.png --payload "…" --compare-plain` 生成，下表为一次抓取）：

| 攻击 | 有抖动（VeilMark） | 无抖动（原版格点） |
|---|---|---|
| 无攻击 | ok (0.82) | ok (0.84) |
| JPEG q = 90 / 75 / 60 / 50 / 40 | ok | ok |
| JPEG q = 30、20 | **未检测到** | **未检测到** |
| 缩放 ×0.8 / ×0.6 / ×0.5，不还原 | **未检测到** | **未检测到** |
| 亮度 ×0.9 / ×0.7 | ok | ok |
| 亮度 ×1.1（高光削顶） | **未检测到** | **未检测到** |
| 椒盐 1% | ok (0.75) | ok (0.76) |
| 遮挡 3 块 × 15% | ok (0.77) | ok (0.78) |
| 旋转 45° 再转回 | ok (0.50) | ok (0.55) |
| 裁掉 10% 边框后补回 | ok (0.53) | ok (0.56) |
| 只裁上下 / 只裁左右 10% 后补回 | ok (0.67) / ok (0.66) | ok (0.68) / ok (0.68) |
| 裁 10% + 缩放 ×0.80 → `recover`（ncc 0.99） | ok (0.38) | – |
| 裁 10% + 缩放 ×1.25 → `recover`（ncc 0.99） | ok (0.45) | – |

`ok (c)` = 载荷恢复，`c` 为置信度。真正能看出差别的是 JPEG 扫描（`veilmark sweep`）：同一张图、同一 18 字节载荷，解码前的编码比特误码率——

| JPEG q | 20 | 24 | 28 | 30 | 32 | 34 | 36 | 38 | 40 | 42 | 44 | 46+ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 有抖动 | 58% | 29% | 19% | 16% | **6.6% ✓** | 0.3% ✓ | 2.8% ✓ | 1.3% ✓ | 0.0% ✓ | 0.0% ✓ | 0.0% ✓ | 0.0% ✓ |
| 无抖动 | 36% | 35% | 13% | 21% | **22.0% ✗** | 1.6% ✓ | **23.6% ✗** | 0.5% ✓ | 0.0% ✓ | **13.8% ✓** | 1.3% ✓ | 0.0% ✓ |

有抖动的曲线在 q ≥ 32 时没有任何尖峰超过 6.6%，因此这些质量全部解出，而 q ≤ 30 全部失败。原版格点在 q = 32 和 q = 36 尖峰到约 22%（q = 42 约 14%），相邻质量却只有 1% 左右——这就是死区。尖峰是否致命取决于软判决的纠正预算：这里它能纠 13.8%，但纠不了 22–24%。

各强度的质量下限（`veilmark sweep --strength …`）：standard q ≥ 32（8 字节载荷 q ≥ 28），strong q ≥ 24，1920×1080 配 16 字节载荷从 q = 24 起就能解。**light 在 18 字节下没有干净的下限**（q = 38 ✓，q = 39–40 以 8.5–10.1% 失败，q ≥ 41 ✓）：请用 standard，或把 light 载荷控制在 8 字节以内。

要诚实说清的边界：**不靠原图**则不保证缩放/裁剪/旋转后可读；JPEG ≤ 15、翻拍屏幕不保证；客户端被改则无从防御。盲水印是泄露溯源，不是访问控制——见 `docs/security-model.md`。

整页水印有自己的实测包络（`docs/robustness.md` 的 *Screen watermark* 一节）：整页截图在 1×、1.5×、2× 屏上从 PNG 到 JPEG q50 全部读回，缩到 1080 宽、压到 q70 也行；单独截取一块 420×128 的平坦区域（约 0.7 块瓦片）在 q75 也能读回。读不回的是：缩小后再压到 q60，以及 1× 屏上压到 q65 的区域截图。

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

`parallel` feature（CLI 默认开）用原生线程并行处理块；wasm 构建为单线程。

## 文档

| 文档 | 解决什么 |
|---|---|
| **[docs/zh/user/README.md](docs/zh/user/README.md)** | **从这里开始使用**——五分钟上手、接入、取证、能力边界与常见问题（不含内部资料） |
| [docs/zh/integration.md](docs/zh/integration.md) | **前端接入**——ESM/CJS/IIFE/Worker、React/Vue 写法、CORS/CSP、错误码、性能 |
| [docs/zh/usage.md](docs/zh/usage.md) | **使用**——全部参数、容量表、文本与位图水印、完整 CLI 参考、排错 |
| [docs/zh/development.md](docs/zh/development.md) | **开发**——模块地图、不变量、测试分层、如何改格式、CI、发布清单 |
| [docs/format.md](docs/format.md) | 规范级格式说明（可据此写独立解码器） |
| [docs/robustness.md](docs/robustness.md) | 实测鲁棒包络与边界 |
| [docs/security-model.md](docs/security-model.md) | 防什么、不防什么 |
| [docs/adr/](docs/adr/) | 格式为什么是这样 |
| [GLOSSARY.md](GLOSSARY.md) | 术语表 |

### 文本水印与位图水印

载荷是 1–256 **字节**：UTF-8 字符串（文本水印）或任意字节。信封里带长度与 CRC，提取**不需要** `wm_shape`/`wm_size`，只要种子与强度。**图像水印**用 1 位位图打包（`packBitmap`/`unpackBitmap`，最多 2048 像素——640×480 上是 45×45 的 logo；原版 128×128 放不下）。建议 16×16–24×24，重复次数足够才稳。详见 [docs/zh/usage.md](docs/zh/usage.md)。

## 许可证

MIT。算法源自 `blind_watermark`（MIT，© 2019 郭飞），见 `NOTICE`。
