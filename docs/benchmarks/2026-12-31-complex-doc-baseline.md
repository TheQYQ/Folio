# 复杂文档 egui 帧基线（2026-12-31）

> **结论**：混合 1 MB 复杂文档的打开/首屏中位 165.7 ms、连续输入中位 160.7 ms、
> 滚动 p95 145.9 ms，均明显超出 60 fps（16.7 ms）帧预算；262 KB 表格密集文档
> 连续输入中位 26.0 ms，98/105 帧超过 20 ms。公式密集（80 KB）输入中位 4.2 ms，
> 图片密集（3.5 KB）打开 7.0 ms、其余阶段中位均低于 0.3 ms。同机同 release 二进制的纯正文 1 MB
> 输入中位为 57.1 ms，复杂混合 1 MB 约为其 2.8 倍；本次未修改生产代码。

## 被测对象与环境

- 分支：`perf/complex-doc-baseline`，基于 `origin/develop` 的
  `bb1fd13e1b4c61f1a72b37dfcd0122725f85c83c`。被测源码 = 基线 + 新增
  `crates/app/src/bin/sodamd/editor/bench_complex.rs` + `editor.rs` 的 2 行
  `#[cfg(test)] mod bench_complex;` 注册；没有生产优化或行为改动。
- profile：release（`Cargo.toml`：`lto = "fat"`、`codegen-units = 1`、
  `strip = "debuginfo"`，`opt-level` 默认 3）；工具链 rustc/cargo 1.100.1。
- 被测二进制：`target/release/build/sodamd-app/6113bc964dacb2ee/out/sodamd-6113bc964dacb2ee.exe`
  （测试二进制，不是 `sodamd.exe`），31,272,960 B，SHA-256
  `cf3ed3118af9f0001bfd837cce8507a32039ef73356ae3cdbe3a3d97d36ad08b`。
  主测直接由 `cargo test --release` 运行（cargo 未重建，`Finished` 0.90 s）；
  另复制到临时目录 `D:/owner/SodaMD/target/tmp-wt-next-perf/bin/sodamd-bench-complex.exe`
  后直接运行一次，SHA-256 相同，中位数与主测一致（见“重复运行”）。
- 机器：Windows 11 专业版（10.0.26300），AMD EPYC-Milan 6 核 6 逻辑处理器，
  20 GB 内存，GPU 为 OrayIddDriver 与 RuiJie QXL；桌面会话，单机测量。
  2026-12-31 11:22–11:25（+08:00）。共享主机上同时有其他代理任务，未绑定 CPU
  亲和性、未提权到实时优先级；负载差异见“重复运行与噪声”。
- 所有样本以逻辑视口 1000×800、`Page { virtualize: true }`、`Tokens::light()`、
  内嵌字体、`TexConfig { enabled: false }`（只用内置 TeX 子集，不调用外部
  TeX Live）通过真实块编辑器 `editor::show` 逐帧运行。每个 trial 新建
  `egui::Context`、`Tab`、`Images`、`TexService`；不读写用户配置目录，也不启动
  `sodamd` 主程序。

## 语料构造（全部确定性、运行时内存生成）

Markdown 文本在测试内按固定循环拼接到目标字节数，不落盘；8 张 480×270 的
确定性 RGB 渐变 PNG 在测试开始时写入
`%TEMP%/sodamd-bench-complex-images-<pid>/img-00.png`…`img-07.png`，测试结束后删除。
没有随机种子，重复运行内容一致。

| 文档 | 实际字节 | 行数 | 表格 | 图片引用（不同文件） | 行内公式 | 独立公式 | 代码块 | 构造方式 |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `table-dense` | 262,426 | 4,286 | 204 | 0（0） | 0 | 0 | 0 | 每节：二级标题 + 中文段落 + 6 列、14 行数据（含粗体、行内代码）；循环到 ≥256 KiB |
| `image-dense` | 3,554 | 146 | 0 | 24（8） | 0 | 0 | 0 | 24 节：二级标题 + 一张 PNG 引用（循环使用 8 张）+ 图注；不填充到固定字节数 |
| `formula-dense` | 80,207 | 2,582 | 0 | 0（0） | 1,032 | 258 | 0 | 每节：二级标题 + 段落含 4 个行内公式/粗体/行内代码 + 一个 `$$` 公式块 + 说明段；循环到 ≥80 KB |
| `mixed-large` | 1,000,302 | 23,653 | 1,234 | 205（8） | 2,468 | 412 | 617 | 每节：二级标题 + 中文长段 + 2 个行内公式段 + 4 列 4 行表格；每 2 节加 rust 代码块，每 3 节加独立公式，每 4 节（`section % 4 == 3`）加 3 项列表，每 6 节加一张 PNG；循环到 ≥1 MB |

