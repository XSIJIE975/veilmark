# 使用文档

两侧：**嵌入**（浏览器，wasm）与**读取**（CLI 负责读取；页面截图也可以在浏览器里读）。Rust API 两边都能驱动。

## 参数

嵌入端需要的一切；读回时必须给同一组值。

| 参数 | 类型 | 默认 | 含义 |
|---|---|---|---|
| `blockSeed` / `block_seed` | u32，`[0, 2³²−1]` 整数 | 必填 | 派生每个 4×4 块的 16 系数置换与两个抖动偏移 |
| `payloadSeed` / `payload_seed` | 同上 | 必填 | 派生编码比特在整图上的散布置换 |
| `strength` | `'light' \| 'standard' \| 'strong' \| {d1, d2}` | `standard` | QIM 格点步长。越大越鲁棒、越可见。**不是密钥**：两端最好一致，用别的设置也可能解出，只是置信度更低。预设：light 28/16（45.3 dB）、standard 36/20（43.0 dB，JPEG ≥ 33）、strong 48/28（40.2 dB，≥ 24）；自定义需 `d1 ≥ 8`、`4 ≤ d2 ≤ d1` |
| `payload` | `string`（UTF-8）或 `Uint8Array` | — | 1…256 **字节**。字符串按 UTF-8 编码，一个汉字 3 字节。位图水印见下 |
| `width`、`height` | 正整数 | — | 像素。缓冲必须是 RGBA（`w*h*4`）。上限 2²⁶ 像素，且图要装得下载荷类别 |
| `wasmUrl`（init） | URL / 字节 / Module | 同目录文件 | 特殊托管方式时才需要 |
| `type`、`quality`（embedBlob） | `'image/png' \| 'image/jpeg'`，0…1 | `image/png` | 输出编码。**优先 PNG**：JPEG ≤ 32 可能在导出时就把水印毁掉 |

种子**不是密码**：它们在前端包里，任何人都能读到（见 `docs/security-model.md`）。它们只是把不同种子对做的水印区分开，防不了被改过的客户端。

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

支持。与原版不同，**提取时不需要 `wm_shape`/`wm_size`**：信封里存了长度和 CRC，只需种子与强度。

```ts
const marked = await embedBlob(file, wm, 'id-0000001|id-000000000');
const result = await extractBlob(marked, wm);
result.text;        // 'id-0000001|id-000000000'（string | undefined）
result.payload;     // 同样的字节
result.confidence;  // 0…1，和载荷一起记录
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

## 整页水印

图片水印标记的是一个文件。要给页面的每一张**截图**带上标记，就在视口上平铺一张 256×256 的瓦片。它只有 1–2 个灰阶深，在平坦浅色底上很难看出来；截图被裁切、缩小、JPEG 压缩之后，ID 仍然读得回来（`docs/robustness.md` 的 *Screen watermark* 一节）。

```ts
import { init, packScreenId, screenTileBlob } from 'veilmark';

await init();
const id = packScreenId('123456');                     // 4 字节：00 12 34 56
const blob = await screenTileBlob(id, { blockSeed: 1234, payloadSeed: 5678 });
const url = URL.createObjectURL(blob);

