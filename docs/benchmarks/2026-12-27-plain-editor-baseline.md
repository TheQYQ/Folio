# 纯正文 5MB 启动基线与表格对照（2026-12-27）

> **结论**：release 二进制打开含表格文档的场景全部有效（5MB 中位 972.8 ms）；
> 新增的无表格 5MB 对照文档（`file-plain-5mb`）在 7/7 个样本中均未能在 30 s
> 内显示主窗口，被脚本强制结束。这确认了“非表格大文档仍走整页 `text_view`”
> 是当前未解决的主场景性能缺口，Phase 3 全文档块级虚拟化的 gate 尚未通过。

## 被测二进制与语料

- 源码：`develop@5fd9e80`（含 Phase 1/2/4/5/6、Phase 3 切片与 blocks 原型）
- profile：release（`lto = "fat"`, `codegen-units = 1`, `strip = "debuginfo"`）
- 二进制：`sodamd.exe`，28,416,000 B，SHA-256 `0d0394765ab47e5fbae8c20bfa214a52eb64b946b02d8c1a990a642ca91643b4`
- 语料：`scripts/bench/New-BenchCorpus.ps1`，seed `20261223`，5 个精确大小文件 + 1000 个笔记目录
  - `files/bench-plain-5mb.md`：5,242,880 B，SHA-256 `39a0eb70b0d4203223430e66baba1d763d164eb173c1597d9413f3dd2be314ed`（同模板、无表格块）
  - `files/bench-5mb.md`：5,242,880 B，SHA-256 `ab1669d3f7da922a48ec8fa9f082c1c670e97e22fe5200d1d78f752c0bc6f44e`
  - 其余文件哈希见复制进仓库的 `manifest` 对应的生成日志；生成器在写盘后校验目标字节数。
- 方法：`Measure-SodamdStartup.ps1 -Samples 7 -Warmup 1 -SettleMs 1000 -TimeoutMs 30000 -CloseTimeoutMs 20000`，
  每个样本使用独立临时 `SODAMD_CONFIG_DIR`、新进程；Windows 11 桌面会话，单机测量。

## 结果（中位数 [最小, 最大]，n=7）

| 场景 | 启动 ms | ready WS MiB | settle WS MiB | 峰值 WS MiB | 关闭 ms（中位数） | 关闭方式 |
|---|---:|---:|---:|---:|---:|---|
| empty | 260.5 [236.7, 287.6] | 66.8 [66.7, 66.8] | 69.4 [69.3, 69.5] | 69.4 [69.3, 69.5] | 93.0 | WM_CLOSE |
| file-100kb | 289.2 [264.4, 295.6] | 76.6 [76.4, 76.7] | 104.8 [104.5, 105.0] | 106.2 [106.1, 106.5] | 106.0 | WM_CLOSE |
| file-1mb | 420.3 [381.6, 426.4] | 80.7 [80.2, 80.9] | 104.9 [104.3, 108.4] | 107.2 [106.9, 108.4] | 97.0 | WM_CLOSE |
| file-2.5mb | 610.8 [600.8, 632.2] | 87.3 [87.2, 87.5] | 108.7 [108.5, 109.5] | 113.6 [113.4, 114.0] | 103.0 | WM_CLOSE |
| file-5mb | 972.8 [958.1, 1002.3] | 99.5 [99.3, 99.6] | 102.1 [101.2, 102.6] | 107.2 [107.1, 107.7] | 1295.0 | WM_CLOSE |
| file-plain-5mb | **7/7 超时（30 s 内无可见窗口，脚本强制结束）** | - | - | - | - | force-killed-own-no-window |
| dir-1000 | 251.7 [239.8, 274.8] | 67.7 [67.6, 67.7] | 81.3 [80.9, 81.5] | 81.9 [81.8, 82.1] | 99.0 | WM_CLOSE |

`file-5mb` 的关闭中位数 1295 ms 明显高于 2026-12-24 报告的约 102 ms（单机口径和
样本噪声不同，也不能排除后续改动带来的回退）；本报告只记录本次运行，不把它当作
已解释的回归，建议后续单独做 5MB 关闭 A/B 复核。其余场景关闭中位数约 93–106 ms。

## 证据

- [startup-samples.csv](data/2026-12-27-plain-editor-startup-samples.csv)（原始 56 行样本，含 7 个 plain 超时/强杀记录）
- [summary.json](data/2026-12-27-plain-editor-summary.json) / [summary.md](data/2026-12-27-plain-editor-summary.md)

## 解释与限制

- 表格 5MB 文档仍由分段视口虚拟化覆盖，启动 ~1 s、settle 工作集 ~102 MiB、关闭 ~0.1 s；与 2026-12-24 报告同量级，但本次使用新二进制与新增 plain 场景，不能直接改写历史数字。
- 无表格 5MB 文档尚未进入分段视图，首帧需要在整页 `TextEdit` 上完成全量 spans/layout；30 s 内没有可见窗口（脚本会强制结束自己的子进程，不影响其他进程）。
- 单机、桌面会话、7 个样本，未测输入延迟/滚动帧率/冷缓存；这些数字只作为 Phase 3 迁移前后对比的基线，不是跨机器门槛。
- 本次未把该场景纳入 CI；后续 Phase 3 迁移应至少让 `file-plain-5mb` 通过同一脚本的 30 s 启动与 20 s 关闭门限，再评估是否进一步收紧目标。
