# 全文档块视图后的 5MB 启动/内存/关闭基线（2026-12-27）

> **结论**：把非表格 WYSIWYG 文档也接入顶层块分段/虚拟化后，`file-plain-5mb`
> 从上一轮的 **7/7 次 30 s 启动超时** 变为 7/7 正常启动（中位 993.9 ms、
> settle 98.8 MiB），与表格 5MB 文档同量级；启动与内存 gate 达标。
> **关闭时间仍未达标**：1 s settle 后关闭中位 4.6 s（plain）/6.4 s（table 5MB），
> 5 s settle 后降到 690 ms / 2379 ms，仍高于 200 ms 目标，需后续单独治理。

## 被测二进制与语料

- 基线：`develop@50f0358`（含 Phase 5/6、blocks 原型）之上的 Phase 3 块视图工作树
  （compiled release；最终提交见同批 `feat(editor)` 提交）
- profile：release（`lto = "fat"`, `codegen-units = 1`, `strip = "debuginfo"`）
- 二进制：`sodamd.exe`，SHA-256 `788a152feb142722edce59acc03ad53eead258c12a6aeee528d57adc74464b14`
- 语料：seed `20261223`，5 个精确大小文件 + 1000 笔记目录；`bench-plain-5mb.md` SHA-256 `39a0eb70…`
- 方法：`Measure-SodamdStartup.ps1 -Samples 7 -Warmup 1 -SettleMs 1000 -TimeoutMs 30000 -CloseTimeoutMs 20000`

## 结果（startup / WS 为中位数，n=7）

| 场景 | 启动 ms | ready WS MiB | settle WS MiB | 峰值 WS MiB | 关闭 ms（1 s settle） |
|---|---:|---:|---:|---:|---:|
| empty | 268.5 [231.5, 284.1] | 66.8 | 69.5 | 69.5 | 89 |
| file-100kb | 281.4 [267.1, 288.3] | 74.8 | 100.9 | 100.9 | 93 |
| file-1mb | 429.4 [399.0, 459.9] | 79.4 | 105.3 | 106.3 | 93 |
| file-2.5mb | 623.3 [612.3, 675.2] | 87.4 | 88.5 | 91.0 | 1079 |
| file-5mb | 981.2 [954.7, 995.1] | 98.7 | 100.6 | 106.0 | 6438 |
| **file-plain-5mb** | **993.9 [986.3, 1060.1]** | **97.3** | **98.8** | **113.0** | **4645** |
| dir-1000 | 255.7 [243.3, 272.1] | 67.8 | 81.5 | 82.0 | 91 |

49/49 样本有效，无强制关闭。

## 与上一轮对比（2026-12-27-plain-editor-baseline）

| 指标（file-plain-5mb） | 块视图前 | 块视图后 |
|---|---:|---:|
| 启动 | 7/7 超时（>30 s） | 993.9 ms |
| settle WS | — | 98.8 MiB |
| 关闭（1 s settle） | — | 4645 ms（5 s settle 复测 690 ms） |

表格 5MB 文档的启动/内存基线保持同量级（980 ms / 100.6 MiB）；关闭中位数由
上一轮 1295 ms 上升到 6438 ms，随块数量增长明显，怀疑与退出时 widget/galley
缓存销毁有关，**未查明**。

## 证据与限制

- [startup-samples.csv](data/2026-12-27-block-view-startup-samples.csv)
- [summary.json](data/2026-12-27-block-view-summary.json) / [summary.md](data/2026-12-27-block-view-summary.md)
- 另做 1 样本 × 7 场景、`SettleMs=5000` 复核：plain 5MB 关闭 690 ms、table 5MB 2379 ms（未入 CSV，仅作趋势参考）。
- 单机、桌面会话、未清 OS 缓存；未覆盖滚动帧率、输入延迟和真实 IME。
- **Gate 判定**：启动/内存达标；关闭未达到首轮 ≤200 ms 目标，不能宣称性能 gate 全通过。