const overlay = document.createElement('div');
Object.assign(overlay.style, {
  position: 'fixed', inset: '0', zIndex: String(Number.MAX_SAFE_INTEGER),
  pointerEvents: 'none', mixBlendMode: 'multiply',
  backgroundImage: `url("${url}")`, backgroundRepeat: 'repeat',
  backgroundSize: '256px 256px', imageRendering: 'pixelated',
});
document.body.append(overlay);
// 更换 ID 时：overlay.remove(); URL.revokeObjectURL(url);
```

这段样式每一行都有用：

| 规则 | 作用 |
|---|---|
| `mix-blend-mode: multiply` | 把瓦片**乘进**被捕获的像素（`页面 × 瓦片 / 255`）；半透明叠层只是盖住页面 |
| `background-size: 256px` | 瓦片锚定 CSS 像素，任何屏上都是 `256 × DPR` 设备像素 |
| `image-rendering: pixelated` | 浏览器缩放、高倍屏放大时不产生中间灰阶 |
| `pointer-events: none`、`z-index` 最大 | 点击滚动不受影响；瓦片盖在页面最上层 |
| 只用 PNG，不用 JPEG | 瓦片的台阶只有 1 级，有损压缩会把它抹糊 |

载荷是**最多 4 字节的 ID**，不是文本：`packScreenId` 接受 1–8 位十进制数字、每字节打包两位（`'123456'` → `00 12 34 56`）；任意 1–4 字节的 `Uint8Array` 也行，字符串按 UTF-8 计。不足 4 字节右侧补 0，读出时恒返回 4 字节。要嵌文本请用图片水印。

瓦片只跟载荷和种子有关：每个 ID 生成一次并缓存，像其他嵌入一样放到主线程之外做。

### 在浏览器里读截图

0.3.0 起，与 CLI 相同的读取器已导出到 web 包：`screenProbeRgba` 读原始
RGBA，`screenProbeBlob` 读 PNG/JPEG/WebP `Blob`，另有 `screenProbeCanvas` /
`screenProbeImage` / `screenProbeUrl` 包装。**未命中不是错误**——`detected`
为 `false`，诊断字段说明搜过什么。

```ts
import { screenProbeBlob } from 'veilmark';

const read = await screenProbeBlob(file, { blockSeed: 1234, payloadSeed: 5678 });
if (read.detected) {
  read.payloadHex;   // '00123456'，原样展示，不要在这里解释含义
  read.text;         // 同一组字节按 UTF-8 解码，或 null
  read.tilePx;       // 读出的瓦片周期（图像像素）：256、384、512 …
  read.pilotZ;       // 完好 > 8，受损约 4
  read.origin;       // 截图左上角落在瓦片内的 [x, y]
  read.berEstimate;  // 硬判决误码率（0 = 完好）
} else {
  read.flatCoverage; // 截图中有多少平坦浅色区域可读
  read.pilotZ;       // 没有锁定 = 无水印 / 种子错 / 已毁
  read.tried;        // 折过的每一个周期，按尝试顺序
}
```

- 知道缩放比例时传 `tilePx: 256 × scale`（1.5× 为 384，2× 为 512）：跳过搜索，更快也更稳。
- 周期未知时，先试 7 个设备像素比（256、320、384、448、512、640、768），所以未缩放的截图几乎和已知周期一样快。截图若被**缩放**过，周期不是原生值，会跑全量搜索：Chrome 实测 1536×864–1920×1080 需要 15–27 s，而已知周期只要 1–2 s。周期未知的**任何未命中**也都会跑全量搜索（与截图大小无关；Node 下 1024×768 约 10 s）。
- wasm 调用是同步的，内部无法中断。大截图请放进 Web Worker（每张回报进度），取消 = 终止 Worker。Chrome 下 1080p 已知周期约 1.5 s，3840×2160 约 6 s。
- 限制：`SCREEN_MAX_PIXELS = 2²⁴`（约 4096²）；3840×2160 的页面按 1.5× 或 2× 截图就已超限，必须先缩小。瓦片周期 96–768 px。内存约 `1.4 MB + 19.5 字节/截图像素`，另加 RGBA 缓冲（3840×2160 的 wasm 内存约 162 MB，5120×2880 约 285 MB）。
- `screenExtractRgba` / `screenExtractBlob` 是抛错版：未命中抛 `E_NOT_DETECTED`，与图片水印的 `extractRgba` 一致。

实测数字与体积代价见 `docs/adr/0005-screen-reader-in-wasm.md`。

## Rust API

```rust
use veilmark_core::{Keys, Strength, Watermarker, max_payload_len, min_image_for_payload};