这些语料只用于本基准，与 `scripts/bench/New-BenchCorpus.ps1` 的启动语料不同，
数字不能与历史启动报告直接比较。

## 测量方法与样本口径

- 每个文档 7 个 trial，每个 trial 重新创建 harness；`open` 每 trial 取 1 个样本
  （n=7），其余阶段每 trial 连续 15 帧（每阶段 n=105）。原始 CSV 共 1,288 行
  （4 文档 × (7 + 3×15×7)）。
- **open / 首屏**：计时第一次 `harness.frame(1000.0, vec![])`，包含首次 Markdown
  解析/扫描、块与可见视口排版、首屏 CPU 构建；不含进程启动、文件读取/编码检测、
  GPU 提交与窗口呈现。n=7 时 nearest-rank p95 等于最大值。
- **input / 连续输入**：open 后先跑 4 帧不计时空帧；通过
  `table_grid::request_selection` + `PointerMoved` 建立焦点，再跑 1 帧不计时空帧
  让聚焦请求生效。随后计时 15 帧，每帧注入 `Event::Text("x")`，并逐帧断言
  `tab.text` 长度恰好增加 1，确保每个计时帧都是真实编辑（而非聚焦/事件丢弃帧）。
- **scroll / 滚轮滚动**：紧接输入之后，计时 15 帧，每帧注入
  `PointerMoved(500, 400)` + `MouseWheel { Line, (0, -5) }`；不断言滚动偏移，
  仅测 `egui::Context::run` 的 CPU 帧构建。
- **reflow / 改窗宽重排**：紧接滚动之后，计时 15 帧，帧宽按
  `[720, 1200, 860, 1000, 640]` 循环（每轮 15 帧 = 该序列重复 3 次），仅改变
  `RawInput.screen_rect` 宽度；不含真实 winit 窗口 resize 事件与 GPU 重绘。
- 每帧计时 `Instant::now()` 到 `ctx.run(...)` 返回，结果写入 CSV（`doc,phase,trial,sample,ms`）；
  中位数为排序后的标准中位数，p95 取 nearest-rank（`ceil(0.95*n)-1`）。
- 运行命令（worktree 根，`TEMP/TMP` 指向 `D:/owner/SodaMD/target/tmp-wt-next-perf`）：

```sh
export PATH="/d/develop/rust-tool/cargo/bin:$PATH"
export TEMP=D:/owner/SodaMD/target/tmp-wt-next-perf TMP=D:/owner/SodaMD/target/tmp-wt-next-perf
SODAMD_BENCH_COMPLEX_CSV="$TEMP/release-samples-run4.csv" \
  cargo test --release -p sodamd-app bench_complex_documents -- --ignored --nocapture
# 退出码 0；1 passed, 0 failed, 553 filtered out；finished in 25.15s（run4，主数据）
```

## 主结果（release，run4；单位 ms）

原始数据：[samples.csv](data/2026-12-31-complex-doc-samples.csv)；
机器可读汇总：[summary.json](data/2026-12-31-complex-doc-summary.json) /
[summary.md](data/2026-12-31-complex-doc-summary.md)。

