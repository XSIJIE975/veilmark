# 使用文档

两侧：**嵌入**（浏览器，wasm）与**读取**（CLI，取证）。Rust API 两边都能驱动。

## 参数

嵌入端需要的一切；读回时必须给同一组值。

| 参数 | 类型 | 默认 | 含义 |
|---|---|---|---|
| `blockSeed` / `block_seed` | u32，`[0, 2³²−1]` 整数 | 必填 | 派生每个 4×4 块的 16 系数置换与两个抖动偏移 |
| `payloadSeed` / `payload_seed` | 同上 | 必填 | 派生编码比特在整图上的散布置换 |
| `strength` | `'light' \| 'standard' \| 'strong' \| {d1, d2}` | `standard` | QIM 格点步长。越大越鲁棒、越可见。**不是密钥**，但两端必须一致。预设：light 28/16（41.9 dB）、standard 36/20（40.1 dB，JPEG ≥ 32）、strong 48/28（37.3 dB，≥ 24）；自定义需 `d1 ≥ 8`、`4 ≤ d2 ≤ d1` |
| `payload` | `string`（UTF-8）或 `Uint8Array` | — | 1…256 **字节**。字符串按 UTF-8 编码，一个汉字 3 字节。位图水印见下 |
| `width`、`height` | 正整数 | — | 像素。缓冲必须是 RGBA（`w*h*4`）。上限 2²⁶ 像素，且图要装得下载荷类别 |
| `wasmUrl`（init） | URL / 字节 / Module | 同目录文件 | 特殊托管方式时才需要 |
| `type`、`quality`（embedBlob） | `'image/png' \| 'image/jpeg'`，0…1 | `image/png` | 输出编码。**优先 PNG**：JPEG ≤ 30 可能在导出时就把水印毁掉 |

种子**不是密码**：它们在前端包里，任何人都能读到（见 `docs/security-model.md`）。它们防随手篡改、隔离租户，不防有决心的攻击者。

### 容量与载荷长度

每个 4×4 块每通道承载 1 个编码比特；载荷还有信封与码率½编码，所以一个 `n` 字节的类别要 `16·n + 124` 个编码比特（每字节 2 位，加上 56 位信封与 6 位尾比特）。嵌入端自动选最贴合的小类别：

| 类别 | 载荷字节 | 编码比特 | 最小图（约） |
|---|---|---|---|
| S8 | 8 | 252 | 128×128 |
| S16 | 16 | 380 | 160×152 |
| S32 | 32 | 636 | 208×200 |
| S64 | 64 | 1148 | 272×272 |
| S128 | 128 | 2172 | 376×376 |
| S256 | 256 | 4220 | 520×520 |

640×480 每通道 4800 块：8 字节载荷每通道重复 19 次，256 字节只重复约 1.1 次。**越短越稳。** `veilmark inspect --size WxH` 可查任意尺寸；`maxPayloadLen(w,h)` 给最大字节数。

## 文本水印

支持（最常见场景）。与原版不同，**提取时不需要 `wm_shape`/`wm_size`**：信封里存了长度和 CRC，只需种子与强度。

```ts
const marked = await embedBlob(file, wm, 'user-10086|session-7f3a');
const result = await extractBlob(marked, wm);
result.text;        // 'user-10086|session-7f3a'（string | undefined）
result.payload;     // 同样的字节
result.confidence;  // 0…1，写进取证记录
```

上限 1…256 **字节** UTF-8。更长的值请哈希或拆字段；不要嵌个人信息。

## 图像水印（位图载荷）

支持**最多 2048 像素**的 1 位位图（256 字节载荷），行主序、MSB 优先、`1` = 墨（深色）。原版 128×128（16384 位）**放不下**——上限小 8 倍，所以用小 logo 或其裁剪。

```ts
import { packBitmap, unpackBitmap, bitmapCapacity, bitmapFromImage } from 'veilmark';

const logo = await bitmapFromImage(logoImg);                  // 按亮度阈值转位图（深色 = 墨）
const packed = packBitmap(logo.width, logo.height, logo.bits); // ≤ 256 字节
const marked = await embedBlob(photo, wm, packed);

const got = await extractBlob(marked, wm);
const bits = unpackBitmap(got.payload, logo.width, logo.height); // 0/1
```

尺寸约束：`ceil(w·h/8) ≤ maxPayloadLen(image)`，`bitmapCapacity(w,h)` 给像素预算。640×480 上为 2048 像素（45×45）。建议 16×16–24×24：45×45 会用 S256 类别，几乎没有重复余量，抗攻击能力显著下降。`bitmapToImageData(bits,w,h)` 可预览（1 = 黑）。

## Rust API

```rust
use veilmark_core::{Keys, Strength, Watermarker, max_payload_len, min_image_for_payload};

let wm = Watermarker::new(Keys::new(1234, 5678), Strength::STANDARD)?;
wm.embed_rgba_in_place(&mut rgba, w, h, b"user-10086")?;   // alpha 原样保留
let report = wm.extract_rgba(&rgba, w, h)?;
println!("{} {} {} {}", report.class, report.ber_estimate, report.confidence, report.crc_ok);

let max = max_payload_len(w, h)?;                  // 该图最多能放多少字节
let (mw, mh) = min_image_for_payload(18)?;         // 18 字节所需的最小图
```

