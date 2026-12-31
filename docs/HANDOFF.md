# Folio Rust 重写 — 交接文档

> **日期**：2026-12-31
> **目标**：将 Electron + Vue + muya（~30k 行 TS）的 Markdown 编辑器用纯 Rust 重写
> **状态**：egui 0.29 + eframe 外壳为当前产品（iced 旧外壳已删除）；Phase 0-4 + UI 移植 + 现代编辑器套件完成。
> workspace 版本 0.6.0，许可 MITNC-1.0，6 个 crate；四道门禁全绿（794 项测试通过、13 项忽略）。
> **一致性基线**：GFM HTML 导出 672/672 = 100%（断言下限 672，只升不降）；块树往返 672/672 = 100%。
> **本次发布**：`v0.6.0`（2026-12-31 准备，合入 `main` 后打标签发布；发布流程见第二节）。

---

## 近期变更（2026-12-20 → 2026-12-31）

- **2026-12-31：工作台视觉层次统一。**
  - 侧栏“文件/大纲”与文档页签改为统一的文字 + 下划线语言，移除常驻卡片填充与边框；编辑纸面成为唯一悬浮容器，圆角收敛为 `8px` 并减弱阴影。通用设置/替换面板的分段控件保持原有胶囊样式。

- **2026-12-31：品牌配色统一。**
  - 默认 Light/Dark 的强调色家族由旧冰蓝切换为 Folio 图标石墨色（浅色 `#191C22`、深色 `#B8C1CE`），覆盖主按钮、选中态、焦点环与选区；自定义编辑器主题保留自身强调色。新增默认强调色与图标色板的回归测试。

- **2026-12-31：文档清理与引用同步。**
  - 按维护者确认移除已完成的 `docs/plans/` 目录（3 份已合并计划：`2026-12-22-cicd-pipeline-design.md`、`2026-12-22-cicd-pipeline.md`、`2026-12-31-visual-polish.md`）。
  - 同步 `docs/README.md`、`README.md`/`README.en.md`、`AGENTS.md`、`CONTRIBUTING.md`、`docs/HANDOFF_PROMPT.md` 与本文件架构说明；修复 `docs/benchmarks/README.md`、`2026-12-23-baseline.md`、`2026-12-31-complex-doc-baseline.md` 与 `scripts/bench/README.md` 中的死链与旧品牌/路径残留；将 `docs/HANDOFF_MAINTAINABILITY.md` 刷新至第 86 条观测快照（`e06e6e6`，project MI 46.25、行覆盖率 83.07%），未改动 `.maintainability/observations.jsonl` 或历史变更记录。

- **2026-12-31：产品体验与质量收尾批次（会话恢复、工作区替换、表格续行缩进、复杂文档性能、无障碍修复）。**
  - **会话恢复增强**：`Preferences` 新增可选 `session_tabs: Option<Vec<SessionTab>>`（路径、光标、滚动）与 `session_active`、侧栏面板/展开目录/根目录、查找栏状态（开关、查询/替换文本、替换行、当前索引）；旧 `session: Vec<String>` 继续镜像写入并在新字段缺失时回退，未命名标签与崩溃恢复快照语义不变；缺失/不可读路径跳过，光标/滚动钳制；启动首帧前恢复光标与焦点并抑制自动滚动覆盖已恢复偏移。实现位于 `crates/config/src/lib.rs`、`tabs.rs`、`main.rs`、`editor.rs`、`editor/view.rs`。
  - **工作区全局查找替换**：在现有文件夹后台搜索基础上新增 Replace 模式、按文件/单条命中选择、后台预览与替换、取消/过期结果丢弃；搜索/预览/替换/撤销共用 `crates/fs/src/replace.rs` 的逐字符 Unicode 小写折叠与非重叠匹配。支持 Regex（`regex-lite`；`$1`、`${name}`、`$$` 展开，支持跨行匹配，空匹配忽略；不支持 lookaround/反向引用/Unicode `\w`）、Match case、Whole word（Unicode 词边界）、Preserve case（全大写/全小写/标题式）、NFC normalize（规范等价匹配并写 NFC，关闭时保留原字节）；保留原编码/BOM/CRLF，原子写；按原字节指纹检测外部变更，跳过未保存的打开标签；文件夹搜索一次最多返回 200 条命中（跨文件总计），达到上限会显示截断提示，Replace All 仅作用于已列出的结果；备份与撤销记录按文件夹持久化到 `<配置目录>/replace-backups/<folder-hash>/`，撤销栈跨重启保留，冲突文件跳过并保留待重试。UI 在 `folder_replace.rs`，旧 `dialogs.rs` 文件夹搜索 UI 已移除，文件对话框底部操作栏固定、结果区独立滚动，文案在 `i18n.rs` 成对维护。
  - **表格单元格悬挂缩进**：`editor/table_grid.rs` 的已提交/渲染态单元格复用排版层悬挂缩进（列表、任务、引用续行按前缀宽度对齐；编辑态独立 `TextEdit` 保持原行为）；新增布局回归测试。
  - **复杂文档性能基线及优化**：新增忽略型基准 `editor/bench_complex.rs`（表格/图片/公式/混合大文档的 open/input/scroll/reflow），release 主测（合成 egui 帧，非真实窗口输入延迟）。基线见 [2026-12-31-complex-doc-baseline.md](benchmarks/2026-12-31-complex-doc-baseline.md)；随后 `perf/complex-doc-hotpaths` 为块视图加入按文档修订号失效的逐 item Markdown 解析缓存（`editor/markdown.rs`、`editor/view.rs`，整文档 seed + 结构变化回退），A/B 复测见 [2026-12-31-complex-doc-optimized.md](benchmarks/2026-12-31-complex-doc-optimized.md)：`mixed-large` input 中位 162.2→21.7ms（7.48×）、scroll p95 152.4→15.1ms（约 10×）；`table-dense` input 26.5→5.3ms；`formula-dense` input 4.6→1.8ms；open 与 reflow 基本持平。`mixed-large` 输入中位仍略高于 16.7ms 帧预算，冷打开与结构回退仍是后续热点。
  - **无障碍与纯键盘修复**：先完成 [accessibility-keyboard-2026-12-31.md](audits/accessibility-keyboard-2026-12-31.md)（14 条发现：Critical 1 / High 5 / Medium 5 / Low 3），随后 `fix/a11y-keyboard-focus` 落地第一批修复：F-01 模态/命令面板/设置/恢复对话框焦点作用域与关闭后归还编辑器焦点、背景快捷键屏蔽；F-03/F-04 自绘控件与文本输入可访问名称/角色/状态；F-05 统一焦点环与标签关闭按钮键盘可见；F-06 错误、导出、文件夹搜索与 LaTeX 状态播报；F-13 恢复对话框关闭按钮/Esc/初始焦点；并补模态焦点/背景惰性/live region 回归测试（F-14）。Medium/Low 其余发现（F-02/F-07/F-08/F-09/F-10/F-11/F-12 的完整清理）与 Narrator/NVDA 实机复核仍待后续。
  - **验证**：四道门禁全绿（fmt=0 / clippy=0 / test=0 / build=0）；workspace 793 passed / 13 ignored（app 564/11、config 15、document 55/1、fs 79、markdown 58/1、conformance 3、theme 19）；忽略项为手工 release 基准与需本机 TeX Live 的冒烟测试。另在隔离 `FOLIO_CONFIG_DIR` 的实机窗口验证：无参数重启恢复双标签顺序/活动标签/滚动位置、Outline 侧栏与 Find `needle`（1/2）；工作区替换验证 Replace Selected/Replace All、预览随替换文本刷新、保留大小写、跨重启 Undo Last Replace、无效正则错误、多行正则预览/替换/撤销、NFC 匹配/写入/撤销与 Whole word 预览；表格内 list/quote/task 续行对齐正常。无障碍改动以 headless 测试为主，未做 Narrator/NVDA 实测。

- **2026-12-28 → 2026-12-31：可维护性观测与模块化重构批次。**
  - **观测设施**：`.maintainability/collect_mi.py`（仅 Python 标准库）向 `observations.jsonl` 追加观测并生成 `MI_REPORT.md`；流程交接见 [HANDOFF_MAINTAINABILITY.md](HANDOFF_MAINTAINABILITY.md)。截至 2026-12-31 共 86 条观测：project MI 从 39.40 升至 46.25（最近三条 46.21 → 46.21 → 46.25），行覆盖率 83.07%，红模块 0、crate 依赖环 0，决策 `MODULARIZE_AND_DEVELOP`。
  - **等行为重构**：2026-12-28 至 2026-12-31 共 83 个 `refactor(...)` 提交（命令、编辑器、菜单、外壳、导出、数学公式与文件系统等模块的拆分/搬移），期间持续追加观测记录，共 86 条 `observations.jsonl`；公共 API 与行为不变。2026-12-30 增补菜单栏与 Edit 菜单渲染测试（`6e92ce1`）。
  - **文件监听修复**：`1254621` 让 `FileWatcher::drop` 对父目录与目标路径调用 `unwatch`，同步释放句柄；否则 Windows 上 notify 后端只在 drop 时通知服务线程停止，句柄可能短暂存活，紧接着重命名/删除被监听文件会因共享冲突失败。
  - **依赖审计配置**：`fd26af9` 在 `.cargo/audit.toml` 与 `deny.toml` 登记 `RUSTSEC-2026-0740`（zbus 4.4.0）和 `RUSTSEC-2026-0741`（zvariant 4.2.0）忽略项并写明原因：两者均经 `accesskit_unix` / `atspi-common` 仅进入 Linux 依赖图，修复版本需要升级 egui/accesskit 栈。
  - **验证（2026-12-31，`bb1fd13`）**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（749 通过、12 忽略）、`cargo build --workspace` 全部退出 0。

- **2026-12-28：软件渲染（WARP/QXL 云桌面）空闲 CPU 修复。**
  - **问题**：在无硬件 D3D12 适配器的 Windows 云桌面（本机 RuiJie QXL，wgpu 只枚举到 `Microsoft Basic Render Driver` CPU 适配器）上，光标闪烁的 `request_repaint_after` 使编辑器聚焦后每 0.5s 重绘整窗；WARP 下每次重绘约 100–180ms CPU，空闲 CPU 达 600–1000ms/s，滚动/缩放堆积帧队列而卡顿。
  - **改动**：`main.rs` 新增 `software_renderer()`（启动前枚举 `Backends::PRIMARY`，全部为 `DeviceType::Cpu` 才为真；app 创建闭包里再用 `cc.wgpu_render_state` 复核），软件渲染下 `NativeOptions.dithering = false`，并以 `style::Motion::REDUCED` 安装亮/暗样式；`style.rs` 新增 `Motion`/`install_with`/`style_with`，`reduced` 时 `visuals.text_cursor.blink = false`、`animation_time = 0.0`（硬件 GPU 路径保持 `Motion::default()` 不变）。
  - **实测（本机 release，隔离 `FOLIO_CONFIG_DIR`）**：聚焦空闲 CPU 600–1000→0 ms/s；滚动后静置 0 ms/s；20 格滚轮总墙钟 3237→2703 ms、CPU 5125→4406 ms（单帧 WARP 填充仍约 220ms，面积相关，代码层不可绕过）。新增回归测试 `style::tests::reduced_motion_disables_caret_blink_and_transitions`。
  - **验证**：四道门禁 `fmt=0 clippy=0 test=0 build=0`；workspace `747 passed / 12 ignored`（app 541/10）。

- **2026-12-28：完整 LaTeX/TeX Live 集成（公式与 `.tex` 文档）。**
  - **TeX Live 工具层**：新增 `crates/app/src/bin/folio/tex/`——`tools` 检测 PATH / 设置目录 / 常见目录中的 `latex`、`dvipng`、`latexmk`、`pdflatex`、`xelatex`、`lualatex`；`process` 不经过 shell，超时终止并避免 Windows 控制台窗口；`cache` 管理 `<config>/latex-cache` 与 256 MiB 上限；`formula` 用 12bp `standalone` 包装 + `latex` + `dvipng` 600 DPI 透明 PNG 与 TeX log 指标换算 em；`document` 把当前缓冲区快照到 `<config>/latex-cache/build` 并以文档目录为 cwd 编译（相对 `\input` 可用），`latexmk` 优先，引擎按魔法注释/设置/导言区启发式选择，`-file-line-error` 解析诊断；`service` 以单工作线程队列、pending 去重、纹理 LRU 与 epoch 失效管理异步公式。
  - **编辑器与表格**：`MathItem` 增加已着色纹理图片项；`view.rs`/`table_grid.rs` 透传 `TexService`，TeX Live 结果到达前/无工具/失败时回退内置 TeX 子集，保留 reveal、reserve、表格跨行公式与选区映射；`FormulaCache` 以 tex epoch 失效。
  - **导出**：HTML 独立文档导出接入可选数学回调，生成 `data:image/png` 公式图片、`alt` 与基线样式，GFM/CommonMark 路径保持不启用数学，HTML 导出改到后台线程；PDF 导出增加 `Inline::Math`、公式图片 XObject、行内基线/行高与 display 居中，失败时保留源文本并在 `PdfReport` 记录计数。
  - **`.tex` 文档**：打开/另存为/工作区树/文件夹搜索支持 `.tex`；以纯文本源码模式编辑（不套 Markdown 渲染）；新增 `Command::CompileLatex`（File 菜单/命令面板/`Ctrl+Shift+L`），后台编译后显示诊断/日志模态对话框，支持重新编译/打开日志/打开 PDF，成功后调用系统默认 PDF 查看器；不新增 `.tex` 系统文件关联。
  - **设置与安全**：`Preferences` 新增 `latex_enabled`、`texlive_bin_dir`、`latex_preamble`、`latex_document_engine`（旧 JSON 兼容），设置面板增加 TeX Live 区块与状态；公式编译使用 `-no-shell-escape` 与 `openin_any=p`/`openout_any=p`/`shell_escape=f`，文档编译默认 `-no-shell-escape`；不捆绑 TeX Live、不新增 Rust crate 或依赖。
  - **验证与测试**：workspace `746 passed / 12 ignored`（app 540/10、config 12、document 55/1、fs 60、markdown 58/1、conformance 3、theme 18）；四道门禁 `fmt=0 clippy=0 test=0 build=0`，覆盖率 81.59%（≥76%），GFM HTML/块树仍 672/672；新增真实 TeX Live 2025 忽略型冒烟（公式 PNG/指标、`.tex` 文档含 `\input`、PDF/HTML 公式导出、异步 worker 纹理），并用隔离 `FOLIO_CONFIG_DIR` 实机窗口截图验证公式渲染、表格跨行公式与失败文档编译诊断对话框（`Ctrl+Shift+L` 快捷键已核对）。成功编译后的系统 PDF 查看器弹出未做自动化断言。

- **2026-12-27：表格跨行展示公式、LaTeX 子集扩展与 0.5.1。**
  - **表格单元格跨行公式**：修复 `math_source` 对被 span sweep 裁掉尾部换行的围栏 `$$...$$` 的闭合识别；`cell_text` 允许整行围栏的连续多行展示公式（来自 `<br>` 解码的 `\n`），按源行拆分 `layout::Reserve`（首行承担公式高度，后续行折叠为零高度）；`cell_job` 不再对零宽多行 reserve 做跨行合并/探测，`cell_row_baseline` 忽略零高度行。行内 `$...$` 跨行、非围栏、空白行/Markdown 块级行介入及解析失败仍保留源码回退。
  - **LaTeX 子集扩展**：新增 `\overset`/`\underset`/`\stackrel`、`\phantom`/`\hphantom`/`\vphantom`、`\smash`（含 `[t]`/`[b]`）、`\substack`；新增 `\dots`/`\lnot`/`\gets`/`\mid`/`\colon`/`\dfrac` 别名与 `\textrm`/`\textnormal`/`\textbf`/`\textit`/`\texttt` 文本包装；`split`/`flalign`/`flalign*` 按 `Aligned` 对齐。复用现有 `Measured`/`Text` 布局与字体，不新增依赖或字形。
  - **验证与测试**：新增 7 项测试（表格 5 项、数学 2 项），覆盖跨行公式渲染/高度折叠/回退/reveal/`<br>` 往返与历史映射、新命令/环境解析与布局；workspace `705 passed / 7 ignored`（app 501/5、config 12、document 55/1、fs 60、markdown 56/1、conformance 3、theme 18）；四道门禁 `fmt=0 clippy=0 test=0 build=0`，覆盖率 81.76%（≥76%），GFM HTML 672/672、块树往返 672/672。
  - **重启持久化**：按已接受风险写入本节与已知限制，不做新 VM/ISO 验证；标准 Inno Setup 文件安装 + HKCU 关联，无服务/驱动/开机启动；可选真机冒烟流程见下。
  - **发布**：PR #270 通过全部 CI 检查后合并入 `main`；`v0.5.1` 标签触发 `release.yml` 成功，GitHub Release 包含 `Folio-0.5.1-setup.exe`、`Folio-0.5.1-portable.zip` 与 `SHA256SUMS.txt`。

