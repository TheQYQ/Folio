# 块视图关闭延迟修复与 5MB gate 复测（2026-12-27）

> **结论**：定位到关闭慢的根因是 `widget_ranges()` 对 31,700 个块逐个调用线性的
> `char_index`（O(块数 × 文档长度)），在窗口首次获得焦点时由 `editor::focus`
> 触发（frame 3 单帧约 5.2 s）。改为单次线性遍历后，所有场景关闭 ~95–112 ms，
> 5MB 启动 ~942–962 ms、settle 工作集 ~119–120 MiB，**性能 gate 全部达标**。

## 根因与修复

- 诊断方法：release 插桩显示 `on_exit`/`Shell` 字段释放均 < 1 ms；长尾发生在
  `update` 的 `self.focus` 分支，`editor::focus` 内部的 `widget_ranges()` 用时
  5.0 s（`table_model::tables` 仅约 6 ms）。
- `widget_ranges()` 原先对 `block_segments()` 的每个块分别调用
  `char_index(text, byte)`；块级文档有 31,700 块，每次全量数中文字符，成本
  随文档长度二次增长，窗口拿到焦点时正好卡住消息循环，表现为 WM_CLOSE 后
  5–6 s 才退出。
- 修复：合并块与表格单元格字节区间，按起点排序后用一次线性字符游标换算为
  字符区间（`editor/view.rs::widget_ranges`）；行为不变，仅消除二次复杂度。
- 修复前对比：块视图首版（`develop@3bf0e58` + Phase 3 工作树）plain 5MB
  启动 993.9 ms、settle 98.8 MiB，但关闭 1 s settle 后 4.6 s（5 s settle
  690 ms）。

## 复测结果（n=7，SettleMs=1000）

- 二进制：release `sodamd.exe`，SHA-256 `f51a687e9a62d8d3a04d476c721e40a1c852964155cf832bb5828bd546c34212`
- 语料：seed `20261223`；49/49 样本有效，0 强杀

| 场景 | 启动 ms | ready WS MiB | settle WS MiB | 峰值 WS MiB | 关闭 ms（中位） |
|---|---:|---:|---:|---:|---:|
| empty | 253.4 [235.1, 282.9] | 66.9 | 69.6 | 69.6 | 95 |
| file-100kb | 288.5 [268.1, 363.2] | 75.3 | 100.9 | 100.9 | 99 |
| file-1mb | 426.0 [389.5, 458.9] | 79.4 | 105.0 | 106.1 | 110 |
| file-2.5mb | 609.6 [596.5, 641.5] | 87.4 | 109.6 | 112.0 | 108 |
| file-5mb | 942.3 [926.9, 1004.7] | 99.0 | 120.1 | 126.0 | 104 |
| **file-plain-5mb** | **961.9 [947.7, 1046.0]** | **97.4** | **119.2** | **124.0** | **112** |
| dir-1000 | 269.2 [243.8, 345.0] | 67.8 | 81.5 | 82.2 | 110 |

**Gate 判定**（首轮目标：5MB 启动 ≤1.2 s、settle ≤150 MiB、关闭 ≤200 ms）：
- `file-plain-5mb`：启动 961.9 ms、settle 119.2 MiB、关闭 112 ms — 全部达标。
- `file-5mb`：启动 942.3 ms、settle 120.1 MiB、关闭 104 ms — 全部达标。
- 相对块视图前：plain 5MB 从 7/7 启动超时 → 961.9 ms；内存与关闭同量级。
- 与上一份块视图报告相比，close 由 4.6 s / 6.4 s 降至 112 ms / 104 ms；
  settle 工作集小幅升至约 120 MiB（仍在目标内）。

## 证据与限制

- [startup-samples.csv](data/2026-12-27-block-view-close-fix-startup-samples.csv)
- [summary.json](data/2026-12-27-block-view-close-fix-summary.json) / [summary.md](data/2026-12-27-block-view-close-fix-summary.md)
- 上一轮报告：[2026-12-27-block-view-migration.md](2026-12-27-block-view-migration.md)（保留为修复前记录）
- 单机、桌面会话、未清 OS 缓存；未覆盖输入延迟、滚动帧率、真实 IME；未在 CI 设性能门槛。