| 文档 | 阶段 | n | 中位数 | p95 | [最小, 最大] |
|---|---|---:|---:|---:|---:|
| `table-dense` | 打开/首屏 | 7 | 29.183 | 38.820 | [24.279, 38.820] |
| `table-dense` | 连续输入 | 105 | 26.004 | 31.967 | [1.511, 52.329] |
| `table-dense` | 滚轮滚动 | 105 | 0.782 | 23.263 | [0.458, 36.244] |
| `table-dense` | 改窗宽重排 | 105 | 1.409 | 3.505 | [0.556, 109.184] |
| `image-dense` | 打开/首屏 | 7 | 7.021 | 8.136 | [6.312, 8.136] |
| `image-dense` | 连续输入 | 105 | 0.197 | 0.299 | [0.109, 0.374] |
| `image-dense` | 滚轮滚动 | 105 | 0.100 | 2.088 | [0.045, 2.443] |
| `image-dense` | 改窗宽重排 | 105 | 0.103 | 0.170 | [0.055, 0.214] |
| `formula-dense` | 打开/首屏 | 7 | 5.923 | 6.945 | [5.308, 6.945] |
| `formula-dense` | 连续输入 | 105 | 4.185 | 5.755 | [0.647, 7.110] |
| `formula-dense` | 滚轮滚动 | 105 | 0.237 | 3.138 | [0.153, 4.400] |
| `formula-dense` | 改窗宽重排 | 105 | 0.430 | 0.652 | [0.180, 1.504] |
| `mixed-large` | 打开/首屏 | 7 | 165.681 | 208.137 | [145.997, 208.137] |
| `mixed-large` | 连续输入 | 105 | 160.736 | 185.976 | [5.150, 224.463] |
| `mixed-large` | 滚轮滚动 | 105 | 0.361 | 145.908 | [0.246, 176.734] |
| `mixed-large` | 改窗宽重排 | 105 | 2.325 | 4.500 | [0.236, 7.812] |

### 帧内分布与关键形态（run4）

“首帧”指每轮 `sample=0`（共 7 个）的中位数，“其余帧”指每轮 `sample>0`
（共 98 个）的中位数；`>20 ms` / `>100 ms` 按全部 105 帧统计。

| 文档 | 阶段 | 首帧中位 | 其余帧中位 | >20 ms 帧 | >100 ms 帧 |
|---|---|---:|---:|---:|---:|
| `table-dense` | 输入 | 1.61 | 26.10 | 98/105 | 0/105 |
| `table-dense` | 滚动 | 23.39 | 0.77 | 8/105 | 0/105 |
| `table-dense` | 重排 | 1.69 | 1.39 | 4/105 | 1/105 |
| `image-dense` | 输入 | 0.12 | 0.20 | 0/105 | 0/105 |
| `image-dense` | 滚动 | 0.16 | 0.09 | 0/105 | 0/105 |
| `image-dense` | 重排 | 0.16 | 0.10 | 0/105 | 0/105 |
| `formula-dense` | 输入 | 0.71 | 4.24 | 0/105 | 0/105 |
| `formula-dense` | 滚动 | 3.97 | 0.23 | 0/105 | 0/105 |
| `formula-dense` | 重排 | 0.47 | 0.42 | 0/105 | 0/105 |
| `mixed-large` | 输入 | 5.80 | 161.04 | 98/105 | 98/105 |
| `mixed-large` | 滚动 | 151.86 | 0.36 | 7/105 | 7/105 |
| `mixed-large` | 重排 | 2.48 | 2.31 | 0/105 | 0/105 |

- 输入阶段每轮第 1 帧明显低于后续帧（例如 `mixed-large` 5.8 ms vs 其余 161.0 ms）：
  该帧接收 `Text("x")` 并提交编辑，下一帧才完成全量重建/排版；因此每轮 15 帧中
  约 1 帧是便宜的提交帧，其余 14 帧承担重建成本。中位数仍由重建帧主导，但
  “中位数”不能直接当作单次按键到屏幕的端到端延迟。
- 滚动阶段每轮第 1 帧承担重成本（`mixed-large` 7 个首帧中位 151.9 ms，其余 98 帧
  中位 0.36 ms；`table-dense` 首帧中位 23.4 ms，其余 0.77 ms），与输入后的待重建
  状态重合。因此滚动 p95 由 7 个首帧决定，不能只看 0.36 ms 的中位数判断滚动流畅。
- `mixed-large` 的 105 个输入帧中 98 个 >100 ms，且 7 个 trial 的中位分别为
  160.0/158.1/155.3/168.8/157.2/158.3/162.1 ms，重复性很好；这是当前最大的瓶颈。
