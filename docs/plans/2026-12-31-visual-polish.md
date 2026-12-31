# 界面视觉优化计划（2026-12-31）

分支：`feat/visual-polish`（从 `origin/develop` 切出）。本文是该分支的目标、指标与分批路线；现状以当前代码与 `docs/HANDOFF.md` 为准。

## 1. 背景与问题陈述

当前界面功能完整，但元素之间的协调性不足：

- **颜色**：对比度已由 `crates/theme` 的 WCAG 测试守住，但部分生成主题的整体搭配仍显零散（P2）。
- **字体**：字体族与字号刻度已有 token（Inter / Noto Sans SC / JetBrains Mono），需防止新增控件绕开刻度。
- **布局**：间距有 4pt 刻度，但圆角、控件尺寸仍有写死的字面量，同类控件的形状与大小不一致。
- **交互**：个别可点击控件小于 `hit_min`，悬停/按下反馈在各控件之间不完全统一。

## 2. 参考标准

- Material Design 3：形状刻度（extra-small → small → medium → large）、状态层（hover/pressed）、对比度要求。
- Apple Human Interface Guidelines：对齐、间距节奏、控件最小点击区域、清晰的视觉层级。
- WCAG 2.1 AA：文本对比度 ≥ 4.5:1，图形与控件边界 ≥ 3:1。

## 3. 目标与可量化指标

| 维度 | 指标 | 守护方式 |
|---|---|---|
| 对比度 | 所有预设文本 ≥ 4.5:1，图形 ≥ 3:1，只升不降 | `crates/theme` 的 token 测试（覆盖全部 34 个预设） |
| 间距 | 只用 4pt 刻度 token（`space_xs..xl` = 4/8/12/16/24） | 代码评审 |
| 圆角 | 只用 token 刻度：`radius_xs` 4 → `small` 6 → `medium` 8 → `large` 10 → `paper` 12 | 主题测试断言刻度单调 |
| 点击区域 | 可点击控件 ≥ `hit_min`（28px） | 代码评审 + 测试断言 `hit_min <= statusbar_height` |
| 字体 | 只用内嵌字体族与 `Typography` 字号刻度 | 代码评审 |
| 动效 | 只用 `Motion` token | 代码评审 |

> 桌面指针场景取 28px：HIG 的 44pt 与 MD 的 48dp 针对触屏；本应用面向鼠标与键盘，28px 兼顾信息密度与可点击性。

## 4. 审计结果

圆角写死 `Rounding::same(4.0)`（应走 `radius_xs`）：

- `crates/app/src/bin/sodamd/editor/decorations.rs`：行内代码底、代码块复制按钮、代码块语言 chip（两处）。
- `crates/app/src/bin/sodamd/widgets.rs`：标签页关闭按钮悬停底。

点击区域不足（24×24 < `hit_min` 28）：

- `crates/app/src/bin/sodamd/main.rs`：状态栏的侧栏开关与主题切换按钮。

刻意保留：1–3px 宽指示条的半宽圆角、`icons.rs` 里的图标几何、测试代码里的字面量。

## 5. 优先级

- **P0**（本批）：对比度（已有守卫）、间距、对齐、圆角与点击区域一致性。
- **P1**：菜单、对话框、侧栏的间距与对齐复查；悬停/按下状态过渡统一。
- **P2**：生成主题的协调性微调；图标线宽统一。

## 6. 用户反馈评估流程

1. 每批交付前后对照截图（Light / Dark 各一张）。
2. 评审者按 1–5 分填写：协调性、可读性、对齐、交互流畅度。
3. 汇总低分项，决定下一批的范围与优先级。

## 7. 验证方式

- 四道门禁：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo build --workspace`。
- 实机截图：用 `SODAMD_CONFIG_DIR` 指向临时目录启动，Light / Dark 各截一张。
