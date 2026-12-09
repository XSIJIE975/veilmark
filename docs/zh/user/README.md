# VeilMark 用户指南（中文速览）

VeilMark 把一段短标识隐写进图片，之后即使图片被保存、重新压缩、裁剪或缩放，
仍有机会读回来。它跑在浏览器里（WebAssembly，无需服务端），另带一个用来读回水印的 CLI。

**适合**：给图片打一个不透明 id，事后再读回来（泄露溯源）。
**不适合**：访问控制、DRM、或作为所有权证明。种子在前端包里，
任何人都能读到。

完整英文文档：[README](../../user/README.md) · [接入](../../user/embedding.md) · [读取](../../user/verification.md) · [能力边界](../../user/limits.md)

## 五分钟上手

### 打包器（Vite / webpack / Vue / React）

```console
npm install veilmark
```

```ts
import { init, createVeilMark, embedBlob, extractBlob } from 'veilmark';

await init();                                                    // 一次
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });

const marked = await embedBlob(file, wm, 'id-0000001|id-0001');   // PNG Blob
const result = await extractBlob(marked, wm);
console.log(result.text, result.confidence);                      // 0.82
```

### 传统 `<script>`（无需构建）

```html
<script src="veilmark.iife.js"></script>
<script>
  (async () => {                       // classic script 不支持顶层 await
    await VeilMark.init();             // wasm 已内联
    const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
    const out = await VeilMark.embedBlob(file, wm, 'id-0000001');
  })();
</script>
```

IIFE 构建不发起任何请求，`file://` 也能用。

### 命令行

```console
veilmark embed   -i original.png -o marked.png \
  --payload "id-0000001|id-0001" --block-seed 1234 --payload-seed 5678
veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678
```

要给页面的**截图**（而不是文件）带上标记时，页面改为平铺一张很难看出来的瓦片（`screenTileBlob`），
命令换成 `veilmark screen-extract -i screenshot.jpg …`。

## 三条规则

1. **记住 `blockSeed` 与 `payloadSeed`。** 提取时这对值必须完全一致，否则报“未检测”。
   换种子时记下用过哪一对，对应关系存服务端。
2. **载荷越短越稳。** 8–32 字节很从容；256 字节是硬上限，抗攻击能力很弱。
   放 id，不要放整句话。
3. **能导出 PNG 就导出 PNG。** JPEG 质量 20 会毁掉水印；≥ 32 通常能扛。

## 常见问题

**能放多少字节？** `maxPayloadLen(w, h)` 给该图的字节预算，`minImageSize(bytes)`
给最小图尺寸；`veilmark inspect --size WxH` 打印完整容量表。640×480 上 8 字节每通道
重复 19 次，256 字节只重复约 1.1 次。

**肉眼看得出来吗？** 平均像素改动约 1.5/255（PSNR ≈40 dB）。大片纯白区域上可能看到
很淡的 8 像素网格；加纹理或用 `light` 强度。

**能去掉吗？** 能：裁剪再缩放，或直接涂抹掉水印区域。这是**泄露溯源**，
不是防复制。

**种子是密钥吗？** 不是。它们在你的 JS 包里。种子和载荷都按公开信息对待。

**干净图会误报吗？** 不会。载荷带校验和，解码器验证通过才算检测到；干净图得到
`E_NOT_DETECTED`（CLI 退出码 3）。

**支持图像水印吗？** 支持 1 位位图（logo），最多 2048 像素，用 `packBitmap`。
原版 Python 允许更大的 logo，代价见 [limits.md](../../user/limits.md)。

**能离线用吗？** 能。wasm 加载后不再有网络请求。

**能给整个页面打水印吗？** 能，这叫*整页水印*。页面在视口上平铺一张 256×256 的瓦片——只有
1–2 个灰阶深，在平坦浅色底上很难看出来——截图被裁切、缩小、JPEG 压缩之后，`veilmark
screen-extract` 仍能读回 4 字节 ID。ID 用 `packScreenId` 打包（1–8 位十进制数字）。它只在
页面平坦够亮的地方承载信号。接入写法见
[integration.md](../integration.md#整页水印-screen-watermark)，能扛什么见
[limits.md](../../user/limits.md#screenshots-the-screen-watermark)。0.3.0 起浏览器里也能读：
`screenProbeBlob` 用的是与 CLI 相同的读取器，未命中返回 `detected = false` 而不抛错；调用是同步的，
大截图请放进 Worker。

## 错误码

| 错误码 | 含义 | 处理 |
|---|---|---|
| `E_NOT_DETECTED` | 没有有效水印 | 校验界面显示“未找到”，不是异常 |
| `E_IMAGE_TOO_SMALL` | 图小于最小载荷 | 换更大的图，或跳过 |
| `E_IMAGE_TOO_LARGE` | 超过 2²⁶ 像素 | 先降采样 |
| `E_PAYLOAD` | 空、超出容量、位图非法；整页瓦片超过 4 字节 | 缩短载荷 / `packScreenId` |
| `E_STRENGTH` | 强度非法，或嵌入时步长低于 8/4 | 用预设 |
| `E_BUFFER_LENGTH` / `E_EMPTY_IMAGE` | 缓冲长度/尺寸错误 | 修调用点 |

参数校验失败（如种子不是整数）抛 `RangeError`，message 以 `veilmark:` 开头。
