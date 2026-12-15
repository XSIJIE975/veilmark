# VeilMark 中文指南

本目录是中文辅助文档；规范以英文版为准（`docs/format.md`、`docs/security-model.md`、`docs/robustness.md`）。

## 1. 它是什么、不是什么

VeilMark 把 1–256 字节的不透明标识嵌进图像低频结构，提取时**只需带水印的图 + 两个种子**。
它是**泄露溯源**工具，不是加密、不是 DRM、不是访问控制；
也不阻止任何人查看、复制、转发图片。

它相对 Python 原版 `blind_watermark` 的三处增强：

| 增强 | 解决的问题 |
|---|---|
| 逐块秘密抖动 | 原版格点在 JPEG q32、q36 丢约 22% 比特、相邻质量仅约 1% 的"死区" |
| CRC + 卷积码载荷 | 原版 1 bit 错即毁整串；无水印图会返回乱码 |
| 模板匹配还原 | 裁剪/缩放后块网格错位（需原图） |

## 2. 前端接入（嵌入为主）

三种形态任选，详见 `web/README.md`：

① 打包器（Vite / webpack / Vue / React）：

```ts
import { init, createVeilMark, embedBlob } from 'veilmark';

await init();
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
const marked: Blob = await embedBlob(file, wm, 'id-0000001|id-000000000');
```

② 传统 `<script>`（单文件、内联 wasm）——classic script 不支持顶层 await，要包在 async 函数里：

```html
<script src="veilmark/dist/veilmark.iife.js"></script>
<script>
  (async () => {
    await VeilMark.init();                       // IIFE 构建已内联 wasm
    const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
    const imageData = await VeilMark.embedImage(imgEl, wm, 'id-0000001');
  })();
</script>
```

③ Worker（≥1080p 建议）：

```ts
import { createWorker, embedInWorker } from 'veilmark';

const rgba = await embedInWorker(createWorker(), data, w, h, 'id-0000001', [1234, 5678]);
```

注意事项：

- **跨域图片**必须 `crossorigin="anonymous"` 且服务端给 CORS 头，否则 canvas 被污染、读不到像素。
- **CSP** 需放行 `'wasm-unsafe-eval'`（或 `'unsafe-eval'`，不推荐）。
- **导出格式**：带水印图若以 JPEG ≤ 32 导出，水印在应用内就已经受损。要可溯源的导出用 PNG / WebP 无损，或 JPEG ≥ 75。
- **载荷**用不透明 ID，不要放个人信息。
- **容量**：越短越稳。`veilmark inspect --size WxH` 查每种尺寸能放多少字节。
- **页面截图**也可以在浏览器里读：`screenProbeBlob` / `screenProbeRgba`（与 CLI 同一个读取器；未命中返回 `detected = false` 与诊断，不抛错）。同步调用，建议放 Worker；周期未知且截图被缩放时可能耗时几十秒。见 `docs/adr/0005-screen-reader-in-wasm.md`。

## 3. 读取（CLI）

```console
# 普通提取
veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
# 退出码 3 = 未检测到（种子错 / 无水印 / 已毁）

# 被裁剪/缩放过：拿原图做模板还原
veilmark recover --original original.png -i copy.png -o restored.png
veilmark extract -i restored.png --block-seed 1234 --payload-seed 5678

# 一键：攻击链 + 提取
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.8 --block-seed 1234 --payload-seed 5678
veilmark attack -i marked.png -a crop:0.3 -a resize:0.7 --original original.png --block-seed 1234 --payload-seed 5678

# 完整攻击矩阵（可对照无抖动格点）
veilmark robustness -i original.png --compare-plain --block-seed 1234 --payload-seed 5678

# 整页水印：读页面截图（自己找瓦片的裁切起点和缩放，不需要原图）
veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678
```

读取记录应包含：载荷、`confidence`、`ber`、用的种子与强度、原图与待读图片的哈希；截图再加
`screen-extract` 打印的 `tile_px`、`origin` 与 `pilot_z`。

## 4. 能扛什么、不能扛什么