- **2026-12-27：记录任务收尾与 0.5.0 发布。**
  - **Windows 安装验证**：在全新 Windows 11 Enterprise build 26100 Windows Sandbox 中验证 0.4.1 干净安装→卸载（程序目录、桌面/开始菜单快捷方式、`Folio.Markdown` 关联、`.md/.markdown` 默认处理与卸载注册表项全部清理），并预置旧 ColaMD 可执行文件/快捷方式/注册表项验证升级清理；另验证 0.4.0→0.4.1 覆盖安装（DisplayVersion 更新、快捷方式不重复、文件关联保持）后卸载清理。测试脚本与日志在仓库外临时目录。
  - **窗口**：用 computer-use 在真实窗口把 Folio 标题栏空白区拖到屏幕左缘，窗口吸附到左半屏（窗口矩形 `0,0,960,1032`）；DWM 系统阴影仍由系统绘制，不做截图硬门禁。
  - **功能与修复**：PDF 导出 `PdfStyle` 跟随编辑器字号/行高/内容宽度（默认设置保持原布局）；大纲识别引用块/列表容器内 Setext 标题；表格单元格按 widget 缓存解析后的 Markdown spans；支持 `Shift+Insert` 纯图片粘贴，撤销插入把 `.assets` 副本移入隔离区、重做恢复；极窄页面限制边距并在悬挂缩进放不下时回退到不悬挂布局；表格解析支持无管道表体行与列表项更深缩进，并在标题/分隔线/主题分隔线处结束。
  - **一致性与重构**：新增 `to_html_commonmark`；GFM 语料按章节启用扩展（仅 `(extension)` 章节用 GFM），HTML 导出一致性提升到 672/672 并锁定 672；`GridState` 重命名为 `EditorState`；删除页面 WYSIWYG 遗留的表格几何夹具和 `blocks.rs` 过期注释/`allow(dead_code)`。
  - **性能测试方法**：新增忽略型基准 `bench_plain_editing_frames`（1MB/5MB 纯文本在块视图下的 open / 连续输入 / 滚动 CPU 侧帧耗时，输出中位与 p95）并在 `scripts/bench/README.md` 记录公平比较方法；GPU 合成与真实输入延迟仍不设 CI 墙钟门槛。
  - **发布**：PR #268 通过全部 CI 检查后合并入 `main`；`v0.5.0` 标签触发 `release.yml` 成功，GitHub Release 包含 `Folio-0.5.0-setup.exe`、`Folio-0.5.0-portable.zip` 与 `SHA256SUMS.txt`。
  - **验证**：四道门禁 `fmt=0 clippy=0 test=0 build=0`；workspace 698 passed / 7 ignored（app 494/5、config 12、document 55/1、fs 60、markdown 56/1、conformance 3、theme 18）。代码签名与 SmartScreen 仍需外部证书条件。

- **2026-12-27：真实窗口自动化交互回归（Windows PowerShell + Win32）。**
  - computer-use 权限代理超时不再阻塞实机验证：改用 PowerShell/WinForms `SendKeys`/剪贴板 + Win32 `SetCursorPos`/`mouse_event` + 原生窗口截图，全部在隔离 `FOLIO_CONFIG_DIR` 与临时文档上执行，不写真实偏好。
  - **跨块鼠标拖选**：真实窗口从第一段拖到第二段，Ctrl+C 得到 56 字符 `alpha first paragraph line.\n\nbeta second paragraph line.`；截图确认两段同时高亮且浮动格式条出现。
  - **选区工具条**：鼠标点击格式条的 B 后文档写为 `**alpha first paragraph line.\n\nbeta second paragraph line.**`（跨块包裹），Ctrl+Z 后全文与原文逐字符一致。
  - **微软拼音 IME**：逐键输入 `nihao`，截到组合串 `ni'hao` 与候选窗 `1 你好`；空格提交后文档/剪贴板插入 `你好`（长度 90→92），未残留拼音；另一次验证中 IME 候选栏也证明拼音输入处于真实激活状态。
  - **HTML 导出**：Ctrl+Shift+E 经原生保存对话框导出成功（2734 bytes），含 `<strong>beta</strong>`、标题、内联样式与 CSP；默认 Light `--bg: rgb(255,255,255)`；以 Dracula + 18px/1.6/700px 配置启动后导出 `--bg: rgb(40,42,54)`/`--fg: rgb(248,248,242)`/`--accent: rgb(189,147,249)`、`max-width: 700px`、`font-size: 18.0px`、`line-height: 1.60`。
  - **PDF 导出**：Ctrl+Shift+P 命令面板粘贴 `pdf` 触发导出，原生保存对话框生成 Dracula `%PDF-1.3`（8839 bytes）；解压内容流可见背景填充 `0.15686275 0.16470589 0.21176471 rg`（rgb(40,42,54)）。
  - 自动化脚本与截图位于系统临时目录，未进入仓库；用户已在另一台 Windows 电脑确认安装成功（2026-12-27）；仍未验证干净 VM 卸载/重启升级与证书签名/SmartScreen。四道门禁不受影响（`fmt=0 clippy=0 test=0 build=0`，696 passed / 6 ignored）。

- **2026-12-27：GitHub release dry-run 通过（含产物核验）。**
  - 手动触发 `release.yml`（`version=0.4.1`）最终 run `52084144481`（`develop@6da28f2`）全部 job 成功（Verify 全部、`CI gate`、`Windows installer`）；期间修复两处工作流问题：Inno Setup 固定 choco 6.4.0 与 runner 预装 6.7.1 冲突（改为优先使用预装 `ISCC.exe`，文件版本资源不可靠不再读 `ProductVersion`，缺失时回退 choco 6.4.0）；`SHA256SUMS.txt` 原为 CRLF 导致 Git Bash/Unix `sha256sum -c` 找不到带 `\r` 的文件名（改为 .NET `WriteAllText` 写 ASCII + LF）。
  - **产物核验**：下载 artifact `Folio-windows-installer`（zip SHA-256 `68291028…`）解压后 `sha256sum -c SHA256SUMS.txt` 两个文件均 `OK`：`Folio-0.4.1-setup.exe`（SHA-256 `7436d34cba9955a0c9e338c281918c02d33d16bec594f792613b12d1695db3a0`，13,151,766 bytes）与 `Folio-0.4.1-portable.zip`（`6608f289dadcd8a89878f04f0e6464151db7ec994b4463f69ebeeea3d873c32c`，15,287,101 bytes）；便携包含 `Folio.exe`、`Folio.cmd`（`FOLIO_CONFIG_DIR=%~dp0config`）、`README.txt`、`LICENSE`。签名步骤因未配置 `WINDOWS_CERTIFICATE_BASE64`/`WINDOWS_CERTIFICATE_PASSWORD` 跳过并输出提示；`workflow_dispatch` 未创建或修改 GitHub Release（v0.4.1 仍为 2026-12-26 的两项旧附件）。
  - **用户验证**：2026-12-27 用户在另一台 Windows 电脑确认安装成功。**未验证**：卸载流程、干净 VM 重启/升级与配置证书后的签名/SmartScreen 验证（需外部条件）。四道门禁 `fmt=0 clippy=0 test=0 build=0`；actionlint 退出码 0；workspace 696 passed / 6 ignored。

- **2026-12-27：跨块选区剪贴板平台事件修复（实机验证）。**
  - `egui-winit` 把 Ctrl+C/X/V 映射为 `Event::Copy`/`Event::Cut`/`Event::Paste` 而不发送 `Key::C/X/V`；此前 `Shell::handle_block_selection_keys` 只匹配合成 Key 事件，真机对跨块选区按 Ctrl+C/X/V 无效。现改为消费平台事件，粘贴与 `paste_clipboard` 共用 `Shell::paste_text_at`（保留 URL 自动链接与 source 模式差异）；新增 golden 测试 `cross_block_selection_copy_and_paste_use_platform_events`，Cut 测试改用 `Event::Cut`。
  - **实机**（Windows debug，隔离 `FOLIO_CONFIG_DIR`，临时文档含标题/段落/列表）：点击正文 → Ctrl+A 显示跨块选区与浮动格式条；Ctrl+C 剪贴板得到 90 字符完整原文（与文件 LF 内容一致）；Ctrl+X → Ctrl+V → Ctrl+A → Ctrl+C 往返一致（`CUT_MATCH=True`、`ROUNDTRIP_MATCH=True`）。
  - **验证**：workspace 测试 696 passed / 6 ignored（app 493、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）；四道门禁 `fmt=0 clippy=0 test=0 build=0`。

- **2026-12-27：旧整页 WYSIWYG 代码清理（Phase 3 收尾）。**
  - `text_view` 的非 source 路径已全部删除：直接渲染 plain `TextEdit`（空 spans、无图片/公式/表格排版/块装饰/任务框与代码块控件），源模式用 `job_revealing` + `dim_outside` 保持专注模式；删除 `store_reparsed_spans`、`CachedSpans.text`、页面级 `image_cache`/`formula_cache` 与 `ImageCache/FormulaCache.revision`；`align_tables`/`column_alignments`/`line_text` 降为 `#[cfg(test)]` 表格几何夹具。编译/clippy/测试无异常，行为测试 695 项全过。
  - 仍保留的 source 页面路径是产品需要（source 模式整页编辑）；`decorations` 中表格几何参数目前只由测试构造，可在后续清理中进一步收敛。

- **2026-12-27：关闭延迟根因修复与 5MB 性能 gate 通过。**
  - **根因**：release 插桩定位到 `widget_ranges()` 对 31,700 个块逐个调用线性 `char_index`（O(块数×文档长度)）；窗口首次获得焦点时 `editor::focus` 调用它，造成一次 ~5.2 s 的 frame 3，WM_CLOSE 被消息循环阻塞，表现为退出 4–6 s。`on_exit`/Shell 字段释放均 <1 ms，与销毁缓存无关。
  - **修复**：`editor/view.rs::widget_ranges` 把块与表格单元格字节区间排序后用单次字符游标换算；行为不变。没有新增测试数量变化。
  - **复测**（release，SHA-256 `f51a687e…`，n=7）：`file-plain-5mb` 启动 961.9 ms、settle 119.2 MiB、关闭 112 ms；`file-5mb` 942.3 ms / 120.1 MiB / 104 ms；全部 49 样本有效、0 强杀。首轮 gate 目标（≤1.2 s / ≤150 MiB / ≤200 ms）全部达标。报告见 `docs/benchmarks/2026-12-27-block-view-close-fix.md`，上一轮失败基线保留在 `2026-12-27-block-view-migration.md`。

- **2026-12-27：移除 EditMode 测试缝（Phase 3 收尾）。**
  - 删除 `EditMode` 与 `Page.mode`，生产所有非 source 文档固定走块视图；source 模式保留整页纯文本 `TextEdit`。golden 测试改为只测块视图（去掉 page 对照与 mode seam 测试）；`document_scan_and_render_caches_reuse_until_revision_changes` 改为只验证 `DocumentScan` 缓存复用。
  - 旧整页 WYSIWYG 的 `if !source` 分支仍物理留在 `text_view` 中但生产不可达，待后续死代码清理；workspace 测试 695 passed / 6 ignored（app 492、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。

- **2026-12-27：全文档块视图与跨块选区（Phase 3 主体）。**
  - **块视图**：`blocks()` 接入 `DocumentScan`/`segments`/`widget_ranges`，所有非 source 的 WYSIWYG 文档都按顶层块分段；表格仍走独立网格 widget；`virtual_item_visible` 对未测量块只挂载视口邻域，避免 5MB 文档在首帧为每个段落建 widget。`Page::Auto` 不再依赖表格存在与否（`Page::mode = Page` 仅保留为测试对照）。
  - **跨块选区**：`GridState` 新增 `cross_selection`/`selection_anchor`/`drag_anchor`；`select_all` 分段模式选全文；`handle_block_navigation` 处理跨块 Shift+方向键边界；`handle_pointer_drag` 用可见块的 galley 几何支持跨块鼠标拖选；`paint_selection` 在可见段上绘制文档级选区并汇总 `selection_rect`；`editor::commit_external_edit` 后若选区跨块则重建 cross selection；`Shell::handle_block_selection_keys` 在 cross selection 下接管文本输入、Backspace/Delete、Ctrl+C/X/V 与 Ctrl+A。分段列表/引用 Enter 续写此前已通过共享外改路径修复。
  - **验证**：新增 golden 测试覆盖跨块 Ctrl+A + 输入替换、Backspace/Cut 清空、跨块 Shift+Right、跨块鼠标拖选、跨块加粗并撤销；workspace 测试 696 passed / 6 ignored（app 493、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。
  - **性能 gate**：release 复测 `file-plain-5mb` 从 7/7 超时变为 7/7 正常：启动 993.9 ms、settle 98.8 MiB（启动/内存达标）；但关闭 1 s settle 后中位 4.6 s（5 s settle 复测 690 ms）、`file-5mb` 关闭 6.4 s，**关闭未达 ≤200 ms 目标，gate 未全通过**；报告见 `docs/benchmarks/2026-12-27-block-view-migration.md`。
  - **未完成**：`EditMode::Page` 旧整页 WYSIWYG 路径仍保留为测试对照与 source 路径共用代码，尚未删除；关闭延迟原因未查明；真实 Windows GUI 点击/IME 实测未做。

- **2026-12-27：纯正文 5MB release 基线实测与 actionlint 验证。**
  - release（`develop@5fd9e80`，SHA-256 `0d039476…`）7 样本测量：`file-5mb` 启动中位 972.8 ms、settle 102.1 MiB、关闭中位 1295 ms；`file-plain-5mb` **7/7 超时（30 s 内无可见窗口，被脚本强杀）**，确认无表格大文档仍走整页 `text_view` 是未解决缺口；其余场景正常。报告与证据：`docs/benchmarks/2026-12-27-plain-editor-baseline.md` 及 `docs/benchmarks/data/2026-12-27-plain-editor-*`；同步 `docs/benchmarks/README.md`。
  - 用 actionlint v1.7.9 对 `.github/workflows/release.yml` 校验通过（`actionlint=0`），此前“未安装 actionlint”的限制解除；GitHub 侧 release dry-run 后于当日晚间完成（见顶部条目），签名仍需证书。
  - `file-5mb` 关闭中位数 1295 ms 高于 2026-12-24 报告的约 102 ms，原因未查明，待后续 A/B 复核。

- **2026-12-27：分段文档的 Enter 列表续写修复。**
  - `handle_enter` 不再一律拒绝分段模式：分段文本段聚焦时通过 `has_text_focus` 判断，并用 `commands::continue_block` + `commit_external_edit` 续写列表/任务/引用标记（表格单元格不触发）；新增 golden 测试 `enter_continues_a_list_in_a_segmented_document`。
  - workspace 测试 691 passed / 6 ignored（app 488、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。

- **2026-12-27：块切分原型（Phase 3 spike 产物）。**
  - 新增 `crates/app/src/bin/folio/editor/blocks.rs` 的 `blocks(text)`：用 pulldown-cmark 顶层区间、front matter 扫描、`table_model::tables` 与多行 `$$` 块保护，合并重叠区间并把段间空行并入前一块，输出有序、无间隙、无重叠的顶层块字节区间。
  - 7 项单元测试覆盖空文档/空白、CRLF 段落、围栏代码、front matter、表格、多行展示公式（含内部空行）与列表后段落；函数尚未接入编辑表面（`#[cfg_attr(not(test), allow(dead_code))]`），等待跨块选区 spike 通过 gate。
  - 未完成：跨块选区/鼠标拖选方案与全文档块级虚拟化迁移仍未实现；本次不能宣称 Phase 3 gate 通过。
  - **验证**：workspace 测试 690 passed / 6 ignored（app 487、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。