- `table-dense` 重排的 109.184 ms 是 1 帧离群值（p95 仅 3.505 ms），与桌面调度
  抖动一致；`table-dense` 打开 p95 38.820 ms 也是 7 个 trial 中的单个偏大值。

### 同机纯正文参照（同一 release 二进制、同一天、相近时段）

命令：`cargo test --release -p sodamd-app bench_plain_editing_frames -- --ignored --nocapture`
（退出码 0，1 passed，finished 5.46 s；输出见
[plain-reference.txt](data/2026-12-31-complex-doc-plain-reference.txt)）。
该测试的预热/帧事件细节与复杂文档基准不完全相同，只作同机量级参照，不是严格 A/B。

| 场景 | 打开 ms | 输入中位 / p95 ms | 滚动中位 / p95 ms |
|---|---:|---:|---:|
| 纯正文 1 MB（`state=block`） | 100.2 | 57.07 / 185.10 | 0.35 / 37.58 |
| 纯正文 5 MB（`state=block`） | 456.9 | 217.06 / 449.83 | 1.47 / 164.95 |
| 复杂混合 1 MB（本基线 run4） | 165.7 | 160.74 / 185.98 | 0.36 / 145.91 |

复杂混合 1 MB 的输入中位约为纯正文 1 MB 的 2.82 倍、打开中位约为 1.65 倍、
滚动 p95 约为 3.88 倍；其输入中位已达到纯正文 5 MB（217.1 ms）的 74%。在
1 MB 这个尺寸上，复杂块（表格/公式/图片/代码）带来的额外扫描与可见块重建成本
远高于纯正文路径。

## 重复运行与噪声

同一二进制共完成 5 次完整运行（每次 1,288 个样本）：

| 运行 | 方式 / 环境 | 用时 | 证据 |
|---|---|---:|---|
| run2（loaded） | `cargo test --release`，并行代理构建负载较重 | 51.33 s | [repeat-loaded.csv](data/2026-12-31-complex-doc-repeat-loaded.csv) |
| run3 | `cargo test --release`，负载下降 | 29.39 s | [repeat-2.csv](data/2026-12-31-complex-doc-repeat-2.csv) |
| run4（主数据） | `cargo test --release`，cargo 未重建 | 25.15 s | [samples.csv](data/2026-12-31-complex-doc-samples.csv) |
| run5（clean） | 复制测试 exe 到临时目录后直接运行（SHA-256 相同） | 26.52 s | [repeat-clean.csv](data/2026-12-31-complex-doc-repeat-clean.csv) |
| run6（external copy，负载高） | 复制测试 exe 到仓库外系统临时目录 `C:\Users\Administrator\AppData\Local\Temp\sodamd-bench-complex-cf3ed311.exe` 后直接运行（SHA-256 相同，运行后删除） | 44.85 s | [repeat-loaded-2.csv](data/2026-12-31-complex-doc-repeat-loaded-2.csv) |

中位数对照（ms；每格为该次运行的 n=7 或 n=105 中位数）：

| 文档 | 阶段 | run2（loaded） | run3 | run4（主） | run5（clean） | run6（external，负载高） |
|---|---|---:|---:|---:|---:|---:|
| `table-dense` | open | 26.920 | 28.847 | 29.183 | 27.456 | 47.382 |
| `table-dense` | input | 27.096 | 26.163 | 26.004 | 26.035 | 40.326 |
| `table-dense` | scroll | 0.890 | 0.884 | 0.782 | 0.795 | 1.082 |
| `table-dense` | reflow | 1.588 | 1.532 | 1.409 | 1.471 | 2.663 |
| `image-dense` | open | 6.776 | 7.303 | 7.021 | 7.227 | 10.595 |
| `image-dense` | input | 0.199 | 0.214 | 0.197 | 0.205 | 0.234 |
| `image-dense` | scroll | 0.114 | 0.136 | 0.100 | 0.126 | 0.143 |
| `image-dense` | reflow | 0.106 | 0.103 | 0.103 | 0.107 | 0.107 |
| `formula-dense` | open | 5.881 | 7.460 | 5.923 | 6.448 | 11.480 |
| `formula-dense` | input | 4.444 | 4.637 | 4.185 | 4.908 | 7.715 |
| `formula-dense` | scroll | 0.230 | 0.239 | 0.237 | 0.250 | 0.261 |
| `formula-dense` | reflow | 0.419 | 0.427 | 0.430 | 0.429 | 0.471 |
| `mixed-large` | open | 392.290 | 171.232 | 165.681 | 157.891 | 239.333 |
| `mixed-large` | input | 349.419 | 179.302 | 160.736 | 158.823 | 254.144 |
| `mixed-large` | scroll | 0.477 | 0.403 | 0.361 | 0.361 | 0.474 |
| `mixed-large` | reflow | 5.090 | 2.456 | 2.325 | 2.324 | 3.192 |

