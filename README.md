# SodaMD

[![CI](https://github.com/TheQYQ/SodaMD/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/TheQYQ/SodaMD/actions/workflows/ci.yml)
[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](LICENSE)

**简体中文** | [English](README.en.md)

SodaMD 是一款 Typora 风格的桌面所见即所得 Markdown 编辑器，完全使用 Rust 编写。
界面基于 [egui](https://github.com/emilk/egui) 0.29 + eframe（`crates/app/src/bin/sodamd/`），
不包含 Chromium 或 Electron，也不引入 GPL 依赖。

## 功能特性

- **所见即所得 Markdown 编辑**：隐藏行内标记、语法着色代码块（复制按钮、可点击的语言标签）、
  表格网格编辑与表格工具栏、可点击的任务列表复选框、GFM 提示块（`> [!NOTE]` 等）、YAML front matter 卡片、
  图片预览（菜单、Ctrl+V / Shift+Insert 或拖入的本地图片存到同级 `<文件名>.assets/`），
  以及把未引用图片移入 `<文件名>.assets/.sodamd-trash/` 的清理入口（移动而非删除），
  以及支持行内与展示公式的 TeX 排版：内置 TeX 子集包含矩阵、`cases`、`aligned`/`split` 等环境，
  `\overset`/`\phantom`/`\substack` 等常用命令，以及表格单元格内整行围栏的多行 `$$...$$` 展示公式；
  检测到本机 TeX Live 时优先用 TeX Live 渲染完整公式。
- **LaTeX / TeX Live（可选）**：不捆绑 TeX Live，自动检测 PATH、常见目录或设置中指定的可执行文件目录；
  Markdown 公式优先由 `latex` + `dvipng` 渲染并缓存，未安装或失败时回退内置子集。设置中可配置 TeX Live
  目录、公式导言区（加载 TeX Live 宏包/宏）与文档引擎；`.tex` 文件可在打开对话框、工作区树与搜索中使用，
  以纯文本源码编辑，通过 File 菜单 / 命令面板 / `Ctrl+Shift+L` 编译并在系统默认 PDF 查看器中预览，
  错误诊断与日志显示在应用内。HTML/PDF 导出也会内嵌 TeX Live 渲染的公式（无 TeX 时保留源码）。
- **专注写作**：源码模式、专注模式、打字机模式与只读模式；撤销/重做、查找替换，
  列表、任务和引用的 Enter 续写与悬挂缩进（表格渲染态单元格的续行也按同一规则对齐），以及编辑器右键菜单、选区浮动格式条
  （行内格式与列表/任务/引用转换）、行首 `/` 快捷插入块与输入定界符自动包裹选区。
- **工作区与导航**：可拖动排序的多标签页、多窗口、文件树、随滚动同步的文档大纲、命令面板（71 条命令）、
  跨文件搜索与替换（Regex、Match case、Whole word、Preserve case、NFC normalize 选项；预览、勾选文件或单条命中、保留原编码/BOM/换行、外部变更检测、按文件夹持久化的多步撤销栈）、版本历史、最近文件与拖放打开；
  正常退出后恢复已保存标签的顺序与活动标签、每标签光标/滚动位置、侧栏与查找栏状态（未命名文档不进入普通会话）。
- **导出与打印**：GFM HTML 导出跟随当前主题与排版设置（可将本地图片内嵌为 data URI 单文件）；A4 PDF 导出跟随当前主题配色与排版设置（字号/行高/内容宽度）、内嵌 Inter、Noto Sans SC、
  JetBrains Mono 与 Noto Emoji（文本可选中、可搜索），并在缺图/原始 HTML/脚注等无法完整呈现时给出提示；在 Windows 上还可交给系统打印。
- **可靠的本地编辑**：BOM / chardetng / UTF-8 编码探测与编码保真写回、LF/CRLF 切换、
  原子写、文件监听与外部修改检测、未保存更改提示、可选自动保存与崩溃恢复。
- **外观与语言**：32 个自动生成的编辑器主题预设，另有 Light / Dark 基础外观；
  支持 Ctrl+滚轮或快捷键缩放整个界面（50%–200%），可点击的状态栏徽章可切换换行符、重置缩放，
  界面支持中文/英文切换并记住选择。全部字体随应用内嵌（OFL）。
- **桌面窗口**：无边框窗口自绘标题栏按钮；Windows 上具备原生缩放边框、Aero Snap 与系统阴影。
- **Windows 安装包**：使用 Inno Setup 打包，可创建桌面快捷方式，并可选注册
  `.md` / `.markdown` 文件关联。

## 环境要求

- Rust stable（2024 edition，最低 Rust 1.98）
- 运行 GUI 需要桌面会话；Windows 是主要开发平台，CI 同时在 Ubuntu 与 Windows 上构建和测试
- 可选：本地安装的 TeX Live（用于 Markdown 公式的完整 LaTeX 宏包与 `.tex` 文档编译；不随应用分发）

## 构建与运行

```sh
cargo build --workspace
cargo run --bin sodamd                # 启动空编辑器
cargo run --bin sodamd -- README.md    # 启动时打开文件
cargo run --bin sodamd -- docs/        # 启动时打开文件夹作为工作区
```

## Windows 安装包

应用通过 [Inno Setup](https://jrsoftware.org/isinfo.php)（`packaging/windows/SodaMD.iss`）打包。
`.github/workflows/release.yml` 在完整 CI 通过后构建 `target/release/sodamd.exe`，
生成 `SodaMD-<version>-setup.exe`、`SodaMD-<version>-portable.zip` 与 `SHA256SUMS.txt`：

- 推送 `v*` 标签会发布 GitHub Release，并附上安装包、便携包与校验和；标签版本必须等于
  workspace 版本，且对应提交位于 `origin/main` 历史中。
- 手动触发 workflow 只上传名为 `SodaMD-windows-installer` 的构建产物（含安装包、便携包与校验和），不创建 Release。
- 便携包内的 `SodaMD.cmd` 会把 `SODAMD_CONFIG_DIR` 指向同目录的 `config`，把偏好、版本历史与恢复快照留在程序旁边；直接运行 `SodaMD.exe` 则使用常规的用户配置目录。
- 若仓库配置了 `WINDOWS_CERTIFICATE_BASE64` 与 `WINDOWS_CERTIFICATE_PASSWORD` secrets，工作流会用 `signtool` 对可执行文件与安装包签名并校验；未配置时跳过并记录未签名提示。

安装脚本默认安装到 `{autopf}\SodaMD`（Inno Setup 的标准管理员安装），
桌面快捷方式与 Markdown 文件关联均为可选项；文件关联写入当前用户注册表（`HKCU`）。
安装包面向 x64 兼容架构的 Windows，安装向导提供英文、简体中文与繁体中文，跟随系统显示语言；
升级安装时会清理旧版 ColaMD 的可执行文件、快捷方式与文件关联注册表项。

## 质量门禁

每次改动都必须在本地与 CI（`.github/workflows/ci.yml`）通过同样的四道门禁：

| 门禁 | 命令 |
|---|---|
| 格式 | `cargo fmt --all -- --check` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| 测试 | `cargo test --workspace` |
| 构建 | `cargo build --workspace` |

CI 还会运行 `--locked` 的 release 模式测试、以警告为错误的 rustdoc（`-D warnings`）、
MSRV 1.98 检查、未使用依赖检查（cargo-machete）、workflow 自检（actionlint）、
行覆盖率（≥ 76%）、`cargo audit` / `cargo deny` 依赖审计与许可检查，以及
Windows 安装包试构建。聚合检查 `CI gate` 是 `main` 的必需状态检查，并要求分支保持最新；
发布只会在同一套 CI 通过后执行。Dependabot 每周提依赖更新 PR，
`.github/workflows/audit.yml` 每日运行 RustSec 审计。

GFM 一致性由测试锁定：块树往返 672/672（100%），GFM HTML 导出通过 672/672（100%），
HTML 导出的断言下限为 672；两项都只升不降。

## 工作区

仓库根目录是单一的 Cargo workspace，`crates/` 下有六个 crate：

| Crate | 职责 |
|---|---|
| `sodamd-app` | 应用壳与 egui 编辑器：窗口、菜单、标签页、侧边栏、快捷键、主题接入、中英界面、PDF 导出与 TeX Live 集成 |
| `sodamd-document` | 块树模型（只供 GFM 一致性语料）、大纲、版本历史；块视图撤销/重做由 app 的 `DocumentHistory` 承担，source 模式使用 egui `TextEdit` undoer |
| `sodamd-markdown` | pulldown-cmark 解析/序列化、HTML 导出、GFM 一致性测试 |
| `sodamd-fs` | 编码探测、原子写、文件监听与目录操作 |
| `sodamd-theme` | 设计 token `Tokens` 与 build.rs 自动生成的主题预设 |
| `sodamd-config` | 设置持久化 |

依赖保持单向：`app` → 其余全部；`markdown` → `document`；
`fs` / `config` 尽量只依赖 std 与 serde。

## 项目布局

```text
.
├── assets/        # 内嵌字体（OFL 许可证与校验和）、图标、主题样式（32 个编辑器主题等）
├── crates/        # Cargo workspace 的六个成员
├── docs/          # 交接文档、文档索引、设计/实施计划、性能基线与示例
├── packaging/     # Windows 安装包的 Inno Setup 脚本
├── scripts/       # 性能基线语料生成与测量脚本
├── .github/       # CI、发布与审计工作流，Dependabot、issue/PR 模板
├── AGENTS.md      # 面向贡献者与编码代理的工作规范
├── CONTRIBUTING.md / SECURITY.md / CODE_OF_CONDUCT.md
├── CHANGELOG.md   # 变更记录
├── deny.toml / .cargo/ # 依赖审计与许可证策略
└── Cargo.toml     # workspace 定义
```

## 文档

- [docs/README.md](docs/README.md) — 文档总索引
- [docs/HANDOFF.md](docs/HANDOFF.md) — 项目状态、近期变更、已知限制与技术备忘
- [docs/HANDOFF_PROMPT.md](docs/HANDOFF_PROMPT.md) — 交接给新代理的提示词
- [docs/HANDOFF_MAINTAINABILITY.md](docs/HANDOFF_MAINTAINABILITY.md) — 可维护性观测与模块化重构交接（MI 基线、流程与后续候选）
- [docs/DOMAIN.md](docs/DOMAIN.md) — 领域语言、边界约定与核心不变量（DDD-lite 参考）
- [CI/CD 强化设计](docs/plans/2026-12-22-cicd-pipeline-design.md) / [实施计划](docs/plans/2026-12-22-cicd-pipeline.md) — 已完成的流水线设计与实施记录
- 性能基线：[debug 初版](docs/benchmarks/2026-12-23-baseline.md) · [release 根因与干净关闭](docs/benchmarks/2026-12-23-release-profile.md) · [分段视口虚拟化](docs/benchmarks/2026-12-24-viewport-virtualization.md) · [纯正文 5MB 基线](docs/benchmarks/2026-12-27-plain-editor-baseline.md) · [块视图迁移](docs/benchmarks/2026-12-27-block-view-migration.md) · [块视图关闭延迟修复](docs/benchmarks/2026-12-27-block-view-close-fix.md) · [复杂文档帧基准](docs/benchmarks/2026-12-31-complex-doc-baseline.md) · [复杂文档优化复测](docs/benchmarks/2026-12-31-complex-doc-optimized.md) — 启动耗时、工作集、关闭与复杂文档帧耗时；测量口径见 [scripts/bench/README.md](scripts/bench/README.md)
- [AGENTS.md](AGENTS.md) — 仓库约定，人类与 AI 代理均适用
- [CONTRIBUTING.md](CONTRIBUTING.md) — 开发环境与 Pull Request 流程
- [SECURITY.md](SECURITY.md) / [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) — 安全报告与行为准则
- [CHANGELOG.md](CHANGELOG.md) — 版本变更记录
- [assets/fonts/README.md](assets/fonts/README.md) — 内嵌字体来源、许可与 SHA-256 校验和

## 许可

本仓库采用 MITNC-1.0 许可，详见 [LICENSE](LICENSE)。