- **2026-12-27：外部编辑闭环集中（Phase 3 slice 2）。**
  - 新增 `editor::commit_external_edit(ctx, tab, next_text, after_selection)`，统一完成 `tab.edited()` 一次、选区/pending、`text_replaced` 与 `feed_undo`；替换 `main.rs` 中文本命令/slash、smart wrap/URL paste、剪贴板粘贴、剪切、插入图片与列表/回车续写的重复序列，`menus.rs` 的 slash 路径同步改走 `apply_outcome`。`view.rs` 内 code fence/task/table toolbar 的局部路径暂未迁移，保留到下一次清理。
  - 新增 1 项测试（helper 只 bump 一次 revision 并设置选区）；workspace 测试 683 passed / 6 ignored（app 480、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。

- **2026-12-27：分段历史在 surface 切换时清空（Phase 3 修补）。**
  - `table_grid::clear_document_history` 在 `text_view` 离开分段支配（source 模式）时清空 `DocumentHistory`，避免 source 往返后残留的段级 undo 栈让 `history_available` 显示可用但步进失败；page/source 仍由整页 widget 自身撤销器承接。
  - 新增 1 项 golden trace 测试（`leaving_segmented_view_drops_stale_document_history`）；workspace 测试 682 passed / 6 ignored（app 479、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。

- **2026-12-27：编辑内核统一首步（Phase 3 slice 1）。**
  - 新增 `crates/app/src/bin/folio/editor/history.rs`，把分段编辑的文档级 undo/redo（`DocumentEdit`、记录/替换、步进、100 步上限）抽为独立 `DocumentHistory`；`table_grid.rs` 保留面向 widget 的包装与 selection/pending 状态更新，`history_key` 改用 `lengths()`；新增 2 项直接测试（撤销/重做选区、新编辑清空 redo 与 100 步上限）。行为不变。
  - **尚未完成（Phase 3 其余）**：通用块切分 `blocks()` 与跨块选区、整页与分段共用状态/历史、全文档虚拟化、删除整页 WYSIWYG 路径；spike 尚未开始，需按计划 gate 验证后再迁移。
  - **验证**：workspace 测试 681 passed / 6 ignored（app 478、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。

- **2026-12-27：分发信任（Phase 6 可执行部分）。**
  - `release.yml` 将 `checkout`/`rust-toolchain`/`rust-cache`/`upload-artifact`/`action-gh-release` 固定到 commit SHA，Inno Setup 优先使用 runner 预装的 6.x（当前 6.7.1），缺失时回退到 choco 6.4.0；新增 `Folio-<version>-portable.zip`（`Folio.exe`、`LICENSE`、`README.txt`、设置 `FOLIO_CONFIG_DIR` 到同目录 `config` 的 `Folio.cmd`），`SHA256SUMS.txt` 同时覆盖安装包与便携包，artifact 与 Release 附件同步包含 zip。
  - 新增可选签名步骤：配置 `WINDOWS_CERTIFICATE_BASE64`/`WINDOWS_CERTIFICATE_PASSWORD` secrets 时用 `signtool` 对 `folio.exe`（打包前）和安装包签名并 `verify`；未配置时跳过并在日志提示。
  - **用户验证**：2026-12-27 用户在另一台 Windows 电脑确认安装成功；**未验证**：卸载流程与证书签名（无证书）；release workflow dry-run 已在 GitHub 手动触发并通过（见顶部条目）。
  - **状态**：Phase 6 中依赖证书/外部环境的部分保持待验证。

- **2026-12-27：导出一致性（Phase 5）。**
  - **HTML**：`crates/markdown/src/export.rs` 新增 `HtmlTheme`/`HtmlExportOptions` 与 `to_html_document_with_local_images_and_options`；app 的 HTML 导出从当前 `Tokens` 与字号/行高/页面宽度构造选项（`auto_dark: false`），使导出跟随当前主题与排版；原入口保留为默认封装，GFM 一致性管线不变。
  - **PDF**：`pdf_export.rs` 新增 `PdfStyle`（`from_tokens` 映射当前主题配色，替换硬编码灰度/链接色并给每页铺主题背景）与 `PdfReport`（缺图、未渲染的 raw HTML、未按脚注渲染的脚注、PDF 写入器警告）；app 导出/打印改用 `write_pdf_with_style`，导出成功后把报告转成中英文提示而不删除文件；`write_pdf` 仅保留给测试作为默认封装。
  - **验证**：新增 HTML options 测试、PDF 报告测试与主题映射测试；workspace 测试 679 passed / 6 ignored（app 476、config 12、document 54、fs 60、markdown 56、conformance 3、theme 18）。PDF 排版字号仍沿用固定比例，未做字体缩放；实机导出对比未执行。

- **2026-12-27：编辑器差分测试缝与纯正文基准语料（Phase 2）。**
  - `Page` 新增 `EditMode { Auto, Page, Segmented }`（`Auto` 保持原表格触发；显式值供测试与迁移对比）；新增 `editor_golden_tests.rs` 脚本化编辑 trace，覆盖页面/分段两种表面的打字、外部格式命令与撤销/重做、CJK 选区，以及模式缝强制切换。
  - `scripts/bench/New-BenchCorpus.ps1` 新增同尺寸无表格对照语料 `files/bench-plain-5mb.md`（seed 20261223，SHA-256 `39a0eb70…`），`Measure-FolioStartup.ps1`/`Summarize-Bench.py`/README 增加 `file-plain-5mb` 场景。
  - **验证**：workspace 测试 676 passed / 6 ignored（app 474、config 12、document 54、fs 60、markdown 55、conformance 3、theme 18）；语料生成器重跑 5 个文件 + 1000 笔记全部通过（1005 行数据清单）。release 性能实测与基线报告尚未运行，留待下次机器测量。

- **2026-12-27：历史与恢复安全修复和入口统一。**
  - **安全修复**：`restore_version` 现在先要求当前缓冲区快照记录成功，失败则显示错误并保持文本不变；冲突对话框的 Reload 经 `reload_from_conflict` 先保存当前编辑到版本历史，快照失败时保持冲突、不覆盖文本；保存后的历史记录失败与恢复备份写入失败分别记录到 `Shell.history_error`/`Shell.backup_state`，不再静默丢弃。
  - **入口统一**：文件菜单与窗口标题改为“历史与恢复 / History & Recovery”，窗口分为“已保存版本”和“自动保存与恢复”两段（自动保存开关状态、最近备份成功/失败、历史错误）；启动恢复模态与四套存储机制/不变量保持不变。
  - **验证**：新增 3 项 app 回归测试（快照失败时 restore 中止、冲突 Reload 保留版本/失败中止、备份状态跟踪）；workspace 测试 672 passed / 6 ignored（app 470、config 12、document 54、fs 60、markdown 55、conformance 3、theme 18）。

- **2026-12-27：产品表面清理（主题过滤与失效命令移除）。**
  - **主题**：`crates/theme/build.rs` 只把含 `--editorBgColor:` 的 32 个编辑器主题生成预设；31 个 Prism 语法主题和 2 个导出样式保留为源文件，不再出现在主题菜单（生成 32 + 手写 Light/Dark = 34）。`canonical_theme_name` 迁移旧偏好：`"Dracula (Prism)"` → `"Dracula"`、`"Dark (Prism)"` → `"Dark"`，`"Academic"`/`"Liber"`/未知值 → `"Light"`；`Shell::blank` 写回迁移后的名字。
  - **命令**：移除 `TableOfContents`（只插 `[TOC]` 字面量，无渲染/导出支持）、`Underline`、`Superscript`、`Subscript`、`Comment`（只插 HTML 源码，编辑器不呈现、PDF 丢弃标签）五条命令及其菜单/右键/文案/测试；命令面板 75 → 70 条。源码模式手写 HTML 与 HTML 导出支持不变。
  - **验证**：`cargo test -p folio-theme` 18 passed；workspace 测试 669 passed / 6 ignored（app 467、config 12、document 54、fs 60、markdown 55、conformance 3、theme 18）。历史条目中的 65/75 是当时事实，当前以本节为准。

- **2026-12-27：选区浮动格式条修复与列表转换打磨。**
  - **交互修复**：`selection_toolbar` 不再在鼠标按下时整体隐藏（此前点击工具栏会穿透到正文并折叠选区）；按压工具栏时保留上一帧位置并继续布局，点击后由 `editor::refocus` 把焦点交还当前文本控件（含分段/表格），选区和撤销保持连续。`edit_cursor_rects` 修复多行整行选区（首尾光标都落在行首）包围盒宽度为 0 导致工具栏不出现的问题，现按首尾行范围补全选区矩形。
  - **功能补齐**：浮动格式条新增无序列表、有序列表、任务列表、引用四个块级转换按钮；有序列表按层级连续编号（嵌套层级重新从 1 开始），多行列表转换跳过空分隔行，标记插入在引用/缩进之后；行内格式与块格式按钮按当前选区显示 active 状态。
  - **外观与反馈**：工具栏改用动态 pivot 居中（不再假设固定宽度），按钮增加 hover/active 过渡、分组分隔线与 AccessKit 标签。
  - **验证**：新增 10 项回归测试（命令 5 项、工具栏点击/列表转换/表格分段/格式态 4 项、整行选区矩形 1 项）；四道门禁 `fmt=0 clippy=0 test=0 build=0`，workspace 测试 **667 passed / 6 ignored**（app 466、config 12、document 54、fs 60、markdown 55、conformance 3、theme 17）。实机（Windows debug，隔离 `FOLIO_CONFIG_DIR`）：三行全选后浮条出现，点击 `1.` 得到 `1./2./3.` 且按钮高亮、选区与焦点保留，点击 `B` 加粗与 Ctrl+Z 撤销正常。

- **2026-12-26：稳定性与流畅性第一轮（文档级撤销、分段视图交互、容器语义、动效基础）。**
  - 新增 `docs/DOMAIN.md`（DDD-lite 领域语言、边界与不变量），同步 `docs/README.md` 与 `README.md`/`README.en.md` 的文档索引。
  - **分段/表格视图**：修复表格工具栏动作后焦点丢失（`pending` 在 `invalidate` 前被清掉）、分段 `Select All` 落到单个控件、含表格文档任务复选框点击、`Jump::Line` 落在表格行首、改代码块语言后的光标偏移、代码块控件 Id 跨分段/标签冲突、编辑当帧旧偏移叠加层；补齐单元格选区/光标矩形（选区格式条）、查找高亮、专注模式淡化与打字机滚动；`GridState` 新增文档级 delta 撤销栈，分段模式 Ctrl+Z/Y 与菜单共用，`invalidate` 不再清空历史（`reset`/重新加载仍清空）。
  - **大纲与表格**：大纲识别引用块/列表容器内的 ATX 标题，并让容器内围栏/HTML 隐藏标题；列表项表格的表头单元格不再含列表标记，表格编辑命令保留标记并能在删首列后保持单列表格有效；`tables()` 拒绝 ATX 标题表头与紧跟段落的无前导管道表头，并校验列表项表格的分隔行缩进。
  - **状态同步与数据安全**：未保存提示的“不保存”不再提前把标签标成干净（取消/失败时编辑仍受保护），多标签删除/退出逐个确认；Close Others 依次询问所有脏标签；窗口关闭请求覆盖已有未保存提示；恢复缓冲覆盖已打开标签时重置编辑器状态；新建/恢复的新标签绑定文件监听唤醒回调；待跳转按标签隔离（切换/关闭标签与失败的文件夹搜索不再串到别的文档）；切换语言刷新未命名窗口标题；源模式往返清除过期分段 pending；冲突重新加载失败时保留冲突并先展示错误对话框。
  - **流畅性**：`folio_theme::Tokens` 新增 `Motion`（fast/normal/slow）；`style::{blend, fade, fade_color, motion}` 统一颜色插值与 egui 动画驱动；菜单行、树/大纲行、命令面板行、标签页、分段按钮、图标按钮、窗口控制按钮的 hover/selected 状态平滑过渡，设置开关滑块与代码块“已复制”反馈加入过渡，Area/Window 淡入时长改用 `motion.normal`。
  - **补充（同轮）**：冲突对话框只能通过 Reload / Keep mine 显式选择（Esc/X 忽略，避免误触“保留我的”）；旧编码保存前检查不可表示字符并拒绝写入、提示改用 UTF-8（`folio_fs::unencodable`，EN/ZH 词条 `encoding_unmappable`）；重命名后迁移已打开标签的版本历史（`VersionHistory::relocate`）；Save As 目标已被另一标签打开时拒绝保存并提示（`already_open`）。
  - **性能缓存与动画逐帧点验**：`DocumentScan` 按 `Tab::revision` 缓存表格/分段/虚拟条目（`text_view`/`segmented_view` 不再每帧全量扫描）；分段 `segment_editor` 用二分定位所属 spans；非表格文档与分段各自的图片/公式按 revision/font/theme 缓存（`ImageCache`/`FormulaCache`/`SegmentRenderCaches`，TeX 排版不再每帧重算）；查找高亮改用顺序字节→字符游标（`char_at_byte`），分段匹配用 `partition_point` 定位且单元格匹配/链接复用缓存链接、只在单元格切片上换算；`clear_state` 清理全部缓存。实机（Windows，隔离 `FOLIO_CONFIG_DIR`，约 30fps 截帧）：File 菜单打开淡入经过 6 个过渡色约 127ms；菜单行 hover 经过 5 个过渡色约 117ms；设置 Autosave 开关滑块/轨道 3 帧过渡约 83ms（与 `motion.fast=0.08s` 一致）。
  - **验证**：四道门禁 `fmt=0 clippy=0 test=0 build=0`；workspace 测试 **656 passed / 6 ignored**（app 455、config 12、document 54、fs 60、markdown 55、conformance 3、theme 17）。

- **2026-12-26：审计缺陷修复（批次 1–4，19 条）。**
  - 只读审视全仓库确认 21 条缺陷（8 Medium + 13 Low），本次修复其中 15 条，分三个分支合并回 `develop`：
    - `fix/audit-batch1-safety`（P1 数据安全与交互）：① 删除文件夹逐个询问目录下所有未保存标签（`Shell::dirty_under`/`has_dirty_under` 统一 `prompted()`、树菜单与 `resolve_prompt` 的判定）；② 大纲页签下 `outline()` 不再无条件覆盖 `self.jump`（查找下一个/替换、文件夹搜索、撤销重做的跳转恢复，实机对照确认）；③ 自动保存失败的标签按 `(id, revision)` 记住，文本未变不再重试（不再每 2 秒重弹错误框，实机确认）；④ 崩溃恢复只在活动标签正是恢复条目所指文件时才写入，打开失败时落到新建未命名标签，不再覆盖无关标签。
    - `fix/audit-batch2-behavior`（P2 功能错误）：⑤ 打印先试 `print` 动词，失败回退 `open` 用默认阅读器打开（Edge/Chrome 的 PDF ProgID 没有 `print` 动词，注册表实证）；⑥ `TableEdit::RowBelow` 在表头行把新行插到分隔行之后；⑦ `toggle_line_prefix` 按列表"族"匹配（任意编号/项目符号/任务框/嵌套/引用层级），其他列表类型原地转换而不是叠加标记；⑧ 独立 HTML 导出的 raw HTML 净化改为引号感知找标签结尾，并在解码字符引用、去掉 ASCII 空白/控制字符后判协议（`javascript&colon;`、`java&#115;cript:` 等）。
    - `fix/audit-batch3-minor`（P3 小修）：⑫ `images()` 按配平括号找 alt 结尾（`![a [b](c)](d)` 取 `d`）；⑬ `toggle_task` 只翻转行首列表项的任务框；⑭ 标题命令把 setext 标题（`===`/`---`）重写为单行 ATX 或纯文本；⑮ 文件树重命名后清 `titled` 刷新窗口标题；⑯ `atomic_write` 只删自己创建的临时文件，临时名被占用时换下一个计数重试；⑲ 大纲 `strip_html_comments` 复用 `find_outside_code`，代码段内的 `<!--` 不再截断标题；㉑ 右键菜单的 Table 子菜单改用 `commands::in_table` 判定。
    - `fix/audit-batch4-view`（`editor/view.rs` 审计，P1）：只读/源码页上 `consume_tab` 不再跑（只读模式表格末格 Tab 不再追加行并标脏）；分段视图的查找跳转不再硬编码 `focus: true`（查找栏开着时键盘留在查询框，并把当前匹配标到分段）；进出分段视图交接光标与焦点（`store_page_cursor`、`focus_editor` 无选区时默认 `0..0`），离开分段时在 `invalidate` 之后重新加载状态，不再把旧 `GridState` 写回（epoch/active_range/selection 不再复活）。新增 4 个回归测试（627 passed / 0 failed / 6 ignored）。
  - 未纳入本次（见下方「已知限制」）：⑨ 大纲不收引用块/列表内标题、⑩ 列表项内表格删首列吃掉列表标记、⑪ `tables()` 与 GFM 表头前导管道规则差异；⑰ 旧编码保存不可表示字符写 `&#NNNN;`、⑱ 无 BOM 的 UTF-16 视为二进制（与原版一致）、⑳ 冲突对话框 Esc=保留我的。
  - **验证**：三个分支各自四道门禁 `fmt=0 clippy=0 test=0 build=0`，合并回 `develop` 后复跑同样全绿；workspace 测试 **623 passed / 0 failed / 6 ignored**（新增 15 个回归测试）；GFM 一致性断言不变（块树往返 672/672、HTML ≥ 664）。批次 1 的 ②③ 用 `%TEMP%\folio-work\gui-probe.ps1`（隔离 `FOLIO_CONFIG_DIR`）实机复核通过。

