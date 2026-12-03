# 前端接入文档

VeilMark 可接进任何 Web 技术栈：打包器用 ESM，Node 用 CJS，传统页面用单文件 IIFE。不需要任何服务端配置，wasm 加载后不再有网络请求。

## 选构建产物

| 构建 | 文件 | 适用 | wasm 加载方式 |
|---|---|---|---|
| ESM | `dist/index.mjs` | Vite、webpack、Rollup、esbuild、Nuxt、SvelteKit | `fetch` 同目录 `.wasm`（打包器会当资源输出）或 `init({ wasmUrl })` |
| CJS | `dist/index.cjs` | Node（SSR、图片管线、测试） | `fs.readFileSync` + `initSync` |
| IIFE | `dist/veilmark.iife.js` | `<script>` 标签、jQuery 时代页面、`file://`、CDN | **内联 base64**，零请求 |
| Worker | `dist/worker.mjs` | 主线程之外嵌入 | URL 形态用 `fetch`；Blob 形态内联 |

体积（gzip）：wasm 56.8 KB · `index.mjs` 8.4 KB · worker 4.0 KB · IIFE（含内联 wasm）80.0 KB。

## 四步接入

```ts
import { init, createVeilMark, embedBlob } from 'veilmark';

await init();                                                   // 1. 一次
const wm = createVeilMark({ blockSeed: 1234, payloadSeed: 5678 }); // 2. 引擎
const marked = await embedBlob(file, wm, 'user-10086|s-7f3a');   // 3. 嵌入
// 4. 载荷 ↔ 用户的映射保存在服务端
```

`init()` 幂等，并发调用共享同一个 promise，失败可重试。IIFE 在加载时自动完成初始化。

## 参数

| 名称 | 必填 | 说明 |
|---|---|---|
| `blockSeed`、`payloadSeed` | 是 | `[0, 2³²−1]` 的整数。按租户/发布批次轮换，映射存服务端。**不是密钥**（见 `docs/security-model.md`） |
| `strength` | 否 | `'light'`、`'standard'`（默认）、`'strong'`，或 `{d1, d2}`。越大越抗压、越可见；两端必须一致 |
| payload | 是 | 字符串（UTF-8，≤256 **字节**）或 `Uint8Array`；图像水印传 `packBitmap(...)` 的结果 |

`maxPayloadLen(w,h)` 给该图的字节预算；`minImageSize(bytes)` 给最小图尺寸。

## 常用写法

### `<input type="file">` → 带水印下载

```ts
const file = input.files?.[0];
if (!file) return;
const marked = await embedBlob(file, wm, payload, { type: 'image/png' });
const url = URL.createObjectURL(marked);
link.href = url;
link.download = 'watermarked.png';
```

### 预览 `<img>`

```ts
const imageData = await embedImage(imgElement, wm, payload);
// 画到 canvas 或新建 ImageData 预览
```

### Canvas / 图表 / 报表导出（就地）

```ts
embedCanvas(canvas, wm, payload);      // 读像素 → 嵌入 → 写回
const blob = await new Promise<Blob>((r) => canvas.toBlob((b) => r(b!), 'image/png'));
```

### 远程图片（注意 CORS）

```ts
const marked = await embedUrl(imageUrl, wm, payload);   // fetch(url, { mode: 'cors' })
```

服务端必须给 `Access-Control-Allow-Origin`，否则 canvas 被污染、读不到像素。`<img>` 走 `embedImage` 时要加 `crossorigin="anonymous"`。

### Worker（≥1080p 建议）

```ts
import { createWorker, embedInWorker, extractInWorker, imageDataToRgba } from 'veilmark';

const worker = createWorker();                    // URL 形态；不支持时自动回退 Blob
const rgba = await embedInWorker(worker, imageDataToRgba(imageData), imageData.width, imageData.height,
                                 payload, [1234, 5678], 'standard');
// 默认 transfer：调用方的 imageData.data 会被 detach；需要保留传 { transfer: false }

const result = await extractInWorker(worker, rgba, w, h, [1234, 5678], 'standard');
worker.terminate();
```

打包器无法解析 `new URL('./worker', import.meta.url)` 时，用 `createWorker({ inline: true })`（内联源码的 Blob 形态）。注意：CJS/IIFE 构建里没有 `import.meta.url`，默认 wasm 地址取不到，此时 inline worker **必须**显式传 `wasmUrl`。

### React

```tsx
import { useEffect, useRef, useState } from 'react';
import { init, createVeilMark, embedBlob, getErrorCode } from 'veilmark';

export function useVeilMark(blockSeed: number, payloadSeed: number) {
  const engine = useRef<ReturnType<typeof createVeilMark>>();
  const [ready, setReady] = useState(false);
  useEffect(() => {
    let alive = true;
    init().then(() => {
      engine.current = createVeilMark({ blockSeed, payloadSeed });
      if (alive) setReady(true);
    });
    return () => { alive = false; };
  }, [blockSeed, payloadSeed]);

  const embed = async (file: File, payload: string) => {
    if (!engine.current) throw new Error('E_NOT_READY: veilmark is still initialising');
    try { return await embedBlob(file, engine.current, payload); }
    catch (err) { throw new Error(`embed failed (${getErrorCode(err) ?? 'unknown'})`, { cause: err }); }
  };
  return { ready, embed };
}
```