- 在非重负载的 run3/run4/run5 中，所有文档的各阶段中位数彼此接近（`mixed-large`
  输入 179.3/160.7/158.8 ms，`table-dense` 输入 26.2/26.0/26.0 ms，`image-dense`
  输入/滚动/重排差异 ≤0.04 ms、打开 6.8–7.2 ms，`formula-dense` 输入 4.2–4.9 ms、
  打开 5.9–7.5 ms）；run5 用复制到临时目录的同一二进制复测，
  中位数与 run4 一致，证明测量可重复且不依赖 `cargo test` 的启动方式。
- run2 与 run6 在并行负载/较高负载下明显变慢（`mixed-large` 输入中位分别
  349.4 ms 与 254.1 ms，run4/run5 为 160.7/158.8 ms；run2 打开 392.3 ms、滚动 p95
  435.1 ms），说明共享主机的负载对绝对耗时影响很大；跨运行比较必须固定同一负载
  条件，本报告的基线数字取最干净且无大面积离群的 run4。
- p95/max 对单帧调度抖动敏感：run5 的 `table-dense` 输入 p95 62.292 ms（最大
  159.036 ms）、滚动最大 304.018 ms；run3 的 `image-dense` 打开 p95 40.252 ms、
  `formula-dense` 打开 p95 29.425 ms；run4 的 `table-dense` 重排最大 109.184 ms。
  这些多为单个 trial/帧的离群值，解释差异时应以中位数为主，并保留 p95 的抖动提示。

## 热点结论与建议（基于本次数据；未做生产优化）

按影响排序的前 3 个热点：

1. **大文档编辑触发的整帧重建成本（`mixed-large`，输入中位 160.7 ms，98/105 帧
   >100 ms）**。1 MB 复杂文档每次重建已接近纯正文 5 MB 的输入成本，明显不是
   线性字节开销能解释的；优先用 `perf`/采样 profiler 或临时 `Instant` 分段定位
   输入后到下一帧的解析/span 扫描/块缓存失效/可见块排版各占多少，重点检查是否
   因一次编辑让整篇文档的块缓存或 spans 缓存失效、以及可见表格/公式块是否重复
   布局。这是收益最大、边界最清晰的方向。
2. **表格密集文档的每帧表格构建（`table-dense`，262 KB，输入中位 26.0 ms，
   98/105 帧 >20 ms；滚动首帧 23.4 ms）**。在不足 300 KB 的文档上每次重建已
   超过 16.7 ms 预算；建议单独剖析 `table_grid` 的列宽计算、单元格排版和重绘
   路径，并确认编辑后是否重建了所有表格块而非仅视口内/受影响块。
3. **打开/首屏与滚动首帧的布局重建（`mixed-large` 打开中位 165.7 ms，滚动首帧
   中位 151.9 ms）**。打开成本与单次输入重建同一量级，且滚动首帧几乎复现输入
   重建成本，说明待重建状态集中在输入后的首个后续帧；建议把首屏/编辑后首帧的
   “解析→span 扫描→块排版→绘制”分段计时，先确认全量 span 扫描与全量块缓存
   失效是否值得改为按块/按可见范围增量更新。

范围说明：本次按任务约定不做生产优化——上述热点涉及
`crates/app/src/bin/sodamd/editor/layout.rs`、`editor/table_grid.rs`、
`editor/view.rs` 等未授权修改的 owner，且没有采样 profiler 证据证明具体函数
占比；因此只交付可重复基准、数据与可验证的优化方向，不做猜测性改动。

