# 复杂文档编辑/滚动优化复测（2026-12-31）

> **结论**：在 `perf/complex-doc-hotpaths`（`3d209c2`，基于 `601da01`）中为块视图加入按文档修订号失效的逐 item Markdown 解析缓存后，同一合成帧基线下 `mixed-large` 连续输入中位 **162.2 → 21.7 ms（7.48×）**、滚动 p95 **152.4 → 15.1 ms（约 10×）**；`table-dense` 输入中位 **26.5 → 5.3 ms（4.99×）**；`formula-dense` 输入中位 **4.6 → 1.8 ms（2.58×）**；`image-dense` 输入中位 **0.2 → 0.1 ms**。打开与改窗宽重排基本持平（打开阶段仍在噪声范围内），**优化前基线见 [2026-12-31-complex-doc-baseline.md](2026-12-31-complex-doc-baseline.md)**，本报告不修改历史基线数字。

## 被测对象与环境

- 优化提交：`perf/complex-doc-hotpaths` 的 `3d209c2`（`perf(editor): reuse per-item markdown parse across edits`），父提交 `601da01`；分支最终以 `merge: perf/complex-doc-hotpaths` 合入集成分支。
- 改动仅两文件（按 Folio 重命名后的当前路径）：`crates/app/src/bin/folio/editor/markdown.rs`（+17/-11）与 `crates/app/src/bin/folio/editor/view.rs`（新增 `ItemParseCache` 等）；无新依赖、无 unsafe、无共享 UI 改动。
- 缓存：按虚拟块内容寻址（64 位 FNV + 精确文本比较、front-matter 标记），按标签 `edit_id` 与 source/WYSIWYG 隔离；未改块复用 spans/links/高亮，整文档 seed 避免冷启动逐块重解析；跨块结构、引用/脚注定义或缩进前块变化时回退整文档解析。
- 同机、同语料、同测量口径（见基线报告“测量方法与样本口径”）：release（rustc/cargo 1.100.1），逻辑视口 1000×800、`Tokens::light()`、内嵌字体、`TexConfig { enabled: false }`，7 个 trial；`open` 每 trial 1 个样本（n=7），`input` / `scroll` / `reflow` 每 trial 15 帧（n=105），每帧只计 `egui::Context::run` 的 CPU 时间。语料仍为进程内确定性生成，不是真实窗口输入延迟或 GPU 呈现耗时。
- 被测测试二进制（运行于 Folio 重命名前，故路径保留当时的 `sodamd-app` 包名）：`target/wt-next-perf-opt-target/release/build/sodamd-app/6113bc964dacb2ee/out/sodamd-6113bc964dacb2ee.exe`，31,631,872 B，SHA-256 `2b23507a39957bd10fa120de2b732bb84bb7f5cc21d108904c8aba4e49b98462`。
- A/B 数据：同一性能分支上 `before.csv`（优化前，父提交行为）与 `after_seed.csv`（加入整文档 seed 后的最终实现）各 1,288 行，原始 CSV 见：
  - [优化前样本](data/2026-12-31-complex-doc-optimized-before.csv)
  - [优化后样本](data/2026-12-31-complex-doc-optimized-after.csv)
- 运行时间：2026-12-31 约 13:30–14:30（+08:00），Windows 11 专业版（10.0.26300），AMD EPYC-Milan 6 核 6 逻辑处理器，20 GB 内存；共享主机未绑核、未提权，存在并行负载噪声。

## 主结果（单位 ms）