- **2026-12-26：CI 转绿、PR #263 与遗留清理。**
  - **Linux clippy**：推送 `develop` 后 `Clippy (ubuntu-latest)` 失败（[run 51820959992](https://github.com/TheQYQ/SodaMD/actions/runs/51820959992)，其余 15 个 job 通过）。`chrome.rs` 的 `HitZone` 与 `hit_test_zone`（`c744174` 引入）只在 `#[cfg(windows)]` 的 `mod win` 和测试里使用，Linux 的非测试构建里是 dead code，在 `-D warnings` 下成为错误；Windows 上 clippy 正常，本机也没装 Linux 目标。修复：两项加 `#[cfg(any(windows, test))]`（`850de6e`）。
  - **不稳定的测试**：`folio-fs` 的 `media::tests::quarantine_images_rolls_back_when_a_move_fails` 断言"回滚后 `.folio-trash` 已删除"，本机 20 次失败 2 次，而回滚的图片都已复原。失败路径上的两次 `remove_dir` 在生产代码里是尽力而为（`let _ =`），操作系统可能暂时拒绝，这条断言比生产代码的约定更严。加了临时诊断后 940 次运行（顺序、6 进程并发、随机文件负载）都没能复现，**真实的 `remove_dir` 错误码没有抓到**，"外部进程短暂占用句柄"只是推测。修复：改为断言"隔离区里不留下任何文件"（`holds_a_file`，`6a30bae`）；修复后本机 30 轮与 CI 均通过。另有两个原子写测试（`atomic_write_and_read`、`atomic_write_no_temp_left`）共用固定路径 `%TEMP%\folio-fs-test{,2}\test.md`，同一台机器上并行跑多个测试进程会互相删文件——不要并发跑 `folio-fs` 的测试。
  - **验证**：`develop@5e7997c` 四道门禁 `fmt=0 clippy=0 test=0 build=0`（608 / 0 / 6）；GitHub 上该提交的两次 CI（push 与 PR 事件，[run 51835012580](https://github.com/TheQYQ/SodaMD/actions/runs/51835012580)）17 个 job 全部通过，`CI gate` 转绿。
  - **PR**：[#263](https://github.com/TheQYQ/SodaMD/pull/263)（`develop@5e7997c → main`）已创建，`CI gate` 通过，**尚未合并**；合并后本地 `main` 需要与 `origin/main` 对齐（本地那几个 `merge: develop into main` 合并提交没有独有内容）。
  - **本机清理**：丢弃了旧 Electron 工程遗留的 stash（`b47e722`，`perf/g1-hot-paths` 的 batching 实验，涉及的 `.ts` 文件已不在仓库里；gc 前仍可用该 SHA 找回）；删除了 `dist/` 下三个旧品牌的 `ColaMD-0.2.0/0.3.0/0.3.1-setup.exe`（正式版本已在 GitHub Release 上）。

- **2026-12-26：文档对齐与实机基线复核。**
  - 自上次更新本文（`9c07b2c`）之后合入的 7 个提交此前没有入档，本次补记为下面四条；两份 README、`CONTRIBUTING.md`、`HANDOFF_PROMPT.md`、`CHANGELOG.md` 与 `AGENTS.md` 同步到当前代码：命令面板 75 条（原写 73）、CI 行覆盖率门槛 76%（原写 75%）、安装向导为英/简/繁三语（原写仅英文）、撤销/重做归属 egui `TextEdit`（原写在 `folio-document`）、workspace 版本 0.4.0（原写 0.3.1）。
  - **实机结论（Windows，debug 构建，`FOLIO_CONFIG_DIR` 指向临时目录）**：本机可以启动原生 `egui_glow` 窗口并完整渲染，12-25 记录的"无法启动"只适用于当时的 VM。窗口 `GWL_STYLE` 带 `WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX`；向窗口发送 `WM_NCHITTEST`，四边与角依次返回 `HTLEFT`/`HTRIGHT`/`HTTOP`/`HTBOTTOM`/`HTTOPLEFT`，菜单栏空白处返回 `HTCAPTION`，页面中央为 `HTCLIENT`，即原生缩放边框与标题栏已生效。拖到屏幕边缘的吸附过程与系统阴影未实测。
  - **验证**：`main@4067a4f` 上四道门禁 `fmt=0 clippy=0 test=0 build=0`，workspace 测试 **608 passed / 0 failed / 6 ignored**（app 415、config 12、document 50、fs 58、markdown 54、conformance 3、theme 16；6 项忽略均为手工 release 基准）。release 构建与二进制体积本次未测。文档合并到 `develop`（`c95531e`）后复跑：fmt / clippy / build 均为 0，test 首跑退出码 101（当时的不稳定测试，已修复，见上一条），重跑退出码 0，同样 608 / 0 / 6。
  - **分支保护**：GitHub 上的 `main` 拒绝直推（"Changes must be made through a pull request"，并要求 `CI gate`）；本地合并到 `main` 后需从 `develop` 向 `main` 开 PR，`develop` 可直推。
  - **行尾假阳性**：`core.autocrlf=true` 而 `.editorconfig` 要求 LF，被工具写成 LF 的文件会按"大小变化"被 `git status` 标成已修改，但 `git diff` 为空（`table_grid.rs` 即如此）；对该路径 `git add` 只刷新索引里的缓存大小，不暂存任何内容。

- **2026-12-26：代码块两处修复（`3d6d998`、`3d99303`）。**
  - 空的以及末尾带空行的围栏代码块在 spans 中保持连续，只画一个底板（`editor/markdown.rs`）。
  - 选区为空时插入的代码块用空行与相邻块隔开（`commands::insert_isolated_block`，空文档不留多余空行；菜单、命令面板与 `/` 斜杠菜单共用），有选区时仍包裹选区。
  - 代码块底板不再压到紧随其后的列表项。新增 4 项测试。

- **2026-12-26：窗口、斜杠菜单、front matter 与 IME 打磨（`c744174`）。**
  - **原生窗口行为**：`chrome.rs` 给无边框窗口装上 Win32 非客户区子类（`WM_NCHITTEST` / `WM_NCCALCSIZE`），四边与四角是原生缩放边框，菜单栏空白处是原生标题栏（可拖到屏幕边缘 Aero Snap），并启用 DWM 阴影与任务栏最小化/最大化动画；`chrome::hit_test_zone` 是带单测的纯函数。
  - **`/` 斜杠快捷插入**：行首输入 `/` 弹出"插入块"浮层（标题、列表、任务列表、引用、代码块、公式块、表格、分隔线、图片），可按中英文关键词过滤；围栏代码块与 YAML front matter 内不触发（`byte_in_code_or_front_matter`）。
  - **front matter 卡片**：文档开头的 YAML front matter 解析成结构化 spans（键、值、分隔符），画成单张卡片；光标不在其中时折叠定界符。
  - **光标高度**：光标所在的空行改用紧凑行高（`font_size × 1.25`，`CARET_BLANK_LINE_HEIGHT`）。
  - **IME**：组合输入守卫补齐微软拼音序列（方向键选候选 + Enter 提交、空预编辑下 Esc、连续整句提交），组合期间不弹选区工具栏与斜杠菜单；仍是自动化状态机测试。
  - **安装包**：`[InstallDelete]` 与 `[Registry]` 在升级时清理旧品牌的 `ColaMD.exe`、快捷方式与 `ColaMD.Markdown` 文件关联项。
  - 新增 10 项测试；11 个文件，+1771 / −147。

- **2026-12-25：Typora 式交互三批（`766fb77`、`a2b2a1d`、`b1df6a5`）。**
  - **右键菜单与标签页**：编辑器右键菜单（剪切/复制/粘贴/全选，"插入"与"格式"子菜单，表格增删行列与对齐）；标签页右键菜单（关闭、关闭其他、关闭已保存、复制路径，对应 `close_saved_tabs` / `close_other_tabs`）；标签页可拖动排序（`move_tab`）。
  - **阅读与导航**：可滚过文末（视口高度的 45%，至少 160 px）；悬停链接显示地址；光标离开视口时大纲高亮跟随滚动（`active_outline_line`）。
  - **状态栏可交互**：点击换行符徽章切换 LF/CRLF，点击缩放徽章恢复 100%。
  - **代码块与表格**：代码块右上角有可点击的语言标签（`rewrite_fence_language` 改写围栏语言）与悬停显示的复制按钮（`code_block_controls`）；表格工具栏可增删行列、设置列对齐（`TableToolbarAction`）。
  - **选区浮动格式条**：非空选区上方显示粗体/斜体/删除线/行内代码/行内公式/链接（`selection_toolbar`）。
  - **GFM 提示块**：`> [!NOTE]`、`[!TIP]`、`[!IMPORTANT]`、`[!WARNING]`、`[!CAUTION]` 引用画成提示底板（`AlertKind`）。
  - **智能包裹**：输入 `` ` ``、`*`、`~`、`$`、`"`、`[`、`(` 时包裹非空选区（`wrap_pair`；输入 `**` 保持内层选区）；在单行选区上粘贴网址生成链接（`paste_url_as_link`）。
  - 新增 9 项测试（2 + 4 + 3）。

- **2026-12-25：Ctrl+滚轮缩放与行内/空行对齐修复（`34e83c3`）。**
  - `wheel_zoom_steps` 直接读原始事件，把 Ctrl+滚轮与捏合换算成离散的 10% 步进，不再因 egui 的多帧滚轮平滑而一次滚动触发几十次分数缩放；行内代码胶囊不与相邻胶囊或上下行重叠。新增 3 项测试。

- **2026-12-25：渲染后端切至 `wgpu`（DX12/WARP）并补齐启动失败弹窗。**
  - **背景**：在无 OpenGL 2.0+ 驱动的 Windows 环境（如锐捷 QXL 云桌面 / VM / RDP），`eframe` 的 `glow` 后端报 `Error: OpenGL(PainterError("egui_glow requires opengl 2.0+. "))` 且在 `windows_subsystem = "windows"` 下静默退出。
  - **改动**：`Cargo.toml` / `crates/app/Cargo.toml` 将 `eframe` 切为 `wgpu` 并显式启用 `wgpu = { version = "22.1", default-features = false, features = ["dx12"] }`（仅新增 3 个依赖：`d3d12 22.0.0`、`pollster 0.3.0`、`range-alloc 0.1.5`，均为 `MIT OR Apache-2.0`）；`main.rs` 默认使用 `LowPower`（支持 `WGPU_POWER_PREF` 覆盖），`on_exit(&mut self)` 去除 `glow` 参数，启动失败时弹出中英文 `rfd::MessageDialog`（`i18n.rs` 新增 `startup_error_title` / `startup_error_body`）。
  - **实机验证与体积**：在本机锐捷 QXL 云桌面实测 debug 与 release 均可正常启动渲染 `README.md`（窗口 `1040×807`，关闭退出码 `0`）；六道门禁全绿（`fmt=0 clippy=0 test=0 build=0 doc=0 release=0`），`Check-Coverage.ps1` 零缺失，workspace 测试 **582 passed / 0 failed / 6 ignored**。release 二进制 `28,074,496 → 34,365,440 B`（`32.77 MiB`，`+6.00 MiB`，SHA-256 `20BC8592C0D62475A38FF7E9D7CE52131523AF600523ED90978182D6CA34959B`）；Inno Setup 安装包 `13,069,733 → 14,525,087 B`（`13.85 MiB`，`+1.39 MiB`，占未压缩 exe **42.27%**，SHA-256 `63E50E1BEA5A3AAC76A46B4779B86139E1C4CB0C7C659B606156FA7D2F8EEF58`）。`cargo audit` / `cargo deny` 需在 CI 复核。

- **2026-12-25：内嵌中文字体扩充至 GBK 全集（F24）。**
  - `assets/fonts/gb2312-subset.txt` 升级为 `assets/fonts/gbk-subset.txt`（`scripts/fonts/gb2312-charset.py` 重命名为 `gbk-charset.py`），使用内置 `gbk` codec 与平假名/片假名区间（`U+3040–U+30FF`，含 `・` `U+30FB`）生成 **22,874 个码位 / 20,902 个汉字**（完整 `U+4E00–U+9FA5`，111 个区间），严格覆盖旧 GB2312 子集（`old=8,549, new=22,874, is_superset=True, lost=[]`）。
  - 重新生成双字重子集：`NotoSansSC-Regular.subset.ttf` `7,761,280 B`（`cmap=22,187`，SHA-256 `232acb4ef2c65957dcbe63ed3367ecae281871a22240a22a59dc93e6d0342566`），`NotoSansSC-Bold.subset.ttf` `7,754,064 B`（`cmap=22,187`，SHA-256 `7d982a7285d9553440be2a10b18249b744800104c740f0e2ad88bba0208fe215`）；`assets/fonts/README.md` 与 `fonts.rs` 注释同步更新。
  - **回归测试与验证**：`pdf_export.rs` 新增 `embedded_cjk_subsets_cover_non_gb2312_gbk_hanzi` 锁定非 GB2312 简体人名/繁体字/间隔号字形；`Check-Coverage.ps1` 覆盖率零缺失；六道门禁全绿（`fmt=0 clippy=0 test=0 build=0 doc=0 release=0`），workspace 测试 **582 passed / 0 failed / 6 ignored**；release 二进制 `17,524,224 → 28,074,496 B`（`26.77 MiB`，`+10,550,272 B` / `+10.06 MiB`，SHA-256 `52F7930C043253C8EFDCB3572C267F9189C7F36E2CF8C9D0C084843082CE2CE7`）。

- **2026-12-25：从 `main.rs` 拆分无状态控件到 `widgets.rs`（F27）。**
  - 将 25 个无状态 egui 控件/布局辅助函数（`vertical_rule`、`search_result_row`、`palette_row`、`button_row`、`modal_backdrop`、`overlay_title`、`overlay_header`、`overlay_dialog`、`dialog_footer`、`dialog_copy`、`text_input`、`choice_button`、`segmented_inner`/`segmented`/`segmented_compact`、`kbd`、`version_row`、`row_text`、`row_surface`、`page_width`、`page_column`、`document_tab`、`icon_button`、`window_buttons`、`tree_row`、`outline_row`）及 2 个辅助结构（`Chip`、`TextInputOptions`）原样迁入 `crates/app/src/bin/folio/widgets.rs`（**1,075 行**），零行为变更；`dialogs.rs` 同步改从 `super::widgets` 导入；`main.rs` 由 **7,131 → 6,105 行**（−1,026 行），并清理已无用的 import。
  - **验证与体积**：六道门禁全绿（`fmt=0 clippy=0 test=0 build=0 doc=0 release=0`），workspace 测试 **581 passed / 0 failed / 6 ignored**；release 二进制 `17,524,224 B`（`16.71 MiB`，SHA-256 `CF7915FC372763F0462980B254EFE97245A0FE5A8D566E99AD474CD2869ADF5D`）。

- **2026-12-25：键盘导航与 AccessKit 无障碍补齐（F23 剩余项）。**
  - **标签页切换**：新增 `Command::NextTab` / `Command::PrevTab` 与 `Ctrl+Tab` / `Ctrl+Shift+Tab` 循环切换（弹窗打开时屏蔽，命令面板扩至 75 条，快捷键表同步补齐）。
  - **下拉菜单键盘导航**：`crates/app/src/bin/folio/menus.rs` 采用持久化 `MenuNav` + 零尺寸焦点持有者（锁定垂直方向键避免 egui 0.29 双跳），支持 ↑/↓ 循环跳过禁用项、悬停同步以及 Enter/Space 原生触发，禁用行改为 `Sense::hover()`。
  - **AccessKit `widget_info` 与焦点描边**：补齐 `MenuRow`、`toggle_switch`、`choice_button`、`document_tab`（含关闭按钮 `"Close Tab: <name>"`）、`tree_row`、`outline_row`、`palette_row`。
  - **验证与体积**：新增 3 项回归测试（`Ctrl+Tab` 循环与弹窗拦截、菜单方向键跳过禁用项/回绕/Enter 激活、自定义控件 AccessKit 标签）；workspace 测试 **581 passed / 0 failed / 6 ignored**；release 二进制 `17,524,224 B`（`16.71 MiB`，SHA-256 `0554048267CD8C08EC853A9C1B57B519FEC7D1C7B53853D1181D884390172FE9`）。

- **2026-12-25：重操作移出 UI 线程（F16）与无头对话框回归验证。**
  - **异步后台线程**：跨文件搜索（`run_search`，带取消标志 `AtomicBool` 与代号 `generation` 丢弃过期结果）、未引用图片扫描（`request_asset_cleanup`，持有快照并按 `asset_scan_gen` 校验）、PDF 导出与打印渲染（`export_pdf` / `print_pdf`，`write_pdf` 移至后台，打印调用仍留在 UI 线程）、以及图片解码/缩放（`editor/images.rs` 新增单线程 `AsyncLoader` + `CachedEntry::Loading`，`Images::default()` 保持同步以便无头测试稳定，`Shell::set_repaint_wake` 启用异步）。
  - **状态反馈与双语词条**：`i18n.rs` 新增 `searching` / `exporting_pdf` / `scanning_assets`；`dialogs.rs::folder_search` 在搜索中显示“正在搜索…”。
  - **验证与体积**：新增 6 项测试（2 项异步图片解码 + 3 项后台任务/过期代号/PDF 状态测试 + 1 项无头 egui F23 对话框测试，验证 200% 缩放设置页滚动、快捷键表“导出 PDF”行与文件夹搜索状态切换）；workspace 测试 **578 passed / 0 failed / 6 ignored**；release 二进制 `17,414,144 B`（`16.61 MiB`，SHA-256 `4C680851063CCA2C56E81DFD706C7F0438028B8E30558C249798287BE5AAA4E0`）。

- **2026-12-25：三波代码审计修复（安全 / 性能 / 内存 / UI）与发布流程收口。**
  - **数据安全与稳定性**：修复 UTF-16LE/BE 保存损坏（F01）；`Pending::Delete` 改为先确认未保存改动再弹删除确认（F02）；`Pending::Close`/`Reload` 改按 `tab.id` 索引并在弹窗打开时屏蔽快捷键（F03）；多窗口崩溃恢复快照按进程隔离（F05）；Win32 `GetWindowLongW` 返回类型修正与 `atomic_write` 加固（F17）；修复 `JumpTop`/`JumpBottom` 反转、`move_lines` 换行丢失、`cells()` 空单元格、`apply_tree_edit` 路径穿越校验、文件夹重命名/删除前 `Tab::disarm()` 释放 Windows 目录监听句柄、多外部修改冲突队列与偏好值边界钳制（F20a/F20b）；`VirtualScroll` 修正帧数上限 12、CommonMark `closing_fence` 严格匹配与有序列表 `saturating_add`（F26）。
  - **安全**：HTML/PDF 导出及预览拦截 UNC/网络路径、导出符号链接、伪造图片魔数、超 32 MiB/解压炸弹与非 `http/https/mailto` PDF 链接（F04）；独立 HTML 导出注入 CSP 并清洗危险属性/协议，不影响 GFM 片段门禁（F12）；媒体导入前校验扩展名与大小并拒绝符号链接 `.assets`（F21）；精简 `pulldown-cmark`/`syntect` 默认 features，移除 7 个未使用 crate 及 `RUSTSEC-2024-0320`（F14+F25a）。
  - **性能与内存（Windows release 基准，中位数）**：`outline::strip_links` 线性迭代（`unmatched_backticks_20k` `56,852 → 81 µs`，~702×；`unmatched_brackets_20k` `58,550 → 342 µs`，~171×）；`link_hover_lookup` `252,461 → 77 µs`（~3,279×）；`decorations_code_heavy` `57,580 → 8,065 µs`（−86.0%）；`html_export_underscores_30kb` `268,096 → 539 µs`（~497×）；`table_decode_long_cell` `3,745 → 235 µs`（~15.9×）；`edit_menu_history_60_frames` `383,770 → 1 µs`；补齐标签关闭/epoch 记忆清理、图片纹理 LRU 上限（64 张 / 128 MiB / 512 负缓存）、文件监听唤醒与按需重绘、字符计数与查找缓存。
  - **UI / 主题**：修复暗/亮主题边框亮度与 `rgb()`/`#RRGGBBAA` 解析（F13）；新增 `danger_button`、修复快捷键表“导出 PDF”分组误判、设置页高 DPI 垂直滚动、文件夹搜索未搜索提示态、命令面板键盘滚动跟随与菜单长标签截断（F23）。
  - **验证与体积**：已通过 PR #258（audit waves 1–3）与 PR #259（PR #255 `softprops/action-gh-release` v2→v3）合入 `main`（`5ec0508`）；workspace 测试 **572 passed / 0 failed / 6 ignored**，GFM 块树往返 672/672、HTML 导出下限 664/672；release 二进制 `17,291,776 B`（`16.49 MiB`，SHA-256 `002DABB4386F4ADB6D140EB2CC8C8B0C7E69496D86F517EBDCBE00ECA4CF013B`）。
  - **未实测项**：本机（无 OpenGL 2.0+ GPU 驱动的 Windows 11 VM）无法启动原生 `egui_glow` 窗口（`Error: OpenGL(PainterError("egui_glow requires opengl 2.0+. "))`），因此实机 GUI 截图点验与真实微软拼音 IME 组合输入尚未在本机实测。

- **2026-12-25：发布产物瘦身，release 二进制 54.53 MB → 16.24 MB（−70.2%）。**
  - **release profile**（根 `Cargo.toml` 新增 `[profile.release]`）：`lto = "fat"`、`codegen-units = 1`、`strip = "debuginfo"`。
    不启用 `panic = "abort"`：unwind 表的体积可以忽略，崩溃回溯更值钱。全新 release 构建耗时 **6 分 27 秒**（CI 上限 60 min）。
  - **Noto Sans SC 子集化**：两个权重各 10.07 MB → **2.42 MB**。字符集是 GB2312 的 6763 常用字 + Latin/标点/符号区间 +
    应用源码里会画出的每个符号（数学算子、状态栏符号、界面文案），共 8549 个码位，清单入库在 `assets/fonts/gb2312-subset.txt`。
    上游完整字体保留在 `assets/fonts/upstream/`，**不再随二进制分发**；`fonts.rs`（编辑器）与 `pdf_export.rs`（PDF 导出）
    都改用子集，所以 PDF 的覆盖范围与屏幕一致。
  - **覆盖度审计**：`scripts/fonts/` 提供子集生成（`Subset-Fonts.ps1` / `subset-fonts.py` / `gb2312-charset.py`）与
    `Check-Coverage.ps1`（`check-coverage.py`）。审计读取三个内嵌字体的 cmap，要求仓库里能画出的每个字符都有覆盖；
    当前 **缺失 0**。字符集随源码自动扩充：新增一个数学符号，审计会指出，重跑生成脚本即可。
  - 体积实测（release，Windows）：基线 `57,181,696 B` → 加 profile `33,172,480 B` → 加子集 `17,029,120 B`（最终 SHA-256 `77355bf4…`）。
  - **已知限制**：GB2312 之外的汉字在屏幕与导出的 PDF 里都是缺字框。回退只需把 `fonts.rs` 与 `pdf_export.rs` 的文件名
    改回 `assets/fonts/upstream/`。
  - 顺带修正文档失真：`AGENTS.md` §3 与本文「Markdown」小节原先把 `document::Block` 块树说成编辑器的运行时模型，
    实际它只支撑 GFM 一致性语料（`crates/markdown/tests/conformance.rs` 是 `parse`/`serialize` 的唯一调用方）；
    编辑器运行时以 `Tab.text` + `editor::markdown::Span` 为准。

- **2026-12-25：应用壳拆分与重复逻辑收敛。**
  - `Shell::dialogs` 原是 638 行的单函数（`main.rs`），内部有 11 个顶层分支（未保存提示 / 错误 / 外部冲突 /
    关于 / 快捷键 / 设置 / 重命名 / 删除确认 / 清理未引用图片 / 版本历史 / 崩溃恢复）。现在拆成
    `crates/app/src/bin/folio/dialogs.rs` 里的 10 个渲染器 + 一个调度器；版本历史与文件夹搜索两个浮层窗口
    也一并迁入。`main.rs` **6875 → 5823 行**，无单函数超过 300 行。
  - 菜单与菜单控件（`MenuRow` / `menu_item` / `menu_frame` / `menu_separator` / `check_item`）迁到
    `crates/app/src/bin/folio/menus.rs`。
  - **`Command → TextCommand` 收敛到一处**：`Command::text_command()` 是唯一的映射，菜单、快捷键与命令面板
    共用它；此前菜单（`main.rs`）与命令面板（`run_command`）各写一份映射，改一处容易漏另一处。
    `TextCommand::TableCell` 不在 `Command` 枚举里（只有 Tab 键用），仍走 `apply_command`。
  - **表格边界判定统一到严格模型**：`commands::table_rows` 改用 `table_model::tables()`，与网格渲染同一套规则。
    行为因此**收紧**：列数与表头不匹配的行、围栏代码块里的管道表格不再算表格；表格上方有无关含 `|` 行时
    反而能正确识别。影响路径是 Tab 键的单元格导航与增删行列、列对齐。
  - **删除死代码** `table_model::replace_cell`（只被自己的测试调用；生产路径是 `table_grid::restore_cell`）。
  - 新增回归测试：命令映射一致性、每个命令恰好被处理一次、连续输入、IME 候选提交、命令改写后重排、
    **AccessKit 无障碍树**（编辑器正文确实进入了无障碍树）。测试数 528 → 534。
  - **覆盖率**：CI 运行时实测行覆盖率 **77.16%**（Windows 本地实测 76.93%，区域 77.99%，函数 81.15%），
    门槛从 75 提到 **76**（原 75 对 75.13 的余量只有 0.13pp，现在有 1.16pp）。
    **分支覆盖率没有纳入门禁**：`cargo-llvm-cov` 0.9.4 没有 `--fail-under-branches` 选项，
    它的 `--branch` 标注 unstable，需要 nightly 工具链与 `-Zbranch-coverage`；stable 上采集不到分支数据
    （`llvm-cov` 报告的 Branches 列全为 0）。要加分支门槛需要专门引入 nightly 覆盖率工具链。

- **2026-12-25：GitHub 仓库与本地目录改名 Folio。**
  - GitHub 仓库 `TheQYQ/ColaMD` 改名为 **`TheQYQ/SodaMD`**（旧地址由 GitHub 自动重定向，新地址可用）；仓库简介同步改为
    "Folio is a simple and refreshing Markdown editor."；本地 `origin` 指向 `git@github.com:TheQYQ/SodaMD.git`。
  - 仓库内**活链接**同步更新：`README.md` 的 CI 徽章、`SECURITY.md` 的安全报告地址、`.github/ISSUE_TEMPLATE/config.yml`
    的两个 contact link、`packaging/windows/Folio.iss` 的三个 URL（发布者/支持/更新）。
  - 本地工作目录由 `D:\owner\ColaMD` 改名为 `D:\owner\SodaMD`。
  - **历史记录不改写**：`CHANGELOG.md`、`docs/plans/`、`docs/benchmarks/` 中出现的 `ColaMD`/`colamd` 是当时的测量事实与
    计划原文，予以保留；`AGENTS.md` 中的 `%APPDATA%\colamd` 指原版 Electron 应用的真实目录，更不能改。

- **2026-12-24：Folio 品牌重塑与 UI 视觉升级（v0.4.0）。**
  - 全量改名为 **Folio**：workspace crate 改为 `folio-{app,config,document,fs,markdown,theme}`，二进制改为 `folio` / `Folio.exe`，
    配置目录改为 `%APPDATA%\folio`（环境变量 `FOLIO_CONFIG_DIR`），隔离目录改为 `.folio-trash`，恢复快照魔数改为 `SDMDREC1`，
    安装包脚本改为 `packaging/windows/Folio.iss`（`Folio-0.4.0-setup.exe`），CI/Release 与活跃文档同步更新。GitHub 仓库 URL 暂保留 `TheQYQ/ColaMD`（2026-12-25 已改名为 `TheQYQ/SodaMD`）。
  - 默认主题强调色切换为清爽冰蓝（浅色 `#1E78D6` / 深色 `#5BA4F5`，满足 WCAG AA 对比度与中性色守卫），错误红仅留给错误态；
    重绘原创 Folio 主图标（白纸圆角方 + 冰蓝渐变 `S` + 气泡）、`.md` 文件图标（折角白纸 + 冰蓝底条 `M↓`）与应用内 `brand_mark`。
  - 完成阶段 1–3 UI 美化：集中式 Design Tokens、顶部菜单/胶囊页签与居中短指示条、侧栏分段控件与空状态引导、融合式状态栏、
    Markdown 排版/块装饰/横线表格、统一 1.5px 线性矢量图标模块 `icons.rs` 与状态栏主题切换按钮。
- **2026-12-24：素材清理与分段预览收尾。**
  - 新增“清理未引用图片”：`folio-fs` 提供 `assets_dir`、`list_images` 与 `quarantine_images`；`editor/assets.rs` 汇总磁盘、
    打开标签与当前缓冲区，按文件名保守匹配引用，当前文档缓冲区优先于旧磁盘文本。文件菜单与命令面板均可触发，确认后把未引用图片
    移入 `<文档名>.assets/.folio-trash/quarantine-…/`，不直接删除；校验失败或移动失败会回滚并保留原文件，隔离目录可手动恢复。
    当前文档未保存时不开放清理；扫描工作区与当前文档所在目录内的 `.md` / `.markdown` / `.txt`，跳过隐藏目录、依赖目录、
    `.assets` 与符号链接目录；没有路径的未保存标签文本也会参与引用保护。
  - 修复含表格分段视图的预览回退：图片与公式块仅在真实编辑焦点下显示源码，失焦后不再沿用残留的 `TextEdit` 光标，
    恢复渲染预览。新增 2 个 app 回归测试。
  - 新增 12 个 app（`editor/assets.rs`，其中 2 个 Unix 专用）、12 个 fs 测试；Windows 下 workspace 524 项测试通过
    （app 344、config 12、document 48、fs 53、markdown 50、conformance 3、theme 14），四道门禁与 `cargo deny` 通过。
    实机验证了未引用图片清理、隔离落盘与图片失焦预览恢复。
- **2026-12-24：媒体写作闭环。**
  - 新增本地图片资产目录 `<文档名>.assets/`：菜单/命令面板插图、拖入图片与 Ctrl+V 图片剪贴板统一保存到文档同级目录，
    并以相对路径插入 Markdown；同名文件自动加数字后缀，未保存文档、路径穿越与非图片扩展名会被拒绝。拖入非图片文件
    仍按打开文件处理，拖放悬停时显示提示。
  - 图片粘贴在 Ctrl+V 的 V 键释放时识别：`egui-winit` 0.29 会吞掉粘贴键按下（仅当剪贴板有文本时才生成
    `Event::Paste`），纯图片剪贴板只剩 keyup。触发还要求正文编辑器拥有真实焦点（表格分段模式用 `has_text_focus`，
    不把单元格焦点当正文）。实机验证了普通页与含表格页的粘贴、资产落盘和相对引用保存。
  - HTML 导出把可读取的本地图片内联为 data URI（相对路径按文档目录解析，远程 URL 与 data URI 保持原样，
    缺失图片保留原链接并提示）；状态栏报告内嵌/缺失数量。PDF 仍走原有导出。
  - 新增 4 个 app、8 个 fs、8 个 markdown 测试；workspace 500 项测试通过（app 332、config 12、document 48、
    fs 41、markdown 50、conformance 3、theme 14），四道门禁全绿。
- **2026-12-24：视口虚拟化复核（R1 与 P1）。**
  - R1：`VirtualScroll` 的手动接管判定只认本帧新输入（非 repeat 的新按键、新指针按下、滚轮、文本、IME、触摸），不再把 `keys_down`、修饰键或按住的鼠标按钮当作新操作；查找栏 Enter 触发的跳转不会被仍按住的 Enter 提前取消。新增 3 个回归测试，覆盖按键保持、真正新按键取消、同键 repeat 不取消；workspace 480 项测试通过（app 328、config 12、document 48、fs 33、markdown 42、conformance 3、theme 14），四道门禁全绿。
  - P1：临时 release trace（n=2，5MB，探针未入库）启动后仅 6/12 帧，首帧 595.1/614.6 ms，其余每帧 14.4–16.8 ms，约 1.0–1.2 s 后进入零更新静置；关窗 93 ms、退出码 0。原有“每帧秒级重排 + 持续重绘”已由视口虚拟化消除；剩余轻量帧来自滚动条动画、viewport 指令和 egui 启动双帧，本轮不改。详见 [P1 复核](benchmarks/2026-12-24-p1-recheck.md)。
  - 非表格文档的段落级虚拟化本轮未启用：独立评估显示会破坏跨块方向键/拖选、Ctrl+A、撤销锚点与列表/引用 Enter 等编辑语义，需专门编辑模型设计；现有虚拟化仍只对含表格的非源码文档生效。
- **2026-12-24：含表格大文档的分段视口虚拟化（P0）。**
  - `editor/view.rs` 的 `segmented_view` 只为视口上下半屏内的段落/表格条目构建编辑器与单元格，离屏条目用估算高度占位；`VirtualCache` 按内容哈希与宽度、字号、主题缓存实测高度；`VirtualScroll` 在跳转后逐帧校正位置，并在显式选择、编辑、revision/epoch/pass 变化、鼠标滚轮、IME 或离开编辑器时失效。显式 pending 与真实 widget 焦点优先；未测量块采用保守可见性逻辑。只对含表格的非源码文档生效，无表格仍走原 `text_view`。
  - 最终 release（56,662,528 B，SHA-256 `fac1f6a3…`）官方 7 样本：5MB 启动中位数 3570.2 → 900.9 ms，settle 工作集 836.3 → 107.4 MiB，关闭 10470 → 102 ms；20 s 静置 A/B 中表格密集 5MB 文档关闭从 3/3 次 30 s 超时变为 113 ms 且 3/3 正常退出，混合 5MB 文档关闭 629 → 112 ms（n=3/组合）。口径、证据与残余限制见 [视口虚拟化报告](benchmarks/2026-12-24-viewport-virtualization.md)。
  - 新增 6 个回归测试，workspace 477 项测试通过（app 325、config 12、document 48、fs 33、markdown 42、conformance 3、theme 14），四道门禁与 release 构建通过。P1 启动重绘风暴的根因未在本期修改；编辑时全量哈希、估高/spacing 漂移与键盘保持状态取消 latch 等已记入报告残余风险，不能宣称连续键入/真实 IME 已实测。
- **2026-12-23：release 性能剖析与干净关闭快路径。**
  - release 基线与 debug 同一量级：5MB 文档启动中位数 3570.2 ms、稳定工作集 836.3 MiB、关闭 10.470 s（n=7）。临时 trace 显示 5MB 首帧 `update` 3.53 s，其中分段布局循环 2.54 s；之后 4 帧仍各 2.35–2.59 s，然后经启动重绘风暴才静止。工作集主体是 egui/eframe 0.29 全量 `Galley` 字形缓存（模型估算，未做堆剖析），不是解析器或撤销栈。详见 [release 性能报告](benchmarks/2026-12-23-release-profile.md)。
  - 干净关闭快路径：`update` 收到关闭请求且无脏标签时跳过 UI 构建，`on_exit` 照常收尾；有未保存改动仍走保存/放弃/取消提示。5MB 静置 20 s 后关窗同会话 A/B 中位数 2845 ms → 728 ms；但启动风暴未结束时关窗仍约 9 s，需视口虚拟化才能根治。
  - 下一步建议为分段/表格视口虚拟化（P0）与启动重绘治理（P1）；本次未实现虚拟化。新增测试 2 项（app 315，总 467）。
- **2026-12-23：首轮迭代（恢复可靠性、历史上限、默认外观与性能基线）。**
  - 崩溃恢复改为先原子写入单一 `recovery.snapshot`（带魔数与长度前缀，兼容旧 `recovery.txt`/分段文件）；写入失败保留旧快照，旧格式清理尽力而为；无未保存标签时备份会清空并移除恢复目录，避免每 5 秒重写空包。
  - 版本历史每文档仅保留最近 50 份快照（`DEFAULT_SNAPSHOT_LIMIT`），保存与恢复版本都走同一裁剪路径；整页撤销栈沿用 egui 默认每控件 100 步上界并用回归测试锁定。
  - 手写 Dark 的 `accent_soft`/`accent_soft_hover` 提高对浮层底色的对比度；ghost 与 secondary 按钮补齐悬停/按下三态；65 个生成主题未改，Light 不变。新构建实机切换 Light/Dark 正常。
  - 新增 debug 启动基线（Windows，0.3.1 / `2075f58`，每场景 7 个样本）：空编辑器启动中位数 256.7 ms、稳定工作集 72.3 MiB；5MB 文档 3802.4 ms、836.8 MiB；附带观测 5MB 正常关闭中位数 11.503 s。仅为 debug 单机基线，不是 release 门槛；测量脚本与完整口径见 [benchmarks/2026-12-23-baseline.md](benchmarks/2026-12-23-baseline.md) 和 [scripts/bench/README.md](../scripts/bench/README.md)。
  - QA 复核后补强：恢复快照损坏或不可读时显示错误并保留原快照，不再按“无恢复内容”覆盖或清理（备份循环与退出清理均跳过）；版本历史时间戳在系统时钟回拨时保持单调，避免新快照被挤出；基准报告修正绝对路径口径与峰值数据，两个基准脚本统一把启动失败、强制关闭、非零退出和错误记为无效样本。测试增至 465 项（app 313、config 12、document 48、fs 33、markdown 42、conformance 3、theme 14）。
  - 四道门禁全绿，测试 465 项。
- **2026-12-20：egui 外壳成为产品。** 外壳在 `crates/app/src/bin/folio/`（`cargo run --bin folio [文件夹] [文件…]`），
  iced 旧外壳已删除。设计 token 在 `crates/theme/src/lib.rs` 的 `Tokens`（亮暗两套，带对比度测试），字体全部内嵌在
  `assets/fonts/`（OFL）。纸张桌面式界面：菜单栏只留菜单，窗口按钮自绘在菜单栏右端，文档标签栏只占内容窗格，
  侧栏内自绘文件/大纲页签，居中纸页（上沿紧贴标签栏，仅下角圆角）；菜单栏/标签栏/侧栏/底栏同色，文档画布深一档，纸页最亮，层间 1px 分隔线；
  品牌红用于主动作与选中态，错误红只留给错误。窗口去掉系统边框（`with_decorations(false)`）：菜单栏空白处拖动、
  双击最大化、四边与四角拖动缩放（`ViewportCommand::StartDrag` / `BeginResize`），Win11 下用 DWM 属性补回圆角
  （`chrome.rs` 里唯一一处平台 `unsafe`，另用于系统 PDF 打印）；深色壁纸下系统阴影不可见，仍不能靠拖到屏幕边缘吸附。
  主题菜单已接入全部 65 个 CSS 生成预设（可切换、可记忆）。`main` 受保护，改动走 `develop` → PR → `main`。
- **2026-12-21：现代编辑器套件、数学公式与编辑体验补完。**
  - 外观与性能：石墨中性面 + 可乐红 `Tokens`（亮暗两套对比度守卫）；Markdown 语义分段按 `Tab::revision` 缓存。
  - 表格与导出：真正的表格 widget（`editor/table_grid.rs` + `commands/table_model.rs`），每个单元格是独立 TextEdit，
    Tab/Shift+Tab 跳格、末行 Tab 续行、失焦提交，只回写该单元格源码范围；查找替换、撤销、版本恢复、外部修改和关闭
    都不会丢表格数据。GFM HTML 导出补齐表格对齐与 thead/tbody、任务列表复选框、引用与 alert 转义、自动链接字面量
    与内联 HTML tagfilter。`pdf_export.rs`（printpdf 0.14）导出 A4 PDF，内嵌 Inter / Noto Sans SC / JetBrains Mono /
    Noto Emoji，中英文可选中可搜索，表格、代码、图片、页码齐备，原子写盘；“打印”把临时 PDF 交给系统 PDF 处理器。
  - 编辑：数学公式（`editor/math.rs`）渲染行内 `$…$` 与展示 `$$…$$`，源码始终留在缓冲区，光标行恢复原文，解析失败的
    公式保持源码可见；Enter 续写列表、任务列表与引用（嵌套标记、围栏代码、任务框重置、有序编号上限，表格与代码块内
    不误触）；格式菜单与命令面板新增“图片…”插入；命令面板扩至 72 条，补齐 Ctrl+Shift+M 数学块；编辑菜单接入
    撤销/重做，剪切进入撤销栈；列表/任务/引用续行悬挂缩进（`layout::hang`）；表格单元格支持行内 `$…$` 与 Ctrl+Click
    链接；大纲修正多行 Setext 标题、表格/HTML 边界与引用识别。
  - 稳健：分段视图在文本改写后用新 spans 重排；文件监听补外部原子替换与删除；原子写使用唯一临时名并清理失败残留；
    允许仅改大小写的重命名；配置加载剥 UTF-8 BOM 并安全处理空环境目录；版本历史失败时不留孤儿。
  - 许可改为 MITNC-1.0（MIT + NO CLAUDE 排除条款；`LICENSE` 与 Cargo 元数据同步）；新增独立 Markdown 文档图标，
    Windows 安装包可选注册文件关联。表格编辑、亮暗主题和 PDF 文本层已实机验证。
- **2026-12-22：补齐剩余编辑体验缺口**（`feat/remaining-gaps`，Lead 与多名子代理按不重叠写域并行完成，独立只读 QA 复核）。
  数学公式补齐矩阵族、`cases`、`aligned`/`gathered`/`split` 等环境、`&` 分列、`\\` 分行与 `\\[..]` 行距、
  `\newcommand`/`\renewcommand`/`\def` 宏（#1–#9，预算上限）、`\binom`、`\sqrt[n]{x}`、`\overline`/`\underline`
  与重音、字体命令与常用算子名（递归深度、宏展开字符数与行距均有上限，畸形/超限输入返回 `None` 保留源码）；
  表格单元格支持行内 `$…$`、单行 `$$…$$` 与环境；多行展示 `$$…$$`（含 `\\`、环境或 CRLF）按一个居中公式排版；
  悬挂缩进在窄窗口按剩余宽度重新折行（`layout::hang_fitted`，最多 4 次，保留 elided 与无溢出快路径）；IME 组合输入
  守卫（`main.rs` 的 `raw_input_hook`）；Enter 续写覆盖缩进分隔行、列表项内表格与引用，并按 pulldown-cmark 的 HTML
  块规则区分内联与块级 HTML。四道门禁全绿，当时测试 456 项（app 305、config 12、document 44、fs 33、markdown 42、
  conformance 3、theme 17）。
- **2026-12-22：清理废弃内容。** 删除未使用的 `crates/theme/src/css_parser.rs`（旧 CSS 解析器）、iced 时代遗留的
  `Theme` 手写构造器与 `Strings` 辅助方法、`Block::is_leaf`、`Images::new` 及 `table_model` 的旧 re-export；
  删除未引用的 `assets/icons/icon.icns`、旧 Electron 徽标 `assets/icons/logo-96px.png` 与未被 build.rs 收录的
  `assets/themes/codemirror/one-dark.css`；删除已完成的 `docs/superpowers/` 计划/规格、仓库内的 `.tmp_review` /
  `.zcode` / `.screenshots` 临时目录与 19 个已合并本地分支；修正 HANDOFF、AGENTS、README、字体说明等过期文档。
  四道门禁全绿，当时测试 451 项（app 304、config 12、document 44、fs 33、markdown 42、conformance 3、theme 13）。
- **2026-12-22：CI/CD 强化。** 主 CI 扩为 fmt / clippy / test / test-release / build / docs /
  MSRV 1.98 / unused-deps / workflow-lint / coverage / security / installer dry run / 聚合 `gate`
  共 13 个检查，所有解析依赖的 Cargo 命令加 `--locked`；新增每日 `audit.yml`、Dependabot、`deny.toml` 与
  `.cargo/audit.toml`。发布 tag 必须等于 workspace 版本且位于 `origin/main` 历史，先复用完整 CI，
  再产出附带 `SHA256SUMS.txt` 的安装包；`main` 的必需检查为 `CI gate`。覆盖率基线：行 75.13%
  （22532 行，覆盖 16929 行），CI 阈值 75%。MSRV 声明改为 1.98：CI 实测 1.91 在 `azul-css 0.0.24` 的
  `Option::map_or_default` 上失败（该 API 1.98 才稳定，而 crate 未声明 `rust-version`）。四道门禁全绿，当时测试 451 项。
- **2026-12-22：项目文档同步。** 按当前工作树复核交接文档、交接提示词与文档索引：测试基线统一为 452 项
  （app 305、config 12、document 44、fs 33、markdown 42、conformance 3、theme 13）；架构树移除已删除的 CSS 解析器，
  补上 `docs/plans/` 与 `assets/fonts/README.md`；安装包说明逐项对照 `packaging/windows/Folio.iss` 校正；
  交接提示词改用仓库根相对路径并补充分支/提交规范与 README 双语（中文默认）规则；`docs/README.md` 补全全部文档索引。
- **2026-12-23：全局界面缩放。** `Ctrl+滚轮`沿用 egui 的平滑缩放增量，与 `Ctrl+=`/`Ctrl+-`/`Ctrl+0`、视图菜单及命令面板
  共同缩放整个界面（50%–200%），不再改动编辑器字号。`preferences.json` 新增 `zoom_factor`，窗口逻辑尺寸随缩放同步记录，
  重启时保持窗口物理大小并恢复缩放比例。四道门禁全绿，测试 453 项（app 306、config 12、document 44、fs 33、
  markdown 42、conformance 3、theme 13）。
- **2026-12-23：README 改为中英文双文件。** 根目录拆分为 `README.md`（简体中文）与 `README.en.md`（English），
  两文件顶部通过可点击链接互相切换；移除“简体中文（默认）”文案与中文 README 内附带的英文全文，并同步更新
  AGENTS、CONTRIBUTING、交接提示词、文档索引与 PR 模板中的 README 规则。
- **2026-12-23：文档页签与纸页对齐。** 文档标签栏与居中纸页共用阅读列，页签从纸页左缘起排；纸页取消顶部留白，
  上沿紧贴标签栏并改为上直下圆，选中页签与纸页连成一体，不再在新建文档时露出错位的圆角与灰缝。

---

## 一、项目概况

原版 Folio 是 Typora 式 WYSIWYG Markdown 编辑器（Electron + Vue 3 + muya TS 引擎）。
本项目在仓库根目录用 Rust 完整重写（egui 0.29 + eframe），**无 Chromium、无 GPL**。

| 维度 | 原版 | Rust 重写 |
|---|---|---|
| 运行时 | Electron（Chromium + Node） | egui 0.29 + eframe |
| 编辑引擎 | muya（~30k 行 TS） | folio-app 的 egui 编辑器（Rust） |
| Markdown 解析 | forked marked | pulldown-cmark 0.13 |
| 主题 | 65 个主题 CSS | 32 个编辑器主题生成预设（另有保留的 Prism/导出样式源文件）+ 手写 Light/Dark 兜底 |
| 协议 | MIT | MITNC-1.0（MIT + NO CLAUDE 排除条款） |

---

## 二、构建与测试

```sh
# 构建
cargo build --workspace

# 运行（打开编辑器窗口）
cargo run --bin folio

# 四道门禁（CI 也跑这些）
cargo fmt --all -- --check    # 格式
cargo clippy --workspace --all-targets -- -D warnings  # lint
cargo test --workspace         # 测试
cargo build --workspace        # 编译
```

**测试**：`cargo test --workspace` 全绿（793 通过、13 忽略，2026-12-31 复核；app 564/11、config 15、document 55/1、fs 79、markdown 58/1、conformance 3、theme 19）

**CI**：`.github/workflows/ci.yml`（fmt；clippy / test / test-release / build 在 ubuntu + windows；
另有 docs、MSRV 1.98、unused-deps、actionlint、coverage（`--fail-under-lines 76`）、security
（cargo audit + cargo deny）、Windows 安装包干跑，以及聚合检查 `CI gate`——`main` 的必需状态检查）。
`.github/workflows/audit.yml` 每日跑依赖审计；`.github/dependabot.yml` 每周提 Cargo / Actions 升级 PR。
发布由 `.github/workflows/release.yml` 在完整 CI 通过后执行，tag 版本必须等于 workspace 版本且位于
`origin/main` 历史，产物附带 `SHA256SUMS.txt`。

**发布注意（2026-12-31 复核）**：`v0.5.1` 已发布（PR #270 合并入 `main` 后由标签触发 Release）；`0.6.0` 汇集了 Folio 改名与折页图标/选择器、UI 视觉打磨、TeX Live 集成、软件渲染空闲 CPU 修复、2026-12-28 → 2026-12-31 维护批次与产品体验/质量收尾批次（会话恢复、工作区全局替换高级选项与持久化撤销栈、表格续行缩进、复杂文档基准与优化、无障碍审计及第一批修复）以及文档清理。已将 `Cargo.toml`/`Cargo.lock` 升至 `0.6.0` 并将 `CHANGELOG.md` 整理为 `## [0.6.0] - 2026-12-31`，经 PR 合入 `main` 后推送 `v0.6.0` 标签触发发布。

---

## 三、crate 架构

```
Folio/
├── Cargo.toml           # workspace（6 crate）
├── assets/
│   ├── fonts/           # 内嵌字体（OFL；清单与许可见 README.md）
│   ├── icons/           # 应用与 Markdown 文档图标（app.svg / icon.ico / icon.png / document.*）
│   └── themes/          # 32 个编辑器 *.theme.css（另有保留的 31 Prism 语法主题 + 2 导出样式源文件；build.rs 只解析编辑器主题）
├── crates/
│   ├── app/             # 二进制 folio：egui 外壳 + 编辑器（菜单/侧栏/标签/设置/主题/PDF 导出）
│   ├── document/        # 块树模型（Block 枚举 + ListItem）
│   ├── markdown/        # pulldown-cmark 解析 + 序列化 + HTML 导出
│   ├── fs/              # 编码探测 + 原子写 + 文件监听
│   ├── theme/           # 设计 token Tokens + 主题模型 + build.rs 只从编辑器主题 CSS 生成 32 个预设
│   └── config/          # 设置持久化
├── docs/                # README.md（索引）+ HANDOFF.md（本文件）+ HANDOFF_PROMPT.md + HANDOFF_MAINTAINABILITY.md + DOMAIN.md + audits/ + benchmarks/ + samples/
├── .maintainability/    # collect_mi.py（纯标准库）+ observations.jsonl + MI_REPORT.md
└── .github/             # CI、issue 表单、PR 模板
```

---

## 四、已完成功能

### 编辑内核（`crates/app/src/bin/folio/editor/`）
- ✅ 光标/选区/键盘/鼠标/滚动（egui TextEdit + 自绘装饰）
- ✅ IME 输入（中文）；组合输入守卫在 `main.rs` 的 `raw_input_hook`
- ✅ undo/redo（块视图/表格由 `DocumentHistory` 以字节区间 delta 记录，source 模式沿用 egui `TextEdit` undoer；Ctrl+Z/Y 覆盖跨分段与单元格，上限 100 步）
- ✅ 语法高亮（syntect，~200 语言，代码块彩色 token 与语言标签胶囊）
- ✅ 源码模式、专注模式、打字机模式

### Markdown（folio-markdown + folio-document）
- ✅ 块模型：Paragraph / Heading / CodeBlock / ThematicBreak / BlockQuote / List；表格与脚注定义等保留为 `Raw` 文本
- ✅ 解析 + 序列化往返；解析器启用 GFM 扩展（表格、删除线、任务列表、GFM 自动链接），表格以规范化的管道表格原文保留在块树里
- ✅ 块树往返一致性 672/672 = 100%（断言锁在 100%，只升不降）
- ℹ️ **块树不是编辑器的运行时模型**：它只支撑上面的一致性语料（`crates/markdown/tests/conformance.rs` 是 `parse`/`serialize` 的唯一调用方）。
  编辑器运行时以 `Tab.text` 为唯一真源，经 `editor::markdown::spans`（pulldown-cmark 的字节区间 + 样式标志）进入排版；app 侧只从 `document` 取 `history` 与 `outline`。
- ✅ GFM HTML 导出：表格对齐与 thead/tbody、任务列表复选框、引用与 alert 转义、自动链接字面量与内联 HTML tagfilter；
  一致性 672/672 = 100%（断言下限 672，只升不降）

### WYSIWYG 渲染与导出（`crates/app/src/bin/folio/editor/`）
- ✅ Markdown 语义着色与定界符隐藏（标题/列表/引用/代码块/表格/图片/脚注/front matter 排版；光标行恢复原文）
- ✅ 行内格式（粗体/斜体/代码/链接等）；数学公式 `$…$` / `$$…$$`（内置 TeX 子集含多行与矩阵/`cases`/`aligned` 等环境；检测到本机 TeX Live 时优先用 `latex` + `dvipng` 渲染完整公式并缓存，失败/无工具回退内置子集）；
  分式横线与根号用画笔绘制，公式源码留在缓冲区，光标所在行/光标触及的公式恢复原文，解析失败保持源码可见
- ✅ 完整 LaTeX/TeX Live 可选集成（`.tex` 文档、公式导言区、异步缓存、HTML/PDF 公式导出、设置与诊断对话框；不捆绑 TeX Live）
- ✅ 任务列表复选框可点击；列表、任务与引用的续行按标记宽度悬挂缩进（`layout::hang`，窄窗口用 `layout::hang_fitted` 重排）；表格渲染态/已提交单元格复用同一悬挂缩进，编辑态单元格仍为独立 `TextEdit`
- ✅ 表格 widget（`editor/table_grid.rs` + `commands/table_model.rs`）：列对齐、列线、Tab/Shift+Tab 跳格、末行 Tab 续行、
  增删行列、失焦提交；单元格内链接 Ctrl+Click；表格工具栏可增删行列、设置列对齐
- ✅ GFM 提示块（`> [!NOTE]` / `[!TIP]` / `[!IMPORTANT]` / `[!WARNING]` / `[!CAUTION]`）画成提示底板；
  YAML front matter 画成元数据卡片（键值高亮，光标不在其中时折叠定界符）
- ✅ 图片：行内与独占图片（`editor/images.rs` 缓存纹理）；菜单、Ctrl+V / Shift+Insert 与拖入的本地图片保存到同级
  `<文档名>.assets/` 并插入相对引用；HTML 导出可把本地图片内嵌为 data URI；文件菜单与命令面板提供
  “清理未引用图片”，把未被工作区文本引用的图片移入 `<文档名>.assets/.folio-trash/`，不直接删除
- ✅ 分段视图按文档修订号缓存语义分段（`Tab::revision` 失效），文本改写后用新 spans 重排；图片/公式块仅在真实编辑焦点下显示源码，失焦恢复预览
- ✅ PDF 导出/打印（`pdf_export.rs`，printpdf 0.14）：A4，内嵌 Inter / Noto Sans SC / JetBrains Mono / Noto Emoji，
  文本可选中可搜索，表格/代码/图片/页码齐备，原子写盘；HTML/PDF 导出把 TeX Live 渲染的公式嵌入为图片（无 TeX 时保留源码）；“打印”把临时 PDF 交给系统处理器

### 文件操作（folio-fs）
- ✅ 编码探测（BOM + chardetng + UTF-8 回退）+ 编码保真写回
- ✅ 原子写（唯一临时名 + rename，失败清理残留）
- ✅ rfd 对话框（打开/保存/另存为/打开文件夹）
- ✅ notify 文件监听（外部变更/原子替换/删除自动重载 + 脏标记保护）

### UI（folio-app）
- ✅ 菜单栏（文件/编辑/段落/格式/视图/主题/帮助下拉，快捷键标注）
- ✅ 编辑器右键菜单（剪切/复制/粘贴/全选、插入与格式子菜单、表格增删行列与对齐）、选区上方的浮动格式条
  （粗体/斜体/删除线/行内代码/行内公式/链接，以及无序列表/有序列表/任务列表/引用转换，带 active 状态与 hover 反馈）、
  行首 `/` 斜杠快捷插入块（标题/列表/任务/引用/代码块/公式块/表格/分隔线/图片）
- ✅ 标签页（多文件 + 切换 + 关闭 + 脏标记；关到空显示空状态）；可拖动排序，右键菜单提供关闭其他 / 关闭已保存 / 复制路径
- ✅ 侧栏文件树与大纲（整行可点；打开文件夹、点击打开文件、Open File 按钮）
- ✅ 命令面板（Ctrl+Shift+P，71 条命令）、查找替换（Ctrl+F / Ctrl+H）、跨文件搜索与替换（Ctrl+Shift+F；Replace 模式支持 Regex、Match case、Whole word、Preserve case、NFC normalize，支持预览、按文件/单条命中选择、全部替换与按文件夹持久化的多步撤销栈，保留编码/BOM/换行、检测外部变更并跳过未保存/冲突标签）、快捷键速查表
- ✅ 可点击状态栏（换行符徽章切换 LF/CRLF、缩放徽章恢复 100%）、链接悬停地址提示、光标离开视口时大纲高亮跟随滚动、可滚过文末
- ✅ 设置面板（Ctrl+,：语言/主题、字号、行高、页面宽度、侧边栏、自动保存，以及 TeX Live 启用/目录/公式导言区/文档引擎；持久化到 `%APPDATA%\folio\preferences.json`）
- ✅ 全局界面缩放（Ctrl+滚轮 / Ctrl+= / Ctrl+- / Ctrl+0，50%–200%，重启保持）
- ✅ 无障碍与纯键盘基础：模态/命令面板/设置/恢复对话框接管并限制焦点、关闭后归还编辑器焦点并屏蔽背景快捷键；自定义控件与文本输入提供 AccessKit 名称/角色/状态，统一焦点环，错误/状态消息支持 live region 播报；仍有部分列表语义、树导航与快捷键文案治理待后续（见已知限制）
- ✅ 主题系统（build.rs 只解析含 `--editorBgColor:` 的 `assets/themes/**/*.theme.css`，生成 32 个编辑器预设 + 手写 Light/Dark；Prism 语法与导出样式源文件保留但不进入主题菜单；主题菜单可切换并记忆）
- ✅ 无边框窗口：自绘窗口按钮、拖动与缩放、Win11 原生圆角（DWM 属性；阴影由系统绘制）；Windows 上经 Win32 非客户区子类获得原生缩放边框、标题栏（Aero Snap）与 DWM 阴影（`chrome.rs`）；正常退出恢复窗口大小、已保存标签顺序与活动标签、每标签光标/滚动位置、侧栏可见/面板/根目录/展开目录及查找栏状态（未命名标签不进入普通会话，缺失/不可读路径跳过）
- ✅ 窗口图标 + Windows 可执行文件图标嵌入（winresource）；独立 Markdown 文档图标与安装包可选文件关联
- ✅ 版本历史（每文档保留最近 50 份快照）、外部修改保护、崩溃恢复（未保存缓冲区每 5 秒原子写入 `recovery/` 的单一快照，兼容旧格式；空备份清理目录；快照损坏或不可读时提示并保留原文件）、拖放打开、最近文件、编码与换行符保真、LF/CRLF 切换
- ✅ 中英双语界面（`i18n` 模块；设置面板切换并持久化）、关于对话框
- ✅ 复制 / 剪切 / 粘贴（Ctrl+C / X / V）；剪贴板图片粘贴（Ctrl+V，按键释放时触发）

---

## 五、已知限制

- **GFM HTML 导出**：672/672 = 100%（断言下限 672）。按 GFM 规范，`(extension)` 章节使用 GFM 管线，其余章节使用 CommonMark 选项（`to_html_commonmark`）；块树往返 672/672 = 100%，两项断言下限均不可降低。
- **数学公式与 LaTeX/TeX Live**：内置 TeX 子集保留为无 TeX 回退（支持 `\overset`/`\underset`/`\stackrel`、`\phantom`/`\hphantom`/`\vphantom`、`\smash`、`\substack`、常见别名与 `split`/`flalign` 对齐；嵌套环境、非法定界符与未知环境保留源码）。检测到本机 TeX Live 时 Markdown 公式优先用 `latex` + `dvipng` 以 600 DPI 透明 PNG 渲染并缓存在 `<config>/latex-cache`，支持设置中的公式导言区（默认 `amsmath`/`amssymb`/`mathtools`/`bm`/`xcolor`，可加载本机宏包/宏）；未安装、缺少工具、超时或编译失败回退内置子集/源码。公式是位图而非可搜索矢量，DVI 管线不支持仅 XeLaTeX/LuaLaTeX 的公式导言区；不捆绑 TeX Live、不新增 Rust 依赖；公式编译默认无 shell-escape 且在隔离目录运行（openin/openout paranoid）。表格单元格支持整行围栏的连续多行 `$$...$$` 展示公式（来自 `<br>` 换行）；行内 `$...$` 跨行、空白行或 Markdown 块级结构行介入、图片/复杂多行 TeX 或解析失败保留源码。
- **`.tex` 文档**：打开/另存为/工作区树/文件夹搜索支持 `.tex`，以纯文本源码编辑（不套 Markdown WYSIWYG）；`Ctrl+Shift+L`/File 菜单/命令面板编译当前缓冲区快照（`<config>/latex-cache/build/…`，cwd 为文档目录，支持相对 `\input`），优先 `latexmk`，否则按魔法注释/设置/自动启发式选择 `pdflatex`/`xelatex`/`lualatex`，诊断与日志显示在模态对话框，成功后用系统默认 PDF 查看器打开；不新增 `.tex` 系统文件关联，不提供应用内 PDF 预览；默认无 shell-escape，需要 shell-escape 的文档会编译失败并显示诊断。
- **图片**：`Shift+Insert` 与 Ctrl+V 都支持纯图片剪贴板粘贴；撤销图片插入会把已写入 `.assets/` 的副本移入 `.folio-trash` 隔离区（不直接删除），重做时恢复；隔离区仍由用户手动管理。
- **素材清理**：只扫描已打开标签、工作区与当前文档所在目录中的 `.md` / `.markdown` / `.txt` 引用，按归一化文件名保守匹配，
  不解析远程资源或复杂嵌入语法；当前文档未保存时不开放入口。未引用图片只移动到 `.folio-trash/quarantine-…/`，不会自动删除或清空隔离区。
- **悬挂缩进**：由排版层完成，表格渲染态/已提交单元格的续行已按列表/任务/引用前缀对齐；正在编辑的表格单元格仍使用独立 `TextEdit`，不套用悬挂缩进。极窄页面会限制侧边距并在缩进放不下时回退为不悬挂布局，但单个字形宽于可用宽度时仍只能由控件裁剪。
- **IME**：组合输入守卫已有自动化状态机测试（见 `main.rs` 末尾测试，含微软拼音的候选选择与整句提交序列 `ime_ms_pinyin_*`），并在 2026-12-27 真实 Windows 窗口的微软拼音输入中验证了组合串、候选栏与提交。
- **Enter 续写**：仅在疑似表格时线性扫描前文，未在列表项内嵌 HTML 块等更罕见组合上建模。
- **大纲**：引用块/列表项内的 ATX 与 Setext 标题均已识别（容器内 Setext 依赖行首容器前缀与内容列匹配）；表格识别仍为近似模型。
- **编码保存**：打开时保留原编码；保存前检查当前编码能否表示全部字符，不能表示时原路径保存被拒绝并提示使用“另存为”（标签保持未保存，不会静默写 `&#NNNN;`），另存为会把副本切换为 UTF-8；无 BOM 的 UTF-16 文件按二进制拒绝打开（与原版 Electron 一致）。
- **打印**：Ctrl+P 生成的 PDF 交给系统 shell：注册了 `print` 动词的 PDF 处理器（Acrobat、Foxit 等）直接打印；没有的（Edge、Chrome）回退为用默认阅读器打开。系统 PDF 关联本身损坏时两种动词都会失败并报错。
- **表格边界**：列表项内表格的表头单元格与编辑命令保留容器前缀；支持无管道表体行（按单单元格行处理）以及列表内容列之后最多 3 个空格的更深缩进，标题/分隔线/主题分隔线会结束表格；表头与分隔行仍要求管道，HTML/复杂嵌套容器内的表格仍按近似模型处理。
- **冲突对话框**：只能在 Reload / Keep mine 之间显式选择（Esc 与标题栏关闭按钮忽略）；自动保存开启时选择 Keep mine 后下一次保存会覆盖外部修改；重新加载失败时保留冲突并先展示错误对话框。
- **分段模式撤销**：块视图文档的撤销/重做由 `EditorState` 的文档级 delta 栈承载（Ctrl+Z/Y 与菜单共用，跨分段/单元格）；重新加载与恢复版本会清空历史（有意）。source 模式仍使用整页 egui `TextEdit` undoer。
- **分段视图其它已知项**：查找高亮、图片/公式与虚拟 item 已按 revision 缓存；可见单元格的 `cell_text` 解析结果现在按单元格 widget id 缓存并在 `clear`/`reset` 时释放。
- **窗口**：Windows 上的原生缩放边框、标题栏（Aero Snap）与 DWM 阴影由 `chrome.rs` 的 Win32 子类提供；`WM_NCHITTEST` 命中结果与拖到屏幕左缘吸附（computer-use，2026-12-27）均已实机验证；DWM 阴影未做截图量化门禁。非 Windows 平台仍走 egui 自绘的拖动与缩放兜底。
- **性能与虚拟化范围**：所有非 source 文档都走块视图与视口虚拟化；2026-12-27 的 5MB release 复测（49/49 样本有效）启动 942–962 ms、settle 工作集约 119–120 MiB、关闭 104–112 ms，性能 gate 全部达标（报告见 [块视图关闭延迟修复与 5MB gate 复测](benchmarks/2026-12-27-block-view-close-fix.md)）。2026-12-31 新增复杂文档合成帧基线（[复杂文档帧基准](benchmarks/2026-12-31-complex-doc-baseline.md)）与逐 item 解析缓存优化复测（[复杂文档编辑/滚动优化复测](benchmarks/2026-12-31-complex-doc-optimized.md)）：优化后 `mixed-large` 1.0MB input 中位 21.7 ms、scroll p95 15.1 ms，`table-dense` input 5.3 ms，`formula-dense` input 1.8 ms；`mixed-large` 打开仍约 159 ms 且 input 中位略超 16.7 ms 帧预算，冷打开、引用/脚注/缩进结构变化触发的整文档回退、超长代码块内部编辑与剩余 `document_scan`/链接偏移开销仍是热点。数据来自进程内 egui 合成帧，不含 GPU 上传/显示/真实输入延迟，未设 CI 墙钟门槛。输入延迟/连续滚动帧时间还可运行忽略型基准 `bench_plain_editing_frames`（CPU 侧代理，方法与限制见 [scripts/bench/README.md](../scripts/bench/README.md)）。旧的 debug/release 基线仅作历史对照。
- **软件渲染降级动效**：wgpu 只枚举到 CPU 适配器（如 WARP/QXL 云桌面）时，为把聚焦空闲 CPU 从 600–1000 ms/s 降到 0，应用会关闭光标闪烁、egui 过渡动画与逐像素 dithering；这是有意的可用性取舍，硬件 GPU 路径保持完整动效。WARP 下单帧滚动/缩放填充耗时仍与面积相关（约 220 ms，见 2026-12-28 条目），无法在代码层消除。
- **重启/会话持久化**：未单独在干净 VM 重启后做持久化验证，按已接受风险处理：安装包是标准 Inno Setup 文件复制 + HKCU 文件关联，无服务/驱动/开机启动项，重启持久性由文件系统保证。正常退出保存窗口尺寸与已保存标签的顺序/活动标签/每标签光标与滚动位置、侧栏可见/面板/根目录/展开目录和查找栏状态（`session_tabs`/`session_active`/`sidebar_*`/`find_*`，旧 `session` 列表继续兼容）；未命名标签不进入普通会话，缺失/不可读路径跳过；崩溃或强杀跳过正常退出，仅周期性恢复快照覆盖未保存缓冲区。源码模式及含表格/复杂虚拟滚动文档的恢复仅由单元测试覆盖；未在本次会话渲染过的非活动标签滚动钳制会推迟到首次渲染。
- **工作区替换**：字面匹配忽略大小写（逐字符 Unicode 小写折叠，无 locale 规则）；Regex 使用 `regex-lite`（支持 `$1`/`${name}`/`$$` 展开、大小写选项与跨行匹配，不支持 lookaround、反向引用、`\p{...}` 与 Unicode `\w`，匹配与替换的类/大小写折叠按该引擎的 ASCII 语义），空模式与零宽匹配忽略。Whole word 为 Unicode-aware；Preserve case 只区分全大写/全小写/标题式，其余保留替换文本原样；NFC normalize 只做规范等价匹配并写入 NFC，关闭时保留原始字节。文件遍历沿用现有 `files_under`（跳过隐藏文件/目录与不可读/二进制文件）；文件夹搜索一次最多返回/列出 200 条命中（跨文件总计），达到上限会提示截断，Replace All 只作用于已列出并勾选的结果，超出上限需分批处理。替换与撤销会安全跳过打开且未保存的标签、以及搜索后/替换后又被外部修改的文件并报告原因；撤销栈按文件夹持久化到 `<配置目录>/replace-backups/<folder-hash>/ops` 并跨重启保留，冲突文件跳过并保留待重试，旧备份与 `manifest.tsv` 不会自动清理，UI 不提供历史列表或清理入口，需要时人工处理配置目录。
- **无障碍与纯键盘**：第一批修复覆盖模态/面板焦点陷阱与归还、控件与输入名称、焦点环、错误/导出/搜索/LaTeX 状态播报、恢复对话框关闭路径，并有 headless AccessKit 回归测试；未在 Windows Narrator/NVDA 下实机验证。剩余未完成项包括编辑器 Tab 焦点陷阱的完整替代路径（F-02）、命令面板/文件夹搜索/查找列表语义（F-07）、文件树/大纲树导航（F-08）、右键菜单键盘入口（F-09）、设置分段/步进器完整语义（F-10）、快捷键帮助与绑定同源（F-11）、中英文案清理（F-12）；高对比度与缩放下的焦点环也未实测。
- **版本历史**：每文档最多保留最近 50 份快照，超出部分会被删除，不能当作无限归档；需要长期保留时应另存或纳入备份。

---

## 六、关键约束

- **不打包 Chromium / Electron**（用户明确要求）：GUI 必须是纯 Rust（egui 0.29 + eframe，`crates/app/src/bin/folio/`）
- **不引入 GPL 依赖**（用户拒绝 GPL）：第三方依赖只用 `deny.toml` 允许的宽松许可（MIT、Apache-2.0、BSD、MPL-2.0、BSL-1.0 等）；项目自身许可为 MITNC-1.0（MIT + NO CLAUDE 排除条款）
- **GFM 一致性只升不降**：块树往返锁 672/672（100%）；GFM HTML 导出断言下限 672/672（100%）
- **四道门禁必须全绿**：fmt / clippy -D warnings / test / build

---

## 七、原版参考（别删）

> 原版 TypeScript 项目 2026-12-19 起收进 `Folio\acrhive\`，2026-12-20 再归档到仓库外的
> `D:\code\VibeCoding_Self\tmp\acrhive\`（不会删除，构建与测试都不依赖它）。
> 主题 CSS 与 GFM 语料已复制进本工程，构建不再依赖原版目录。

| 路径 | 用途 |
|---|---|
| `assets/themes/**/*.theme.css` | 65 个主题 CSS：32 个编辑器主题（build.rs 生成 32 个预设）+ 31 个 Prism 语法主题 + 2 个导出样式（后两者仅保留为源文件，不生成预设；已从原版复制进来） |
| `crates/markdown/tests/fixtures/gfm-spec-0.29-gfm.json` | GFM 一致性语料（已从原版复制进来） |
| `D:\code\VibeCoding_Self\tmp\acrhive\packages\muya\test\spec\expected-failures.json` | 原版 muya 的回归锁清单 |
| `D:\code\VibeCoding_Self\tmp\acrhive\packages\desktop\static\` | 图标、locale、preference.json |
| `D:\code\VibeCoding_Self\tmp\acrhive\packages\muya\src\` | 原版 muya 引擎源码（行为参照） |

---

## 八、下一步建议

按优先级：

1. **GFM HTML 一致性**：672/672 已锁定，断言下限 672；`to_html_commonmark` 覆盖非扩展章节，
   `(extension)` 章节使用 GFM 管线。修改导出路径时保持两项断言不下降。
2. **数学与 LaTeX/TeX Live**：Markdown 公式已支持本机 TeX Live 优先 + 内置子集回退，`.tex` 文档可完整编译并在系统 PDF 查看器预览；DVI 公式管线不支持 XeLaTeX/LuaLaTeX 专属导言区，公式为位图缓存。后续可在不破坏「解析不了就保留源码」与异步回退约定的前提下评估矢量/应用内 PDF 预览；TeX Live 相关限制与缓存位置见第五节。
3. **编辑体验与性能**：真实微软拼音 IME 已做实机回归；表格渲染态/已提交单元格的悬挂缩进已修复，正在编辑的单元格仍受独立 `TextEdit` 限制；极端宽度下单个超宽字形只能依赖控件裁剪。复杂文档已完成逐 item 解析缓存优化：`mixed-large` input 中位 162→21.7 ms、scroll p95 152→15.1 ms，但 `mixed-large` 冷打开约 159 ms、input 仍略超 16.7 ms 预算；下一步可针对冷打开/整文档解析回退与剩余 `document_scan`/链接偏移做分段计时，复测方法见 `docs/benchmarks/2026-12-31-complex-doc-baseline.md`、`docs/benchmarks/2026-12-31-complex-doc-optimized.md` 与 `scripts/bench/README.md`。
4. **可维护性观测与模块化重构**：按 [HANDOFF_MAINTAINABILITY.md](HANDOFF_MAINTAINABILITY.md) 的流程，从 `.maintainability/observations.jsonl` 最新记录的 `lowest_functions` 选取低 MI 函数做小步等行为拆分，每次提交后追加观测并复核行覆盖率；截至 2026-12-31 共 86 条观测，project MI 46.25，行覆盖率 83.07%。
5. **无障碍与键盘路径**：第一批修复已覆盖 F-01 模态/面板焦点陷阱与归还、F-03/F-04 控件与输入名称、F-05 焦点环、F-06 错误/状态播报、F-13 恢复对话框关闭与初始焦点及 F-14 回归测试（见 [accessibility-keyboard-2026-12-31.md](audits/accessibility-keyboard-2026-12-31.md) 与 HANDOFF 近期变更）。后续优先补 F-07 列表/选中语义、F-08 文件树/大纲键盘导航、F-09 右键菜单键盘入口、F-10 设置分段/步进器语义、F-11 快捷键文案同源、F-12 中英文案清理与 F-02 Tab 焦点陷阱的替代路径，并在 Windows Narrator/NVDA 下实机复核。
6. **发布 `v0.6.0`**：workspace 版本已升至 `0.6.0` 并整理 `CHANGELOG.md`；合入 `main` 后推送 `v0.6.0` 标签触发 GitHub Release。

**Windows 安装包**（`packaging/windows/Folio.iss` 是 Inno Setup 脚本）

- 应用名 `Folio`，图标 `assets/icons/icon.ico`，版本由 `/DAppVersion=x.y.z` 传入
- 输出 `dist/Folio-<version>-setup.exe`（本地每次打新安装包前应先清理 `dist/` 下的旧安装包，如 `*-setup.exe`、`*-portable.zip`、`SHA256SUMS.txt`）；`DefaultDirName={autopf}\Folio`，脚本未设 `PrivilegesRequired=lowest`，
  按 Inno Setup 默认需管理员权限，实际通常安装到 `Program Files\Folio`（不是 `%LOCALAPPDATA%\Programs\Folio`）
- `[Tasks]` 提供 `desktopicon`（桌面快捷方式）与 `markdownassociation`（`.md` / `.markdown` 文件关联），两项默认都不勾选
- `[Files]` 只向 `{app}` 复制 `target/release/folio.exe`（重命名为 `Folio.exe`）、`assets/icons/document.ico` 与
  `LICENSE`（不是整个 `assets/icons` 目录）
- 勾选文件关联时写注册表：`HKCU\Software\Classes\Folio.Markdown`（默认值、`DefaultIcon`、`shell\open\command`），
  在 `.md` / `.markdown` 的 `OpenWithProgids` 下登记 `Folio.Markdown`，并把这两个扩展名的默认值设为
  `Folio.Markdown`；Windows 的每用户 `UserChoice` 优先于这些键，用户仍可在“设置 > 应用”中切换默认程序
- `.github/workflows/release.yml`：推 `v*` 标签发布，或手动触发只上传 artifact；版本号必须是纯 `x.y.z`，
  tag 必须等于 workspace 版本且提交位于 `origin/main` 历史；先复用完整 CI，再编译 release 的
  `folio.exe` 并用 Inno Setup 打包，生成 `dist/SHA256SUMS.txt` 与安装包一起发布
- **代码签名证书**：需要 Authenticode Code Signing X.509 证书（含 codeSigning EKU 与私钥）。公开分发通常购买 OV/EV
  代码签名证书（经 CA 身份验证）；现代公共 CA 新证书要求私钥保存在硬件令牌/HSM 或云签名服务中，不能导出标准 PFX。
  当前工作流的 `WINDOWS_CERTIFICATE_BASE64`（PFX 的 Base64）+ `WINDOWS_CERTIFICATE_PASSWORD` 适用于可导出 PFX 的证书；
  若使用硬件令牌/云签名，应改用相应签名服务的 GitHub Action/凭据（如 SignPath、Azure Trusted Signing、DigiCert KeyLocker 等）。
  自签名证书仅适合内部测试，不能消除 SmartScreen 的未知发布者提示；签名成功后仍需积累 SmartScreen 声誉。

---

## 九、技术备忘

- **`winresource` 的路径**要用 `canonicalize()` 且从 `CARGO_MANIFEST_DIR` 上跳两级到仓库根
- **build.rs 的 `env!("CARGO_MANIFEST_DIR")`** 在 `crates/theme/` 下，指向仓库根要上跳两级（`../../assets/themes`）
- **`encoding_rs` 锁在 `=0.8.35`**：0.8.40+ 的构建脚本依赖 `rustversion`，其
  `build_script_build.exe` 在 Windows 上会被卡巴斯基误报为 `HEUR:Trojan.Win32.Sdum.gen` 并阻止执行；
  升级前先用 `cargo tree -i rustversion` 确认 Windows 构建图里已没有它