### Vue 3

```ts
// composables/useVeilMark.ts
import { ref, shallowRef } from 'vue';
import { init, createVeilMark, embedBlob } from 'veilmark';

export function useVeilMark(blockSeed: number, payloadSeed: number) {
  const ready = ref(false);
  const engine = shallowRef<ReturnType<typeof createVeilMark>>();
  const start = init().then(() => {
    engine.value = createVeilMark({ blockSeed, payloadSeed });
    ready.value = true;
  });
  const embed = async (file: File, payload: string) => {
    await start;
    return embedBlob(file, engine.value!, payload);
  };
  return { ready, embed };
}
```

`await init()` 放在一处即可（模块顶层或 Provider）；它是幂等的，多个组件重复调用也无害。

### 普通 HTML（无构建）

```html
<script src="./veilmark.iife.js"></script>
<img id="photo" src="./photo.png">
<script>
  document.getElementById('photo').addEventListener('load', async (e) => {
    const wm = VeilMark.createVeilMark({ blockSeed: 1234, payloadSeed: 5678 });
    const imageData = await VeilMark.embedImage(e.target, wm, 'user-10086');
    document.querySelector('canvas').getContext('2d').putImageData(imageData, 0, 0);
  });
</script>
```

IIFE 只需要 `atob` 与 WebAssembly；因为不发起请求，`file://` 也能用。

## 嵌到哪里

| 场景 | 调用 | 成本 |
|---|---|---|
| 单张图片/导出物 | `embedImage` / `embedCanvas` / `embedBlob` | 一次全图处理（1080p 约 150 ms） |
| 页面所有图片（"全局水印"策略） | 在你自己的数据层拦截（设置 `<img src>` 之前嵌入） | 随面积线性增长，批量放 Worker |
| 整页栅格化（覆盖正文） | 先用 html2canvas/snapdom 栅格化，再 `embedCanvas` | 失去文本选择、SEO、可访问性 |

优先在**导出/预览时**嵌入，而不是替换实时 DOM。

## 错误处理

所有失败都是 `Error`，message 以稳定码开头，`getErrorCode(err)` 可取出。

| 错误码 | 含义 | 处理 |
|---|---|---|
| `E_NOT_DETECTED` | 无有效水印（干净图、种子/强度不对、已毁） | 校验界面显示"未找到水印"，不是异常 |
| `E_IMAGE_TOO_SMALL` | 图小于最小类别 | 换更大的图，或视为"无需保护" |
| `E_PAYLOAD` | 空、超出该图容量、位图非法 | 缩短载荷 / 换更小的位图 |
| `E_STRENGTH` | `d1/d2` 非法 | 用预设 |
| `E_BUFFER_LENGTH` / `E_EMPTY_IMAGE` / `E_IMAGE_TOO_LARGE` | 调用参数错误 | 修调用点 |
| 其他 | 缺陷 | 带浏览器版本与图片尺寸反馈 |

## 浏览器约束

- **同源 / CORS**：读像素需要 `crossorigin="anonymous"` + 服务端 CORS 头。
- **CSP**：`script-src` 需允许 `'wasm-unsafe-eval'`；内联 IIFE 另需 `'unsafe-inline'`。
- **Alpha** 原样保留（水印在 RGB，alpha 透传）。
- **EXIF 方向**由 `createImageBitmap` 应用，嵌入的就是用户看到的像素。
- **内存**：1080p RGBA 8.3 MB；in-place API 只保留一份缓冲；wasm32 上限 4 GB，`MAX_PIXELS` 为 2²⁶。
- **Safari**：当前版本支持 WebAssembly/OffscreenCanvas；IIFE 路径（内联 wasm、不用 Worker）兼容面最广。

## 验证水印

浏览器内（QA 用）：

```ts
const result = await extractBlob(marked, wm);
if (result.confidence < 0.3) console.warn('weak watermark', result.ber);
console.log(result.payloadHex, result.text);
```

离线权威方式：保存文件后
`veilmark extract -i marked.png --block-seed … --payload-seed …`（几何攻击先用 `veilmark recover` 还原，或 `veilmark attack --original` 一步完成）。浏览器与 CLI 读同一格式；CLI 额外提供还原与鲁棒矩阵。

## 与原版 Python 的差异

| | `blind_watermark`（Python） | VeilMark |
|---|---|---|
| 嵌入位置 | 服务端/桌面 | **浏览器**（wasm）或 CLI |
| 密钥 | `password_img` / `password_wm` | `blockSeed` / `payloadSeed` |
| 文本水印 | `mode='str'`，提取需要 `wm_shape` | payload 字符串；长度在信封里，无需记住 |
| 图像水印 | `mode='img'`，如 128×128=16384 位 | 打包位图，**≤2048 位**（`packBitmap`） |
| 完整性 | 无，1 bit 错即乱码 | CRC + 卷积码；失败报"未检测到" |
| 压缩死区 | 有 | 逐块抖动消除 |
| 格式互通 | — | **不互通**：VeilMark 的图需用 VeilMark 读 |

要读 Python 库生成的存量图，请继续用 Python；VeilMark 是新的、带版本的格式。