let wm = Watermarker::new(Keys::new(1234, 5678), Strength::STANDARD)?;
wm.embed_rgba_in_place(&mut rgba, w, h, b"id-0000001")?;   // alpha 原样保留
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

整页水印另有两个入口：

```rust
use veilmark_core::{screen_tile_rgba, Keys, ScreenReader};

let keys = Keys::new(1234, 5678);
let tile = screen_tile_rgba(&[0x00, 0x12, 0x34, 0x56], keys)?;   // 256×256 RGBA8

let reader = ScreenReader::new(keys);
let report = reader.extract_rgba(&screenshot_rgba, w, h)?;        // 裁切、缩放均未知
assert_eq!(report.payload_hex(), "00123456");
```

| 方法 | 说明 |
|---|---|
| `screen_tile_rgba(payload, keys)` | 生成平铺在视口上的瓦片；载荷为空或超过 4 字节时报 `PayloadInvalid` |
| `ScreenReader::extract_rgba` / `extract_rgb` | 读裁切、缩放未知的截图；没有信封通过校验时 `NotDetected` |
| `ScreenReader::extract_rgba_at` / `extract_rgb_at` | 已知瓦片周期（`256 × scale`）时用：不搜索，更快、也略更稳 |
| `ScreenReader::probe_rgba` / `probe_rgb`（及 `_at`） | 未检出也不报错，返回带搜索诊断信息的 `ScreenProbe` |

`ScreenReport`：`payload`（4 字节）、`tile_px`（读出时的瓦片周期，图像像素）、`origin`（截图左上角落在瓦片内的位置）、`pilot_z`（导频峰值 z 值：完好时远高于 8，受损时约 4）、`flat_coverage`（截图中平坦且够亮、可读的比例）、`ber_estimate`、`confidence`、`text()`、`payload_hex()`。`ScreenProbe` 多一个 `tried`：折过的每一个周期。

## CLI 参考

### embed

```console
veilmark embed -i original.png -o marked.png --payload "id-0000001|id-0001" \
  --block-seed 1234 --payload-seed 5678 [--strength standard] [--jpeg-quality 95]
```

`--payload` 为文本；任意字节用 `hex:` 前缀。输出格式跟随扩展名；带透明度必须 `.png`。

### extract

```console
veilmark extract -i copy.png --block-seed 1234 --payload-seed 5678 [--hex] [--allow-miss] [--best-effort]
```

stdout 输出载荷，stderr 输出 `class=… bytes=… ber=… confidence=… crc=…`。退出码：`0` 检测到、`3` 未检测到（`--allow-miss` 时为 0）、`2` 用法/IO 错误（缓冲、尺寸问题不会伪装成"没水印"）。

`--best-effort`：即使 CRC 不通过也打印信号最强的类别，`crc=false` 并附警告。用于受损图排查；干净图同样会吐出字节，所以退出码仍是 `3`，**不能**把结果当作检测结论。

### screen-tile

```console
veilmark screen-tile -o tile.png --payload hex:00123456 --block-seed 1234 --payload-seed 5678
```

生成平铺在视口上的 256×256 PNG（见上文*整页水印*）。输出必须是 `.png`；`--payload` 为 1–4 字节：打包好的 ID 用 `hex:`，或文本。

### screen-extract

```console
veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678   [--tile-px 384] [--allow-miss] [--json]
```

从页面截图里读回 ID——截过区域、被缩小、JPEG 压缩过都行——以十六进制打印 4 个载荷字节：

```console
$ veilmark screen-extract -i screenshot.jpg --block-seed 1234 --payload-seed 5678
00123456
pilot_z=21.40 tile_px=384.00 flat=0.590 folds=3 (511 ms) confidence=0.420 origin=(0,0) ber=0.0000
```

第二行（stderr）是这次读取的记录：`tile_px` 是读出时的瓦片周期，`flat` 是截图中平坦够亮、可读的比例，`folds` 是试过的周期数。