## 局限

- **合成帧 ≠ 真窗口**：测试在进程内直接调用 `egui::Context::run` 与
  `editor::show`，不含 eframe/winit 事件循环、窗口呈现、GPU 细分/纹理上传/交换、
  vsync、屏幕显示延迟和硬件输入延迟；也不测进程启动、文件读取、编码检测、
  真实标签页/菜单/侧栏或内存占用。数值是 CPU 侧帧构建代理，不是用户可感知帧率。
- **图片与公式边界**：图片指向真实临时 PNG，但未验证异步加载/解码/纹理上传是否
  在计时帧内完成，也不包含 GPU 成本；`image-dense` 仅 3.5 KB，不能据此推断大文档
  中大量图片的完整开销。公式使用内置 TeX 子集（关闭 TeX Live），外部编译服务不在
  测量范围。
- **合成语料与样本量**：语料由固定模板生成，不同于真实用户文档，也不同于
  `scripts/bench/New-BenchCorpus.ps1` 的启动语料；`open` 只有 7 个样本（p95=max），
  输入/滚动/重排为 7 trial × 15 帧。重排只是改变 `screen_rect` 宽度，不含真实窗口
  拖动 resize。
- **输入/滚动口径**：输入每轮第 1 帧是提交编辑的便宜帧，重建发生在下一帧；滚动
  每轮第 1 帧承担待重建成本。阶段间共享同一 harness 且顺序固定（open → 输入 →
  滚动 → 重排），后一阶段可能继承前一阶段的缓存/待重建状态；滚动未断言偏移变化，
  只代表滚轮事件后的帧构建。
- **主机噪声**：共享主机、并行代理负载、桌面调度、GPU 驱动与电源状态都会影响
  墙钟读数；p95/max 存在单帧离群值，跨机器或跨负载不可直接比较。未做 CPU 绑核、
  锁频、清空文件缓存或多次重启系统。二进制哈希已记录，但基线测试运行在 worktree
  的 `target/` 内（run5 复制件在 `target/tmp-wt-next-perf/bin/`；run6 复制到仓库外
  系统临时目录运行后已删除，SHA-256 相同），不是独立发布的 `sodamd.exe`。
- 不纳入 CI：共享 runner 噪声大，且该测试为 `#[ignore]` 手动基准；CI 只保证它能
  编译，不设墙钟门槛。

## 证据与门禁

- 基准源码：[bench_complex.rs](../../crates/app/src/bin/sodamd/editor/bench_complex.rs)；
  注册：[editor.rs](../../crates/app/src/bin/sodamd/editor.rs)（仅新增 `#[cfg(test)] mod bench_complex;`）。
- 原始证据：[主数据 CSV](data/2026-12-31-complex-doc-samples.csv)、
  [重复 run2](data/2026-12-31-complex-doc-repeat-loaded.csv)、
  [重复 run3](data/2026-12-31-complex-doc-repeat-2.csv)、
  [重复 run5](data/2026-12-31-complex-doc-repeat-clean.csv)、
  [重复 run6](data/2026-12-31-complex-doc-repeat-loaded-2.csv)、
  [summary JSON](data/2026-12-31-complex-doc-summary.json)、
  [summary MD](data/2026-12-31-complex-doc-summary.md)、
  [纯正文参照](data/2026-12-31-complex-doc-plain-reference.txt)。
- 四道门禁（最终 Rust 源码；退出码均为 0）：
  - `cargo fmt --all -- --check` → 0
  - `cargo clippy --workspace --all-targets -- -D warnings` → 0（Finished 22.68 s）
  - `cargo test --workspace` → 0（`sodamd-app` 543 passed, 11 ignored；config 12 passed；
    document 55 passed, 1 ignored；fs 60 passed；markdown 58 passed, 1 ignored +
    conformance 3 passed；theme 18 passed）
  - `cargo build --workspace` → 0（Finished 58.89 s）
- 基准运行退出码：run2/run3/run4/run5/run6 均为 0，`test result: ok. 1 passed; 0 failed`；
  主测 run4 用时 25.15 s，复制二进制 run5 用时 26.52 s，run6 用时 44.85 s；
  纯正文参照 5.46 s、退出码 0。