| 攻击 | 不靠原图 | 靠原图还原后 |
|---|---|---|
| PNG 往返 / JPEG ≥ 33 / 亮度 0.7–0.9 / 灰度转换（BT.601） / 椒盐 1% / 遮挡 ≤15%×3 / 旋转后回正 / 已知参数裁剪补回 | ✅ | — |
| JPEG ≤ 32 | ❌（单调、可预期；见 `veilmark sweep`） | — |
| 亮度 ×1.1（高光削顶） | ❌ | — |
| 裁 10% + 缩放 0.5–2× | ❌ 网格错位 | ✅ 位置估计 ≤1 px（保留面积需 ≥ 60%） |
| 未知角度旋转、翻拍屏幕 | ❌ | ❌ |

用 `veilmark robustness` 在**你的**图上实测，不要照搬别人的数字。

整页水印（截图）是另一套包络，2026-12-04 在 Chrome 里对一个 1796×1112 页面的实测：

| 截图 | 能否读回 |
|---|---|
| 整页，PNG 或 JPEG 压到 q50 | 1×、1.5×、2× 屏都能 |
| 整页缩到 1080–1280 宽，JPEG 压到 q70 | 能 |
| 整页缩到 1280 宽 + q60 | 1×、2× 能，1.5× **不能** |
| 整页缩到 1080 宽 + q60 | **不能** |
| 600×600 CSS 像素以上的区域截图，q75 | 1×、1.5×、2× 屏都能 |
| 900×750 的区域截图，q70 / q65 | 1.5×、2× 屏能；1× 屏 16 个裁切偏移里 15 个 / 9 个能（看裁切落在 JPEG 8 像素网格的哪个相位） |
| 约 1 块瓦片的区域截图（300×240），q75 | 1× 屏约 3/4；1.5×、2× 屏基本都能 |
| 单独截取一块 420×128 的平坦区域（约 0.7 块瓦片），PNG / q75 | 三档屏都能；q70 及以下只有 2× 屏能 |
| 没有平坦浅色底的页面 | **不能**——没有信号 |

细节与随机裁切的统计见 `docs/robustness.md`（*Screen watermark*）。

## 5. 安全模型要点

- 前端 wasm 是**白盒**：种子在 JS 里，任何人都能读。换种子时记下用过哪一对，对应关系放服务端。
- 载荷是不透明 ID，水印本身不透露任何信息。
- 提取结果是**显式判定**：CRC 不过就是 `E_NOT_DETECTED`，不会编造答案。
- 原图是还原裁剪/缩放的必要条件，也是敏感物：与带水印副本同等权限保管。
- 可见覆盖层可以和盲水印一起用：覆盖层一眼就能看到；覆盖层被裁掉后，盲水印仍然存在。
- 隐形追踪水印在部分辖区需告知用户，接入前确认合规。

## 6. 格式速览（细节见 `docs/format.md`）

```
YUV → Haar DWT(LL) → 4×4 DCT → 块内置乱(种子) → SVD
  → 抖动 QIM：s' ∈ {base−d, base, base+d} 中最近且不越界者，base = δ + d·(⌊(s−δ)/d⌋ + ¼ + ½·bit)
  → 逆变换 → YUV → RGB
载荷：magic(0x564D) | ver=1 | len | payload | CRC-16 → 码率 ½ 卷积码(K=7) → 种子置换 → 每块 1 个编码比特（三通道重复）
提取：逐块软值 (0.75·m(s0)+0.25·m(s1)) → 重复平均 → 反置换 → 软判决 Viterbi → 信封+CRC 校验
```

整页水印（`docs/format.md` 第二部分）不走 DCT/SVD：256×256 的瓦片切成 32×32 个 8 像素小块，
每块比底色暗 0 或 1 级；256 块导频带密钥派生的图案，768 块数据载 124 个编码比特；信封是
`magic(0x56) | 4 字节 ID | CRC-16`（56 比特），用同一个卷积码。读取时把截图按瓦片周期折叠、
与导频做互相关找出裁切起点和缩放，再软解。

两个种子都不是密码；强度 `d1/d2` 不是密钥：两端最好一致，用别的设置也可能解出，只是置信度更低。

## 7. 构建

```console
cargo test --workspace --release
cargo test -p veilmark-wasm --target wasm32-unknown-unknown   # 需与本机 wasm-bindgen crate 版本一致的 test-runner
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
cd web && npm install && npm run build && npm test
cargo run --release -p veilmark-cli -- gen -o t.png
```