| 文档 | 阶段 | 优化前中位 | 优化后中位 | 优化前 p95 | 优化后 p95 | 中位加速 |
|---|---|---:|---:|---:|---:|---:|
| `table-dense` | open | 26.6 | 27.9 | 28.7 | 29.7 | 0.95× |
| `table-dense` | input | 26.5 | 5.3 | 34.3 | 6.9 | 4.99× |
| `table-dense` | scroll | 0.9 | 0.9 | 22.6 | 4.1 | 1.01× |
| `table-dense` | reflow | 1.6 | 1.5 | 2.5 | 2.4 | 1.04× |
| `image-dense` | open | 8.7 | 6.8 | 10.7 | 8.1 | 1.28× |
| `image-dense` | input | 0.2 | 0.1 | 0.4 | 0.3 | 1.47× |
| `image-dense` | scroll | 0.1 | 0.1 | 2.5 | 2.2 | 1.13× |
| `image-dense` | reflow | 0.1 | 0.1 | 0.2 | 0.2 | 1.03× |
| `formula-dense` | open | 6.0 | 6.4 | 7.9 | 7.2 | 0.93× |
| `formula-dense` | input | 4.6 | 1.8 | 6.0 | 2.3 | 2.58× |
| `formula-dense` | scroll | 0.2 | 0.2 | 3.1 | 1.1 | 1.04× |
| `formula-dense` | reflow | 0.4 | 0.4 | 0.6 | 0.6 | 1.02× |
| `mixed-large` | open | 154.7 | 159.4 | 172.7 | 205.9 | 0.97× |
| `mixed-large` | input | 162.2 | 21.7 | 205.8 | 28.5 | 7.48× |
| `mixed-large` | scroll | 0.4 | 0.4 | 152.4 | 15.1 | 1.01× |
| `mixed-large` | reflow | 2.4 | 2.3 | 4.4 | 3.8 | 1.04× |

- **滚动改善体现在 p95 而非中位**：`mixed-large` 滚动 p95 从 152.4 ms 降至 15.1 ms，`table-dense` 从 22.6 ms 降至 4.1 ms，`formula-dense` 从 3.1 ms 降至 1.1 ms；中位本来就接近单帧空运行，因此基本不变。
- **输入延迟**：`mixed-large` 中位仍约 21.7 ms，略高于 60 fps 的 16.7 ms 预算；`table-dense`、`formula-dense`、`image-dense` 的中位与 p95 均已回到预算内。数据是合成 egui 帧的 CPU 时间，不等同真实键盘到呈现延迟。
- **打开与重排**：四次 open 的差异均在 n=7 的小样本噪声范围（`mixed-large` 154.7→159.4、`table-dense` 26.6→27.9、`formula-dense` 6.0→6.4、`image-dense` 8.7→6.8），不据此宣称改善或回归；reflow 基本持平。

## 回归覆盖与限制

- 优化分支新增 5 个测试（含 GFM 672 例差分校验），分支自身四道门禁（fmt / clippy / test / build）退出码均为 0；本报告基准二进制为优化分支 `3d209c2` 的 release 测试二进制。合入包含替换高级选项、无障碍焦点修复与 Folio 重命名的集成分支后，全工作区测试为 **793 passed / 13 ignored**（app 564/11、config 15、document 55/1、fs 79、markdown 58/1、conformance 3、theme 19）。
- 已知限制：
  1. 冷打开仍执行整文档解析/扫描，没有 MVP 之外的进一步优化。
  2. 剩余输入瓶颈包括 `document_scan`、链接解析与偏移拷贝（约 10 ms 量级）。
  3. 含引用/脚注定义或缩进前块结构变化的文档会回退整文档解析，增量收益可能下降。
  4. 超大代码块内部编辑仍整块重解析。
  5. 本次没有人工 GUI、输入法或真实显示器帧时间回归；数值仅代表本机 CPU 侧合成帧。

## 复核命令

```sh
cd target/wt-next-perf-opt
export PATH="/d/develop/rust-tool/cargo/bin:$PATH"
export TEMP=D:/owner/SodaMD/target/tmp-wt-next-perf-opt TMP=D:/owner/SodaMD/target/tmp-wt-next-perf-opt
FOLIO_BENCH_COMPLEX_CSV="$TEMP/after_seed.csv" \
  cargo test --release -p folio-app bench_complex_documents -- --ignored --nocapture
# 优化后：1 passed, 0 failed, 565 filtered out
```

复跑命令使用当前包名 `folio-app` 与环境变量 `FOLIO_BENCH_COMPLEX_CSV`；优化时分别为 `sodamd-app` 与 `SODAMD_BENCH_COMPLEX_CSV`。先运行不含优化提交的 `cargo test`（`before-run.log`，561 filtered out）得到 `before.csv`，再应用 `3d209c2` 后运行得到 `after_seed.csv`；两次均 `complex_csv` 输出 1,288 行。