- `--tile-px`：已知瓦片周期时传入（图像像素，`256 × scale`；1.5 倍屏上截取、之后没有缩放就是 `384`）。省掉搜索——截图被缩放过后搜索约需 9 秒。
- 退出码同 `extract`（`0`、`3`、`2`），但 `--json` 时恒为 `0`。
- `--json` 输出一个对象：`detected`，命中时有 `payload`、`origin`、`ber_estimate`；恒有 `confidence`、`pilot_z`、`tile_px`、`flat_coverage`、`folds`——没解出时它们说明搜了什么。

限制：截图总像素不超过 2²⁴（约 4096²，单边可以更宽），瓦片周期须在 96–768 像素之间（瓦片按 CSS 尺寸的 0.375–3 倍显示）。

### attack

```console
veilmark attack -i marked.png -a jpeg:40 -a brightness:0.8
veilmark attack -i marked.png -a croponly:0.1 -a resize:0.8 --original original.png --save restored.png
```

规格：`jpeg:<q>`、`resize:<s>`、`crop:<f>`（裁掉四周 f 并**补回原位**，等价于已知参数的还原）、`cropv:<f>` / `croph:<f>`（只裁上下 / 左右并补回，即原版的纵向/横向裁剪）、`croponly:<f>`（只裁不补，`recover` 能还原的形态）、`cropshift:<k>`、`brightness:<r>`、`gray`（按 BT.601 亮度转灰度）、`salt:<r>`、`occlude:<f>`、`rotate:<deg>`。带 `--original` 时先做几何还原；NCC < 0.50 会打印警告。

### recover

```console
veilmark recover --original original.png -i copy.png -o restored.png [--scale 0.5,2]
```

输出 `x y w h scale score`，并写出原尺寸画布（攻击内容重采样回原位）。`score < 0.5` 表示估计不可靠（图上可能有原图没有的边距/白边）。

### robustness

```console
veilmark robustness -i original.png --payload "id-0000001|id-0001" [--compare-plain] [--no-recovery] [--json]
```

把载荷嵌进**原图**，跑完整矩阵（JPEG 90…20、缩放、亮度、灰度、椒盐、遮挡、旋转、裁剪补回、裁+缩放+还原）并打表。`--compare-plain` 额外嵌一份无抖动孪生图做 A/B——这就是死区实证。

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
| `E_PAYLOAD`（`screenTileRgba` / `screen-tile`） | 整页瓦片最多装 4 字节 | ID 控制在 4 字节以内（`packScreenId`、`hex:`），或改用图片水印嵌文本 |
| `E_NOT_DETECTED`（`screen-extract`），`flat` < 0.2 | 截图里平坦浅色底太少 | 无可读信号：这类页面承载不了整页水印 |
| `E_NOT_DETECTED`（`screen-extract` / `screenProbe*`），`pilot_z` ≈ 4–5 | 不确定：受损水印与错种子的噪声极大值都是这个样子 | 先核对种子；知道缩放比例就加 `--tile-px` / `tilePx`；否则已超出包络（`docs/robustness.md`） |
| `E_TILE_PERIOD` / `E_IMAGE_TOO_LARGE`（`screen-extract` 或 `screenProbe*`） | `--tile-px` / `tilePx` 不在 96–768，或截图超过 2²⁴ 像素 | 修正周期；先把截图缩小——读取器会找到新周期 |
| PNG 能解、JPEG 20 不能 | 低于质量下限 | 导出 PNG，或提高强度 |
| 裁剪/缩放后解不出 | 水印与位置绑定 | `veilmark recover --original …`（保留面积需 ≥ 约 60%） |
| 浏览器 canvas 空白 / `SecurityError` | 跨域图无 CORS | `crossorigin="anonymous"` + 服务端 CORS 头 |
| 浏览器 wasm 编译失败 | CSP 拦截 | 放行 `'wasm-unsafe-eval'` |
| Node 下 `init()` 报 `file://` | Node 的 `fetch` 不读 file URL | `init({ wasmUrl: readFileSync(path) })` 或用 CJS 构建 |
