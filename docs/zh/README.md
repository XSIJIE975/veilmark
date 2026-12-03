# VeilMark 中文指南

本目录是中文辅助文档；规范以英文版为准（`docs/format.md`、`docs/security-model.md`、`docs/robustness.md`）。

## 1. 它是什么、不是什么

VeilMark 把 1–256 字节的不透明标识嵌进图像低频结构，提取时**只需带水印的图 + 两个种子**。
它是**泄露溯源**工具（事后回答"这张泄露图是哪个副本"），不是加密、不是 DRM、不是访问控制；
也不阻止任何人查看、复制、转发图片。

它相对 Python 原版 `blind_watermark` 的三处增强：

| 增强 | 解决的问题 |
|---|---|
| 逐块秘密抖动 | 原版在 JPEG q=30 时 40% 比特翻转、q=25 反而恢复的"死区" |
| CRC + 卷积码载荷 | 原版 1 bit 错即毁整串；无水印图会返回乱码 |
| 模板匹配还原 | 裁剪/缩放后块网格错位（需原图） |

## 2. 前端接入（只嵌入）

三种形态任选，详见 `web/README.md`：

```ts
// ① 打包器（Vite/webpack/Vue/React）
import { init, createVeilMark, embedBlob } from 'veilmark';
await init();
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
const marked: Blob = await embedBlob(file, wm, 'user-10086|session-7f3a');

// ② 传统 <script>（单文件、内联 wasm）——classic script 不支持顶层 await，
//    要包在 async 函数里
<script src="veilmark/dist/veilmark.iife.js"></script>
<script>
  (async () => {
    await VeilMark.init();                       // IIFE 构建已内联 wasm
    const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
    const imageData = await VeilMark.embedImage(imgEl, wm, 'user-10086');
  })();
</script>

// ③ Worker（≥1080p 建议）
import { createWorker, embedInWorker } from 'veilmark';
const rgba = await embedInWorker(createWorker(), data, w, h, 'user-10086', [1234, 5678]);
```

注意事项：

- **跨域图片**必须 `crossorigin="anonymous"` 且服务端给 CORS 头，否则 canvas 被污染、读不到像素。
- **CSP** 需放行 `'wasm-unsafe-eval'`（或 `'unsafe-eval'`，不推荐）。
- **导出格式**：带水印图若以 JPEG ≤ 30 导出，水印在应用内就已经受损。要可溯源的导出用 PNG / WebP 无损，或 JPEG ≥ 75。
- **载荷**用不透明 ID（如 `user-10086|session-7f3a`），不要放姓名、手机号、token。
- **容量**：越短越稳。`veilmark inspect --size WxH` 查每种尺寸能放多少字节。

## 3. 取证提取（CLI）

```console
# 普通提取
veilmark extract -i leaked.png --block-seed 1234 --payload-seed 5678
# 退出码 3 = 未检测到（种子错 / 无水印 / 已毁）

# 被裁剪/缩放过：拿原图做模板还原
veilmark recover --original original.png -i leaked.png -o restored.png
veilmark extract -i restored.png --block-seed 1234 --payload-seed 5678

# 一键：攻击链 + 提取
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.8 --block-seed 1234 --payload-seed 5678
veilmark attack -i marked.png -a crop:0.3 -a resize:0.7 --original original.png --block-seed 1234 --payload-seed 5678

# 完整攻击矩阵（可对照无抖动格点）
veilmark robustness -i original.png --compare-plain --block-seed 1234 --payload-seed 5678
```

取证记录应包含：载荷、`confidence`、`ber`、用的种子与强度、原图与泄露图的哈希。

## 4. 能扛什么、不能扛什么

| 攻击 | 不靠原图 | 靠原图还原后 |
|---|---|---|
| PNG 往返 / JPEG ≥ 32 / 亮度 0.7–0.9 / 椒盐 1% / 遮挡 ≤15%×3 / 旋转后回正 / 已知参数裁剪补回 | ✅ | — |
| JPEG ≤ 30 | ❌（单调、可预期；见 `veilmark sweep`） | — |
| 亮度 ×1.1（高光削顶） | ❌ | — |
| 裁 10% + 缩放 0.5–2× | ❌ 网格错位 | ✅ 位置估计 ≤1 px（保留面积需 ≥ 60%） |
| 未知角度旋转、翻拍屏幕 | ❌ | ❌ |

用 `veilmark robustness` 在**你的**图上实测，不要照搬别人的数字。

## 5. 安全模型要点

- 前端 wasm 是**白盒**：种子在 JS 里，任何人都能读。种子按租户/批次轮换，映射放服务端。
- 载荷是不透明 ID，泄露的水印本身不泄露任何信息。
- 提取结果是**显式判定**：CRC 不过就是 `E_NOT_DETECTED`，不会编造答案。
- 原图是还原裁剪/缩放的必要条件，也是敏感物：与带水印副本同等权限保管。
- 可见覆盖层（"机密 — 张三"）+ 盲水印组合：前者威慑随手截图，后者在覆盖层被裁掉后仍然存在。
- 隐形追踪水印在部分辖区需告知用户，接入前确认合规。

## 6. 格式速览（细节见 `docs/format.md`）

```
YUV → Haar DWT(LL) → 4×4 DCT → 块内置乱(种子) → SVD
  → 抖动 QIM：s' ∈ {base−d, base, base+d} 中最近且不越界者，base = δ + d·(⌊(s−δ)/d⌋ + ¼ + ½·bit)
  → 逆变换 → YUV → RGB
载荷：magic(0x564D) | ver=1 | len | payload | CRC-16 → 码率 ½ 卷积码(K=7) → 种子置换 → 每块 1 个编码比特（三通道重复）
提取：逐块软值 (0.75·m(s0)+0.25·m(s1)) → 重复平均 → 反置换 → 软判决 Viterbi → 信封+CRC 校验
```

两个种子都不是密码；强度 `d1/d2` 不是秘密，但嵌入端与提取端必须一致。

## 7. 构建

```console
cargo test --workspace --release
cargo test -p veilmark-wasm --target wasm32-unknown-unknown   # 需与本机 wasm-bindgen crate 版本一致的 test-runner
wasm-pack build crates/veilmark-wasm --release --target web --out-dir ../../web/pkg
cd web && npm install && npm run build && npm test
cargo run --release -p veilmark-cli -- gen -o t.png
```