| 方法 | 说明 |
|---|---|
| `new(keys, strength)` | 校验步长 |
| `embed_rgba` / `embed_rgba_in_place` / `embed_rgb_in_place` | 嵌入；错误：`EmptyImage`、`ImageTooLarge`、`BufferLengthMismatch`、`PayloadInvalid`、`PayloadTooLarge`、`ImageTooSmall` |
| `extract_rgba` / `extract_rgb` | 返回 `ExtractReport` 或 `NotDetected { best_margin }` |
| `extract_best_effort_rgba` / `extract_best_effort_rgb` | 受损图：即使 CRC 不通过也返回信号最强的类别，`crc_ok = false`——只是线索，不是证据 |
| `block_soft_rgba` | 逐块软值（长度 = `capacity(w,h)`） |
| `coded_metrics_rgba/rgb` | 指定类别的逐编码比特软值（算 BER 用） |
| `with_dither(false)` | **仅测量用**，关掉抖动就是另一种格式 |
| `set_bands(n)`（feature `parallel`） | 测试钩子，生产留自动 |

`ExtractReport`：`payload`、`class`、`ber_estimate`（解码前编码误码率）、`confidence`（平均裕度，1.0 = 完好）、`crc_ok`、`text()`、`payload_hex()`。正常读取 `crc_ok` 恒为 true；best-effort 读干净图或已毁图时为 false，**不要把它的 payload 当成检测结论**。

## CLI 参考

### embed

```console
veilmark embed -i original.png -o marked.png --payload "user-10086|doc-908" \
  --block-seed 1234 --payload-seed 5678 [--strength standard] [--jpeg-quality 95]
```

`--payload` 为文本；任意字节用 `hex:` 前缀。输出格式跟随扩展名；带透明度必须 `.png`。

### extract

```console
veilmark extract -i leaked.png --block-seed 1234 --payload-seed 5678 [--hex] [--allow-miss] [--best-effort]
```

stdout 输出载荷，stderr 输出 `class=… bytes=… ber=… confidence=… crc=…`。退出码：`0` 检测到、`3` 未检测到（`--allow-miss` 时为 0）、`2` 用法/IO 错误（缓冲、尺寸问题不会伪装成"没水印"）。

`--best-effort`：即使 CRC 不通过也打印信号最强的类别，`crc=false` 并附警告。用于受损图排查；干净图同样会吐出字节，所以退出码仍是 `3`，**不能**把结果当作检测结论。

### attack

```console
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.8
veilmark attack -i marked.png -a croponly:0.1 -a resize:0.8 --original original.png --save restored.png
```

规格：`jpeg:<q>`、`resize:<s>`、`crop:<f>`（裁掉四周 f 并**补回原位**，等价"已知参数的截图还原"）、`cropv:<f>` / `croph:<f>`（只裁上下 / 左右并补回，即原版的纵向/横向裁剪）、`croponly:<f>`（只裁不补，`recover` 能还原的形态）、`cropshift:<k>`、`brightness:<r>`、`salt:<r>`、`occlude:<f>`、`rotate:<deg>`。带 `--original` 时先做几何还原；NCC < 0.50 会打印警告。

### recover

```console
veilmark recover --original original.png -i leaked.png -o restored.png [--scale 0.5,2]
```

输出 `x y w h scale score`，并写出原尺寸画布（攻击内容重采样回原位）。`score < 0.5` 表示估计不可靠（图上可能有原图没有的边距/白边）。

### robustness

```console
veilmark robustness -i original.png --payload "user-10086|doc-908" [--compare-plain] [--no-recovery] [--json]
```

把载荷嵌进**原图**，跑完整矩阵（JPEG 90…20、缩放、亮度、椒盐、遮挡、旋转、裁剪补回、裁+缩放+还原）并打表。`--compare-plain` 额外嵌一份无抖动孪生图做 A/B——这就是死区实证。

### sweep

```console
veilmark sweep -i original.png --payload "…" --jpeg-min 20 --jpeg-max 60 --jpeg-step 2
```

逐 JPEG 质量打印两列的编码误码率、裕度、是否解出。用来测**你自己图**的质量下限。

### bench / inspect / gen

```console
veilmark bench -i image.png --iterations 5      # ms、PSNR、线程数
veilmark inspect --input image.png              # 或 --size 1920x1080
veilmark gen -o original.png --size 640x480     # 合成测试页
```

## 排错

| 现象 / 错误码 | 原因 | 处理 |
|---|---|---|
| `E_NOT_DETECTED` 且 margin < 0.2 | 没水印，或种子/强度/抖动不匹配 | 核对种子；用嵌入时的强度 |
| `E_NOT_DETECTED` 且 margin ≥ 0.4 | 水印在但被破坏 | 裁剪/缩放过的先 `recover`；否则是重编码过狠 |
| `E_PAYLOAD: … exceeds the N-byte capacity` | 载荷超出该图容量 | 缩短载荷、放大图，或用 `inspect`/`minImageSize` |
| `E_IMAGE_TOO_SMALL` | 图小于约 128×128 | 换更大的图 |
| `E_STRENGTH` | `d1/d2` 非法（`d2 > d1`、非有限、≤0），或嵌入时步长低于 8/4 | 用预设 |
| PNG 能解、JPEG 20 不能 | 低于质量下限 | 导出 PNG，或提高强度 |
| 裁剪/缩放后解不出 | 水印与位置绑定 | `veilmark recover --original …`（保留面积需 ≥ 约 60%） |
| 浏览器 canvas 空白 / `SecurityError` | 跨域图无 CORS | `crossorigin="anonymous"` + 服务端 CORS 头 |
| 浏览器 wasm 编译失败 | CSP 拦截 | 放行 `'wasm-unsafe-eval'` |
| Node 下 `init()` 报 `file://` | Node 的 `fetch` 不读 file URL | `init({ wasmUrl: readFileSync(path) })` 或用 CJS 构建 |
