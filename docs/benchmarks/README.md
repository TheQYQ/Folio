# Folio 性能基线

本目录保存可复核的性能基线报告与极小体积的原始证据；生成语料、进程内存快照和大型临时文件一律不提交到仓库。
早期报告写于项目更名之前，报告标题与正文中的 ColaMD / SodaMD 是当时的名称，按历史记录保留。

| 日期 | 报告 | 被测版本 / profile | 原始证据 |
|---|---|---|---|
| 2026-12-23 | [ColaMD Windows 启动与内存初版基线](2026-12-23-baseline.md) | 0.3.1 / `2075f58` / debug | [startup CSV](data/2026-12-23-startup-samples.csv) · [summary JSON](data/2026-12-23-summary.json) |
| 2026-12-23 | [release 启动、5MB 根因与干净关闭快路径](2026-12-23-release-profile.md) | 0.3.1 / `8ed8e1d` / release | [startup CSV](data/2026-12-23-release-startup-samples.csv)、[closefast CSV](data/2026-12-23-closefast-startup-samples.csv) · [summary JSON](data/2026-12-23-release-summary.json) · [关闭 A/B](data/2026-12-23-close-ab.txt) |
| 2026-12-24 | [分段视口虚拟化：5MB 启动、内存与关闭](2026-12-24-viewport-virtualization.md) | 0.3.1 / `perf/viewport-virtualization`（基于 `5bb1b28`）/ release | [startup CSV](data/2026-12-24-viewport-startup-samples.csv) · [summary JSON](data/2026-12-24-viewport-summary.json) · [A/B CSV](data/2026-12-24-viewport-ab.csv) · [A/B 说明](data/2026-12-24-viewport-ab.txt) |
| 2026-12-24 | [视口虚拟化后的 P1 启动重绘复核](2026-12-24-p1-recheck.md) | 0.3.1 / `perf/next-round`（基于 `52a351c`，临时 trace release，仅用于帧结构）/ release | [逐帧 CSV](data/2026-12-24-p1-recheck-frames.csv) |
| 2026-12-27 | [纯正文 5MB 启动基线与表格对照](2026-12-27-plain-editor-baseline.md) | 0.4.1 / `develop@5fd9e80` / release | [startup CSV](data/2026-12-27-plain-editor-startup-samples.csv) · [summary JSON](data/2026-12-27-plain-editor-summary.json) · [summary MD](data/2026-12-27-plain-editor-summary.md) |
| 2026-12-27 | [全文档块视图后的 5MB 启动/内存/关闭基线](2026-12-27-block-view-migration.md) | 0.4.1 / `develop@50f0358` + Phase 3 块视图 | [startup CSV](data/2026-12-27-block-view-startup-samples.csv) · [summary JSON](data/2026-12-27-block-view-summary.json) · [summary MD](data/2026-12-27-block-view-summary.md) |
| 2026-12-27 | [块视图关闭延迟修复与 5MB gate 复测](2026-12-27-block-view-close-fix.md) | 0.4.1 / `develop@3bf0e58` + widget_ranges 线性化 | [startup CSV](data/2026-12-27-block-view-close-fix-startup-samples.csv) · [summary JSON](data/2026-12-27-block-view-close-fix-summary.json) · [summary MD](data/2026-12-27-block-view-close-fix-summary.md) |
| 2026-12-31 | [复杂文档 egui 帧基线（表格/图片/公式/混合大文档）](2026-12-31-complex-doc-baseline.md) | 0.5.1 / `perf/complex-doc-baseline`（基于 `bb1fd13`）/ release | [主数据 CSV](data/2026-12-31-complex-doc-samples.csv) · [summary JSON](data/2026-12-31-complex-doc-summary.json) · [summary MD](data/2026-12-31-complex-doc-summary.md) · [重复 clean CSV](data/2026-12-31-complex-doc-repeat-clean.csv) · [纯正文参照](data/2026-12-31-complex-doc-plain-reference.txt) |
| 2026-12-31 | [复杂文档编辑/滚动优化复测](2026-12-31-complex-doc-optimized.md) | 0.5.1 / `perf/complex-doc-hotpaths@3d209c2`（基于 `601da01`）/ release | [优化前 CSV](data/2026-12-31-complex-doc-optimized-before.csv) · [优化后 CSV](data/2026-12-31-complex-doc-optimized-after.csv) |

## 约定

- 新增基线追加带日期的新报告和新数据文件，不改写历史报告里的数字；若更换语料 seed、脚本逻辑、二进制或设备，必须在报告中注明，不能直接与旧数字比较。
- 报告里的耗时均为毫秒（ms），内存均为 MiB（1048576 字节）；范围写作 `[最小, 最大]`，样本数写作 `n`。样本不足、指标未测到或口径不覆盖时直接写“未测”，不估算、不补造。
- 测量方法、参数、退出码与安全边界见 [scripts/bench/README.md](../../scripts/bench/README.md)。基线二进制必须先复制到仓库外临时目录再测，并记录 SHA-256。
