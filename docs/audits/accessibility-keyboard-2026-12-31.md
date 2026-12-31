# SodaMD 无障碍与纯键盘路径审计（2026-12-31）

- 审计分支：`docs/a11y-keyboard-audit`（worktree `target/wt-next-a11y`，基于 `origin/develop` `bb1fd13`）
- 审计范围：`crates/app/src/bin/sodamd/` 的 `main.rs`、`widgets.rs`、`dialogs.rs`、`menus.rs`、`style.rs`、`editor/view.rs`、`editor/table_grid.rs`，`crates/app/src/i18n.rs`，以及本地依赖 egui 0.29.1 / eframe 0.29（`Cargo.toml:15` 启用 `accesskit`）的焦点与 AccessKit 实现。
- 方法：逐行静态阅读 + 依赖源码对照 + 仓库内既有测试/断言核对。**未修改任何产品代码**。
- 未验证项（诚实声明）：
  - **未做 Narrator / NVDA / Orca 等屏幕阅读器实测**。所有“读屏不会播报/名称缺失/焦点不移动”的结论来自 egui 0.29.1 的 AccessKit 节点生成与焦点代码推演，实机读屏行为仍可能在平台桥接层有差异（例如 Windows UIA 对 `Role::Button`/`Toggled` 的具体播报顺序）。
  - **未启动应用做按键抽查**。本报告的“复现”均为源码推演路径；标记为“待实机确认”的项目建议在带辅助技术的 Windows 环境复核。
  - 未审计平台原生窗口装饰、文件对话框（`rfd`）、输入法候选窗、系统高对比度/缩放模式，也未审计源码模式的全部快捷键；缩放到非 100% 时焦点环的可辨识度未实测。
  - 审计日期为任务指定的 2026-12-31；依赖源码位置为本机 cargo registry 的 egui 0.29.1，仅供复核，不是仓库文件。

## 结论摘要

共 **14** 条发现：**Critical 1 / High 5 / Medium 5 / Low 3 / Nit 0**。

最严重的问题是**浮层/模态层没有焦点接管**：打开设置、弹窗或错误对话框后，键盘焦点仍留在背后的编辑器里，输入会继续改动正文，Tab 也会走到被遮罩的背景控件（F-01）。其次是**编辑器 TextEdit 的 `lock_focus(true)` 叠加快捷键消费 Tab**，让纯键盘用户（尤其读屏用户）难以离开编辑器（F-02）。多数自绘控件没有调用 `widget_info`、没有可访问名称，或没有键盘焦点视觉（F-03、F-05）；所有自绘文本输入框都只有占位符提示、没有程序化标签（F-04）；错误与异步状态没有任何 live region/alert 通知（F-06）。

已经做对的部分也明确列出，避免误伤：AccessKit 在 eframe 层已启用；标签、树行、大纲行、开关与分段按钮已调用 `widget_info`；`text_input`、`choice_button`、`toggle_switch` 和编辑器有焦点环；命令面板关闭时归还编辑器焦点；查找栏 Esc 关闭也归还编辑器焦点；冲突对话框有意忽略 Esc/关闭按钮以保护数据（源码有注释说明）。

## 严重度定义

| 级别 | 定义 |
|---|---|
| Critical | 键盘/辅助技术下的核心编辑任务会被绕过、无法完成，或可能造成正文被误改/数据风险 |
| High | 关键控件不可识别/不可见，主键盘路径被阻断，或状态/错误无法被辅助技术感知；有 workaround 但代价高 |
| Medium | 特定路径的可用性或语义明显不完整，或平台/文案一致性问题 |
| Low | 局部文案、边缘对话框、回归测试守护不足等 |
| Nit | 纯装饰性/风格问题；本次审计未单列 Nit，装饰性硬编码并入 F-12/F-10 |

---

## F-01 [Critical] 模态层与命令面板不接管键盘焦点，背景编辑器仍可编辑

**位置**
- `crates/app/src/bin/sodamd/widgets.rs:256-285`（`overlay_dialog`）
- `crates/app/src/bin/sodamd/widgets.rs:192-207`（`modal_backdrop`）
- `crates/app/src/bin/sodamd/dialogs.rs:25-35`（`show` 分发全部模态对话框）
- `crates/app/src/bin/sodamd/main.rs:4899-4907`、`main.rs:4916-4925`（`modal_open` / `dialogs`）
- `crates/app/src/bin/sodamd/main.rs:4962-5028`（`palette`）
- `crates/app/src/bin/sodamd/main.rs:3519-3533`（`shortcuts` 在模态时直接 return）

**证据**
1. `overlay_dialog` 只创建了无标题栏的 `egui::Window`（`.title_bar(false)`，`widgets.rs:270-277`），**没有在打开时对任何控件调用 `request_focus()`，也没有限制 Tab 顺序或禁用背景**。`widgets.rs:192-207` 的遮罩是整屏 `ui.allocate_exact_size(screen.size(), Sense::click())`，没有任何 `widget_info`：它本身可能成为一个无语义的 Tab 停靠点/点击目标，但不能阻止背景控件保留焦点。
2. 全仓库生产代码中 `request_focus()` 仅出现在：`dialogs.rs:900`（`tree_edit` 的名称输入框）、`dialogs.rs:1412` 与 `1416`（文件夹搜索输入框）、`main.rs:990` 与 `999`（查找框）、`main.rs:5000`（命令面板查询框），以及编辑器内部（`editor/view.rs:2600`、`3049`、`3058`、`3464`）。**设置、错误、未保存、冲突、关于、快捷键帮助、恢复、资源清理、LaTeX 编译、版本历史等对话框都没有初始焦点。**
3. 打开设置的最短路径也不改焦点：`main.rs:3530-3532` 在 `shortcuts()` 消费 `Cmd/Ctrl+,` 后只执行 `self.settings = true`；焦点仍在编辑器。随后 `overlay_dialog` 绘制，编辑器每帧仍以原焦点绘制（`editor/view.rs:569-578`），输入事件继续进入该 `TextEdit`。模态期间 `shortcuts()`、`handle_tab`、`handle_enter` 虽会提前返回（`main.rs:3520-3522`、`3562`、`3626`），但**这恰好只拦截了应用级快捷键，没有拦截 `TextEdit` 自己的字符输入**。
4. 命令面板打开时会聚焦查询框（`main.rs:4999-5001`），这是正面例外；但面板不是焦点作用域，`Tab` 仍会离开查询框进入面板行、底部提示乃至背景控件（egui 的全局 Tab 顺序见依赖源码 `egui-0.29.1/src/memory/mod.rs:544-603`、`627-672`，没有 modal trap）。面板关闭时 `close_palette` 会归还编辑器焦点（`main.rs:5087-5093`），但其它对话框关闭后没有归还逻辑。
5. 同文件 `dialogs::show` 中 `about`、`shortcuts`、`tree_delete`、`asset_cleanup`、`latex_compile` 等均复用 `overlay_dialog`（`dialogs.rs:25-35`），因此同样没有初始焦点。

**用户影响**
- 读屏用户打开设置/错误后，焦点仍停在编辑器，读屏继续把编辑器当作当前上下文；对话框内容不会自动播报。
- 键盘用户打开设置后直接输入（例如输入数字想改字号）会**把字符写进背后的 Markdown 正文**，造成看不见的误改；如果随后按 Ctrl+S，还会把误改写盘。这是本次审计里唯一被列为 Critical 的原因。
- 按 Tab 时焦点会在遮罩、背景工具栏和对话框之间乱跳；排障时无法预测下一次 Enter 会触发哪里。

**复现/推演（源码推演，建议实机确认）**
1. 打开任意 Markdown 文件，点击正文让编辑器获得焦点。
2. 按 `Ctrl+,` 打开设置（不点击设置面板任何控件）。
3. 输入 `abc`：因焦点仍在编辑器，字符进入正文而非设置项。
4. 按 `Tab`：焦点不会困在设置对话框内；焦点进入全局顺序中的下一个可聚焦控件。
5. 关闭设置后没有代码把焦点还给编辑器（`dialogs.rs:632-678` 只置 `shell.settings = false`）。

**最小修复建议**
- 在 `overlay_dialog` 的调用协议中增加“打开时默认焦点目标 + 关闭时归还焦点”的统一处理：例如给 `overlay_dialog` 传入初始焦点 `Id`（通常为第一个安全操作，错误框为“关闭”，设置为首个输入或“关闭”），首次显示时 `request_focus()`；在 Shell 中记录打开前的焦点，关闭时 `editor::focus` 或恢复记录（参考 `close_palette` `main.rs:5087-5093` 与 `close_find` `main.rs:3825-3831`）。
- 模态期间让背景不可聚焦、不可键盘激活：在 `update()` 绘制背景前保存并限制焦点（egui 0.29 没有内置 `Modal`；可通过手动焦点圈定/Tab 循环、在模态打开时对背景面板使用 `ui.set_enabled(false)`，或提供 egui 焦点过滤/焦点作用域实现）。背景禁用必须连同 pointer 命中一起验证，避免设置对话框打开时仍能点击背景。
- `modal_backdrop` 不应作为可聚焦控件进入 Tab 顺序和 AccessKit 树：点击关闭（仅命令面板需要）可用不携带 `Sense::click` 的指针命中检测实现，或至少在 AccessKit/焦点层显式排除。
- 关闭任何对话框（包括错误、设置、快捷键帮助、版本历史）都应归还到打开前焦点或编辑器。

**风险 / 工作量**
- 工作量 **M–L**：需要统一的模态焦点状态机，覆盖 10 余个对话框入口、命令面板、查找栏、文件夹搜索，并与现有 `modal_open` 守卫、`Escape` 处理协调。
- 风险：egui 焦点 API 较底层，直接禁用背景可能影响滚动/布局或遮罩点击关闭（命令面板）；需为每个浮层补“打开聚焦 / Tab 循环 / Esc 关闭 / 拖动或点击背景后的焦点 / 关闭归还”测试（可沿用 `main.rs:6923` 的 AccessKit dump 风格）。

---

## F-02 [High] 编辑器 Tab/Shift+Tab 焦点陷阱：Tab 被缩进消费，离开只能靠未文档化的 Esc

**位置**
- `crates/app/src/bin/sodamd/editor/view.rs:569-578`、`editor/view.rs:2414-2424`、`editor/table_grid.rs:895-902`（`TextEdit::multiline(...).lock_focus(true)`）
- `crates/app/src/bin/sodamd/main.rs:3561-3620`（`handle_tab`：`consume_key(Shift+Tab)` / `consume_key(Tab)`，之后 `Indent` / `Outdent`）
- `crates/app/src/bin/sodamd/main.rs:3625-3664`（`handle_enter`）
- 依赖源码：`egui-0.29.1/src/widgets/text_edit/builder.rs:313-316`、`src/memory/mod.rs:544-603`（Esc 清焦点）

**证据**
- 编辑器的 `TextEdit` 显式 `.lock_focus(true)`，源码注释写明 `// Tab indents instead of moving the focus to the next widget.`（`editor/view.rs:573-575`）。
- egui 的 `lock_focus(true)` 会把按键事件过滤器设为 Tab 不移动焦点（`builder.rs:313-316`）。
- 应用层 `handle_tab` 在编辑器有焦点时先 `consume_key(Shift+Tab)`、`consume_key(Tab)`，再执行缩进/反缩进（`main.rs:3581-3583`、`3611-3618`）；表格场景下在表格段内导航（`3587-3605`）。
- 离开编辑器的实际路径只剩 egui 的 `Escape` 清除 `focused_widget`（`memory/mod.rs:544-603`），但应用快捷键帮助表里**没有** Esc 退出编辑器焦点的说明（`dialogs.rs:312-349`），菜单和工具栏也没有提示。

**用户影响**
- 纯键盘用户按 Tab 只得到缩进，无法按惯例移到下一个控件；不知道 Esc 可以脱困的用户会在编辑器里“被困住”，无法到达侧栏、设置或对话框。
- 读屏用户在编辑区按 Tab 会触发字符级内容修改（插入缩进），而不是导航，可能误改 Markdown 列表/表格结构。
- Shift+Tab 同样被消费；在需要反向离开时也失效。

**复现/推演（源码推演）**
1. 打开文档并让编辑器获得焦点。
2. 按 `Tab`：`handle_tab` 消费该键并执行 Indent（`main.rs:3583`、`3611-3618`），焦点不变。
3. 按 `Shift+Tab`：同样被消费并执行 Outdent（`main.rs:3581`）。
4. 按 `Esc` 后再按 `Tab`：egui 清掉焦点后，Tab 才会移动焦点——但帮助表未提及。

**最小修复建议**
- 不要直接移除 Tab=缩进（Markdown 编辑惯例，且 F-02 风险会变成回归）；最小改动是：
  1. 在快捷键帮助表（`dialogs.rs:312-349`）和菜单/状态提示中明确写出“Esc 后 Tab 离开编辑器”的键盘路径；
  2. 增加跨区域的键盘焦点快捷键（如 F6 在菜单栏/侧栏/标签栏/编辑器/查找之间循环），并在帮助表可发现；
  3. 评估在非编辑状态或只读模式下取消 `lock_focus(true)`，并考虑是否允许 `Ctrl+Tab`/`Alt+Tab` 退出（需与现有切换标签快捷键 `Ctrl+Tab` 冲突评估）。
- 可选但更彻底：把“Tab 缩进”限定在列表/表格上下文，其它位置让 Tab 正常 Navigating，但这会改变既有肌肉记忆，需产品决策。

**风险 / 工作量**
- 文档级修复 **S**；增加 F6 焦点循环与行为调整 **M**。
- 风险：F6 需定义顺序并处理弹层优先级；改变 Tab 行为可能破坏列表缩进测试；需在帮助表与 README/设置中同步。

---

## F-03 [High] 自绘控件缺少 AccessKit 节点、可读名称、角色或状态

**位置**
- `crates/app/src/bin/sodamd/widgets.rs:34-113`（`search_result_row`：有 `Sense::click`，**完全没有 `widget_info`**）
- `crates/app/src/bin/sodamd/widgets.rs:239-252`（`overlay_header`：关闭按钮是匿名 `icon_button`）
- `crates/app/src/bin/sodamd/widgets.rs:948-969`（`icon_button`：无 `widget_info`，只有 `on_hover_text` 提示）
- `crates/app/src/bin/sodamd/widgets.rs:973-1036`（`window_buttons`：关闭/最大化/最小化三个 `Sense::click` 区域，无 `widget_info`）
- `crates/app/src/bin/sodamd/widgets.rs:192-207`（`modal_backdrop`：全屏 `Sense::click`，无 `widget_info`）
- `crates/app/src/bin/sodamd/widgets.rs:763-789`、`widgets.rs:791-798`、`widgets.rs:914-918`（标签关闭按钮仅悬停时绘制；未保存圆点不进入名称）
- `crates/app/src/bin/sodamd/widgets.rs:830-851`（`describe_document_tab`：只暴露 tab 的 `selected` 与关闭按钮名称；脏状态未暴露）
- `crates/app/src/bin/sodamd/widgets.rs:1039-1116`、`widgets.rs:1157-1215`（`tree_row`/`outline_row` 只传 `SelectableLabel + selected + 名称`，无 `expanded/level`）
- 调用点：`main.rs:1024-1029`（查找上一个/下一个 `icon_button`）、`main.rs:4023-4024`（新标签 `+` `icon_button`）、`widgets.rs:239-252`（所有 `overlay_header` 的 `×`）

**证据**
- egui 只有在 `Response::widget_info(...)` 被调用时，才会把 `WidgetInfo` 填入 AccessKit 节点（`egui-0.29.1/src/response.rs:949-976`）；`icon_button`、`window_buttons`、`search_result_row`、`modal_backdrop` 均未调用，因此读屏侧没有名称/角色，甚至没有对应节点。
- `icon_button` 只有 `on_hover_text`（`widgets.rs:963-968`），这是鼠标悬停提示，不是可访问名称来源；`overlay_header` 的关闭按钮、查找上下箭头、新标签 `+`、标题栏窗口按钮都复用该组件或自绘点击区域。
- `search_result_row` 仅通过 `hovered()` 画高亮（`widgets.rs:53-65` 及绘制部分），没有 `widget_info` 和键盘焦点反馈；文件夹搜索结果区直接循环它（`dialogs.rs:1347-1361`），所以这些结果对辅助技术不可见。
- 标签页脏状态：`if dirty { paint_tab_dirty_dot(...) }` 只画一个视觉圆点（`widgets.rs:914-915`），`describe_document_tab` 的 AccessKit 名称只有文件名和关闭按钮名（`widgets.rs:830-851`），读屏无法知道标签有未保存修改。
- 文件树/大纲行虽已有名称与 selected 状态（`widgets.rs:1086-1093`、`1172-1179`），但文件夹展开/折叠状态、层级、大纲标题级别均未暴露；文件夹行名称只有 `file_name`（`main.rs:4128-4136` 调用侧），读屏不读出“已展开/已折叠”。
- 正面：文档标签本身调用 `WidgetInfo::selected(SelectableLabel, ...)`（`widgets.rs:841-848`），关闭按钮有 `"{close_label}: {label}"` 名称；这部分可读。

**用户影响**
- 读屏用户在文件夹搜索中**完全听不到结果列表**，只能听到查询框；键盘焦点停在结果行时也没有任何播报。
- 多个“×”都只叫“关闭”，标题栏三个窗口按钮读作空白按钮；查找“上一个/下一个”也是空白按钮，读屏用户无法区分。
- 文件树中看不出文件夹是否展开；标签页的未保存状态对读屏丢失，这影响“能否安全关闭”的关键判断。

**复现/推演**
- 读屏下打开文件夹搜索并运行查询：焦点在结果行时应在 UIA 树中找不到对应的可访问节点（需实机确认 UIA 是否会为其生成隐式节点；按 egui 源码不会）。
- 读屏下按 Tab 遍历标题栏：三个窗口按钮没有名称；按 Tab 到查找栏箭头：无名称。
- 用 AccessKit 测试导出（参考 `main.rs:6923-6958`）打印树即可看到缺少对应节点/名称。

**最小修复建议**
- 给 `icon_button` 增加 `label: &str` 参数（或返回 `Response` 后由调用方统一 `widget_info`），内部调用 `response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label))`；为所有调用点补 i18n 文案：`s.close`（已有）、最小化/最大化/还原、查找上一个/下一个、新标签、资源清理等。
- `window_buttons` 三个区域、`modal_backdrop`（若保留可交互）分别补名称或从 AccessKit/焦点序中移除；遮罩不应被读屏当成无名按钮。
- `search_result_row` 改为带 `widget_info` 的可选中行（`WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, "{file}:{line} {snippet}")`），并补焦点视觉（见 F-05）。
- 标签脏状态：在可访问名称中追加本地化的“未保存”标记（例如 `"{label}，{unsaved}"`），或通过 AccessKit 节点 `description/state` 表达；选择哪种方式需与 `describe_document_tab` 单测同步。
- 文件树/大纲：短期在名称中追加“已展开/已折叠”及标题级别（i18n）；中期改用 `Role::TreeItem`/`Tree` 并通过 `ctx.accesskit_node_builder` 设置 `expanded`、`level` 等属性（egui 0.29 的 `WidgetInfo` 只暴露 selected/toggled，不够用）。

**风险 / 工作量**
- 每个组件 **S**；全套调用点与 i18n 合计 **M**；树/大纲完整语义 **M–L**。
- 风险：新增 i18n 字段需 EN/ZH 成对并补翻译测试；名称过长可能影响读屏节奏；标签名称变更可能影响现有 AccessKit 测试断言（`main.rs:6923` 起）。

---

## F-04 [High] 所有文本输入框只有占位符提示，没有可访问名称

**位置**
- `crates/app/src/bin/sodamd/widgets.rs:323-377`（`text_input`：`TextEdit::singleline(text) ... .hint_text(hint)`）
- 调用点：
  - `main.rs:4987-5001`（命令面板查询框，`hint: s.palette_hint`）
  - `main.rs:968-1001`（查找查询框，`hint: s.find_hint`）
  - `main.rs:836-890`（替换输入框与替换按钮）
  - `dialogs.rs:560-604`（LaTeX 设置：TeX Live 目录、`preamble` 多行文本框）
  - `dialogs.rs:1364-1444`（文件夹搜索查询框）
  - `dialogs.rs:866-900`（`tree_edit` 的名称输入框；该处是少数已有 `request_focus` 的字段：`dialogs.rs:900`）
- 依赖源码：`egui-0.29.1/src/widgets/text_edit/builder.rs:199-201`、`675-697`、`771-795`

**证据**
- 应用级 `text_input` 只把 `hint` 传给 `.hint_text(hint)`（`widgets.rs:357-364`）。
- egui 的 `hint_text` 只在文本为空时**绘制占位提示**（`builder.rs:675-697`）；`WidgetInfo::text_edit(...)` 只带编辑文本，不带 hint 或 label（`builder.rs:771-795`）。因此这些输入框在 AccessKit 中没有可读名称，只有值。
- 命令面板与查找框上方虽有 `overlay_title`/`overlay_header` 标题（`main.rs:4985`、`950-966`），但标题是普通 `Label`，没有与输入框关联（未调用 `labelled_by`）。
- 设置里的 `texlive bin`/`preamble` 有前置 `settings_label`（`dialogs.rs:562`、`593`、`604`），但同样是独立 `Label`，未与字段关联（`settings_label` 定义见 `dialogs.rs:1123-1132`）。
- 正面：egui 0.29 提供 `Response::labelled_by(id)` 将标签关联到控件的 AccessKit 节点（依赖源码 `response.rs:1059-1080`）。

**用户影响**
- 读屏用户进入命令面板/查找/替换/文件夹搜索时听到“编辑框，空白”，不知道当前输入用途；在设置里遇到多个输入框也无法区分。
- 占位符在输入后消失，视觉用户同样缺少持久标签；不满足“标签或说明”的基本可访问性要求。

**复现/推演**
- 读屏下聚焦命令面板查询框、查找框、替换框、文件夹搜索框或设置里的 TeX Live 目录框，预期读屏只读“编辑框/空”，需实机确认 UIA 名称是否为空。
- 使用 AccessKit dump（`main.rs:6443` 模式）检查上述节点的 `name` 字段为空。

**最小修复建议**
- 让 `text_input` 接受可访问名称参数并关联可见标签：对有可见 `Label` 的字段（设置）保存 label 的 `Response`/`Id`，对字段响应调用 `.labelled_by(label.id)`；对仅由浮层标题命名的字段（命令面板、查找、替换、文件夹搜索），将 `overlay_title` 的标题响应 id 传给输入框，或调用 `ctx.accesskit_node_builder(field.id, |b| b.set_name(label))` 显式设名（egui 0.29 支持 `Context::accesskit_node_builder`，依赖源码 `context.rs:3206-3223`，且 `egui::accesskit` 已 re-export，`lib.rs:434-435`）。
- 为 `settings_label` 返回 `Response`，让 `texlive bin`、`preamble`、步进器等控件都能 `labelled_by`。
- 替换输入框目前可能没有独立可见标签（与查找框同栏）；至少设置可访问名称 `s.replace_placeholder` 或“替换为”类 i18n 名称。

**风险 / 工作量**
- **S–M**（约 5–7 个字段，1 个通用 helper + 调用点改造）。
- 风险：`labelled_by` 需要用到稳定的 label id，现有 `settings_label` 是 `fn(...)` 无返回值，需要改签名；多行 `TextEdit`（`preamble`，`dialogs.rs:593-600`）与 `text_input` 是不同构造路径，需单独处理；新增命名不能与 placeholder 文案冲突。

---

## F-05 [High] 大多数自绘控件没有键盘焦点视觉，内置按钮也只有微弱的 active 态

**位置**
- 无焦点环的自绘控件：
  - `crates/app/src/bin/sodamd/widgets.rs:855-945`（`document_tab`：仅 hover/selected 背景；`paint_tab_close` `763-789` 只在悬停/选中时显示）
  - `widgets.rs:948-969`（`icon_button`：仅 `hovered()` 画底/前景）
  - `widgets.rs:973-1036`（`window_buttons`：仅悬停）
  - `widgets.rs:34-113`（`search_result_row`：仅悬停）
  - `widgets.rs:116-182`（`palette_row`：仅 selected/hover 背景，无关焦点）
  - `widgets.rs:1039-1116`、`widgets.rs:1157-1215`（`tree_row`/`outline_row`：仅 selected/hover 背景）
  - `crates/app/src/bin/sodamd/menus.rs:1854-1900`（`toolbar_button`：仅 hover/active 填充，无焦点态）
  - `main.rs:5309-5354`（菜单栏自绘样式：`active` 仅与 `hovered` 相同的背景填充且 `bg_stroke = NONE`，`main.rs:5349-5350`）
- 有焦点环的正面清单：`widgets.rs:368-375`（`text_input`）、`widgets.rs:397-435`（`choice_button`）、`dialogs.rs:1269-1275`（`toggle_switch`）、`menus.rs:160`（`MenuRow` 把 `has_focus()` 并入 hover 高亮）、编辑器 `editor/view.rs:619` 等。
- 依赖源码：`egui-0.29.1/src/style.rs:1074-1077`（`style(response)` 在 `has_focus()` 时返回 `active` 视觉）；应用按钮样式 `style.rs:53-161` 覆盖 active 的填充/描边。

**证据**
- 全仓 `has_focus()` 仅 8 处：`dialogs.rs:1269`、`menus.rs:160`、`widgets.rs:429`、`editor/view.rs:619`/`2807`/`2839`、`editor/table_grid.rs:775`/`797`；另 `text_input` 使用 `Response::has_focus`（`widgets.rs:368`）。上述自绘控件均不在其中。
- egui 内置 `Button` 通过 `ui.style().interact(&response)` 取视觉，焦点会落进 `active` 样式（`egui-0.29.1/src/style.rs:1074-1077`）；但应用的 `primary_button/danger_button/ghost_button/secondary_button`（`style.rs:53-161`）重新定义了 active 填充/描边，active 与 hover 差异很小，且没有独立 focus ring；因此对话框按钮虽可用 Tab 到达，视觉焦点仍不明显。
- `widgets.rs:239-252` 的标题栏关闭 `icon_button`、`main.rs:4023-4024` 的新标签按钮等也复用无焦点环的 `icon_button`。

**用户影响**
- 键盘/低视力用户按 Tab 移动时看不到焦点位置，无法判断 Enter 会触发哪个操作；对自定义行（标签、命令面板、文件树、搜索结果、工具栏）尤其严重。
- 焦点在菜单栏按钮时与 hover 完全同色，容易丢失位置。

**复现/推演**
- 点击命令面板/Ctrl+Shift+P 后按 Tab 离开查询框到结果行：行只有 selected 背景，无焦点环；按 Tab 到工具栏/查找箭头/标题栏按钮同理（源码推演，可实机截图确认）。
- 用高对比度/缩放设置时弱点更明显；未做实测。

**最小修复建议**
- 抽一个 `paint_focus_ring(ui, rect, tokens)` / `focus_stroke` 工具（使用现有 `tokens.colors.focus_ring` 与 `control.focus_ring_width`，参照 `toggle_switch` `dialogs.rs:1269-1275` 和 `text_input` `widgets.rs:368-375` 的画法），在所有自绘控件的绘制函数末尾按 `response.has_focus()` 绘制；需要把 `Response` 传入 `paint_tab_background`/`paint_tab_close` 或在调用处叠加。
- `document_tab` 的关闭按钮在键盘聚焦时应可见（当前 `paint_tab_close` 只检查 `close_response.hovered()` 或 `tab_hovered || selected`）；即使未选中标签，聚焦到其关闭按钮也要显示。
- 菜单栏把 `focused` 与 `hovered` 区分开（例如给 active 增加 `bg_stroke = focus_ring` 或内描边），或在自绘菜单按钮处绘制焦点环。
- 建议把焦点环画在裁剪区域内（inset 1–2px），避免被侧栏/滚动区域裁剪。

**风险 / 工作量**
- **S–M**（1 个 helper + 7–8 个绘制函数和调用点）。
- 风险：视觉回归风险中等（高对比度下焦点环颜色需验证）；`ScrollArea` 裁剪可能切掉外描边；不得破坏 `paint_tab_close` 现有的悬停/选中显隐逻辑。

---

## F-06 [High] 错误与异步状态变化没有可被辅助技术感知/播报的通道

**位置**
- `crates/app/src/bin/sodamd/dialogs.rs:113-158`（`error` 对话框：标题/路径/错误都是普通 `Label`，关闭按钮 `ghost_button`；`dialogs.rs:25-35` 由 `show` 调用）
- `crates/app/src/bin/sodamd/main.rs:4656-4659`（`export_status` 仅作为 footer 普通标签）
- `crates/app/src/bin/sodamd/dialogs.rs:1291-1362`（文件夹搜索状态：“搜索中”、无结果、匹配计数均为静态 `Label`）
- `crates/app/src/bin/sodamd/dialogs.rs:632-645`（设置中的 LaTeX 状态行 `tex_status` 是普通字符串）
- `crates/app/src/bin/sodamd/main.rs:1018-1022`（查找计数 `shown/count` 纯标签，`main.rs:1003-1029`）
- 全仓：未发现任何 `Live`/`Role::Alert`/`Role::Status` 或 AccessKit live region 设置（仅在依赖源码中可见 `Context::accesskit_node_builder` 可用于此：`egui-0.29.1/src/context.rs:3206-3223`、`lib.rs:434-435` 的 `pub use accesskit`）。

**证据**
- 错误对话框由 `overlay_dialog` 展示且没有初始焦点（F-01），没有给标题或错误文本设置 `role=alert/dialog` 或 live region；读屏不会自动读出错误内容。
- 导出状态、文件夹搜索“搜索中/无结果/找到 N 处”、LaTeX 编译状态、查找计数只是在文本变化时重绘的普通标签；没有任何 `accesskit_update` 触发播报的主动路径。egui 默认把 `Label` 映射为 `Role::Label`（依赖源码 `response.rs:1030-1035`），修改文本不会自动产生 alert/status 通知。
- 查找计数为 `RichText::new(counter)` 的普通 `ui.label`（`main.rs:1018-1022`），当用户按 Enter/F3 或输入查询导致 `0/0`/`1/N` 改变时，读屏不播报。
- 命令面板的选中项变化也不播报（见 F-07），进一步放大了该问题。

**用户影响**
- 读屏用户保存/导出失败、文件夹搜索完成、LaTeX 编译完成或失败时没有任何听觉反馈；可能以为操作仍在进行或没有生效，反复触发耗时操作。
- 查找结果为 0 时仅颜色变红（`main.rs:1011-1016`），读屏与色觉障碍用户都难以发现。

**复现/推演**
- 在设置里开启 LaTeX、指向失效工具链或触发 `.tex` 编译后观察 footer/设置状态：源码上只是 label 文本变化，没有 AccessKit live 节点。
- 导出到不可写路径触发错误对话框：焦点仍在编辑器（F-01），错误 label 不会被自动播报（需实机 Narrator 复核具体 UIA 行为）。

**最小修复建议**
- 错误对话框：除 F-01 的初始焦点外，通过 `ctx.accesskit_node_builder(error_label.id, |b| { b.set_role(accesskit::Role::Alert); b.set_live(accesskit::Live::Assertive); })` 标记错误消息（或给整个对话框设置 AlertDialog 角色），确保消息文本变化时播报一次；注意 role/live 属性每帧都可覆盖设置，API 调用成本低。
- 状态型文案（`export_status`、文件夹搜索计数/无结果、LaTeX 状态、查找计数）统一用 `Role::Status` + `Live::Polite` 的语义容器（`Live::Polite` 避免打断输入），仅在内容实际变化时更新节点文本，防止每帧重复播报。
- 查找计数变红之外增加文字化无结果状态（例如“0 个匹配”）并播报；替换成功次数同理可播报。
- 保持颜色不作为唯一信息载体（当前错误颜色之外已有文案，可保留）。

**风险 / 工作量**
- **S–M**：需要试探 egui 0.29 的 `accesskit_node_builder` 对动态文本节点的更新时机；需在 Windows Narrator 上确认不会重复播报。
- 风险：`Live::Assertive` 过度使用会打断读屏输入；必须区分错误（assertive）与进度/计数（polite），并在文本未变时避免重设。

---

## F-07 [Medium] 命令面板、文件夹搜索与查找的列表/选中语义不完整

**位置**
- `crates/app/src/bin/sodamd/main.rs:4962-5028`（`palette` 打开即聚焦查询框 `main.rs:4999-5001`；`palette_list` 在 `5056-5084`；`close_palette` 归还编辑器焦点 `5087-5093`）
- `crates/app/src/bin/sodamd/main.rs:5038-5054`（`move_palette_selection`：上下键只改 `self.palette.selected`）
- `crates/app/src/bin/sodamd/widgets.rs:116-182`（`palette_row`：`WidgetInfo::selected(SelectableLabel, enabled, selected, label)`，视觉只看 selected）
- `crates/app/src/bin/sodamd/dialogs.rs:1291-1362`、`1448-1482`（文件夹搜索结果与打开逻辑）
- `crates/app/src/bin/sodamd/widgets.rs:34-113`（`search_result_row`）
- `crates/app/src/bin/sodamd/main.rs:836-890`（查找栏替换行）

**证据**
- 命令面板的键盘模型是“焦点留在查询框、上下键改索引、Enter 运行选中项”。选中状态只设置在每个 `palette_row` 的 `WidgetInfo::selected` 上，而焦点节点始终是查询框；AccessKit 焦点没有移动，也没有 listbox/option 角色、`aria-activedescendant` 等价关联或 live region 宣告“当前选中第 N 项：xxx”。
- 查询框输入变化会过滤 `palette_matches`（`main.rs:5030-5036`），但列表更新/选中默认项恢复 `self.palette.selected.min(last)`（`main.rs:4968`）也没有播报。
- 文件夹搜索：字段有初始焦点（`dialogs.rs:1412`），Enter 开始搜索（`1414-1417`）；结果区循环 `search_result_row`（`1347-1361`），这些行既无 `widget_info`（F-03）也没有方向键列表导航；用户必须逐个 Tab 到结果行再按 Enter/Space（egui 对 `Sense::click` 有焦点激活，见 `egui-0.29.1/src/context.rs:1246-1253`），且无法听到任何一项内容。
- 查找栏：查询框聚焦、Enter/Shift+Enter 跳转（`main.rs:993-1000`）；计数 `counter` 是普通 label（`main.rs:1018-1022`）；上下箭头按钮无名称（`main.rs:1024-1029`）；焦点在查询框时，变更计数/无匹配无播报。

**用户影响**
- 读屏用户能在命令面板输入查询，但按 ↑/↓ 听不到选中命令；按 Enter 会执行一个自己不知道的命令，风险包括关闭标签/导出/替换等。
- 文件夹搜索对读屏用户实际上不可用（结果不可读，且无法列表导航）；键盘用户需要大量 Tab 才能到某一行结果。
- 查找下一个/上一个的计数变化无法感知，用户不知道当前是否命中了匹配。

**复现/推演**
- 打开命令面板（Ctrl+Shift+P），输入“导出”，按 ↓：焦点仍在查询框，AccessKit 树中被选中的节点改变而焦点节点名称未变，没有任何公告（源码推演；建议用 Narrator 确认）。
- 打开文件夹搜索并运行查询：结果行无可读名称（F-03），无法用 ←/→/↑/↓ 在结果间移动。

**最小修复建议**
- 命令面板：给结果列表设置 `ListBox` 角色、每个选项 `ListBoxOption`，并让活动选项暴露 `focused/selected` 状态；更现实的最小方案是在查询框旁加一个 `Role::Status` + `Live::Polite` 的隐藏/视觉精简状态文本（例如“已选 2/8：导出为 HTML”），仅在选中索引变化时更新；保持焦点在输入框，避免破坏现有输入模型。
- 文件夹搜索：复用同一个结果列表键盘模型（↑/↓ 移动活动行、Enter 打开、Esc 关闭并归还焦点），并给结果行补名称/选中状态（与 F-03 一起做）。
- 查找栏：给计数加 `Live::Polite` 状态播报（与 F-06 合并实现），并在替换后播报“已替换 N 处”。

**风险 / 工作量**
- **M**：需要引入共享列表键盘状态或最小 live 播报；涉及命令面板、文件夹搜索、查找三处。
- 风险：命令面板输入框与列表抢方向键需要谨慎处理（目前 `move_palette_selection` 在列表绘制前消费方向键）；live 状态更新过频会聒噪，需要只在索引/计数变化时更新。

---

## F-08 [Medium] 文件树与大纲没有树/列表的键盘导航与结构语义

**位置**
- `crates/app/src/bin/sodamd/main.rs:4103-4142`（`file_tree` 循环 `tree_row`；点击后 `4128-4140` 切换文件夹或打开文档；无方向键处理）
- `crates/app/src/bin/sodamd/main.rs:4212-4280`（`outline` 循环 `outline_row`，仅 `clicked()` 后跳转）
- `crates/app/src/bin/sodamd/widgets.rs:1039-1116`（`tree_row`：`WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, file_name)`，无展开状态、无层级）
- `crates/app/src/bin/sodamd/widgets.rs:1157-1215`（`outline_row`：只暴露标题与 selected，无 `level`）
- `crates/app/src/bin/sodamd/widgets.rs:855-945`（标签同样是每个一个 Tab 停靠点）

**证据**
- 文件树与大纲中每一行都是 `Sense::click` 的独立可聚焦控件，没有 roving tabindex/单一 Tab 停靠点；Tab 会逐行走遍整个可见列表。
- `tree_row` 的 AccessKit 信息只 increment `selected`（`widgets.rs:1086-1093`），文件夹展开/折叠状态不会进入可访问名称或节点属性；`file_tree` 调用处传入的 label 只有文件名（`main.rs:4128-4136`）。
- 全仓未见在侧栏处理 `ArrowLeft/ArrowRight/ArrowUp/ArrowDown/Home/End` 的代码；egui 自带的 `CollapsingHeader` 不用于文件树，因此没有内置树键盘行为。
- 正面：egui 菜单栏的键盘导航已有测试（`main.rs:6858` `menu_arrow_keys_move_focus_and_expose_accesskit_labels`），但该模式未复用到侧栏树。

**用户影响**
- 读屏用户听不到“文件夹/文档、已展开/已折叠、层级”，无法形成工作区结构心智模型。
- 键盘用户打开大仓库后，要经过几十上百次 Tab 才能从文件树到达某个文件；无法用方向键折叠/展开或移动，效率远低于鼠标。

**复现/推演**
- 打开一个含多级目录的工作区，点击侧栏后再用 Tab：焦点逐行移动，Enter/Space 可打开/切换；按 ←/→ 无反应（源码推演）。
- 用 AccessKit dump 查看文件夹节点：只有名称与 selected，无 expanded/collapsed。

**最小修复建议**
- 短期：给 `tree_row`/`outline_row` 的名称补充本地化状态（文件夹“已折叠/已展开”、标题级别），并补焦点环（F-05）。
- 中期：实现 roving focus（仅当前行可 Tab，行内 ↑/↓ 移动、→ 展开/← 折叠、Home/End 首尾），通过 `ctx.accesskit_node_builder` 设置 `Role::TreeItem`/`Tree`、`expanded`、`level`、`selected` 等属性；打开文件/跳转后把焦点保持在当前行。
- 若实现成本高，可先限制每棵树只让“当前选中行”进入 Tab 序列（其余行 `Sense::hover` + 鼠标点击），至少消除 Tab 灾难。

**风险 / 工作量**
- 名称/焦点环 **S**；完整树键盘模型 **M–L**。
- 风险：文件树的数据源（`fs` 目录树）刷新、虚拟滚动与焦点保持需要协调；展开/折叠状态在刷新后不能丢；不能破坏现有鼠标点击与后台文件监听行为。

---

## F-09 [Medium] 右键上下文菜单与选区工具条没有键盘入口

**位置**
- `crates/app/src/bin/sodamd/menus.rs:1498-1566`（`editor_context_menu`：由 `context_menu(...)` 触发，处理 Esc；未见 Shift+F10 / ContextMenu 键处理）
- `crates/app/src/bin/sodamd/menus.rs:1568-1629`（`draw_context_menu_tree`：根菜单与子菜单是 `Area` + 普通可点击行）
- `crates/app/src/bin/sodamd/menus.rs:1631-1668`（`selection_toolbar`：仅当 `tab.selection_rect` 锚点存在、且未 readonly/source/modal/palette/find/ime 时显示）
- `crates/app/src/bin/sodamd/menus.rs:1854-1900`（`toolbar_button`：虽然可被 Tab 聚焦且有 `widget_info`，但工具条本身只随鼠标选区出现）
- `crates/app/src/bin/sodamd/main.rs:4005-4007`、`main.rs:4122-4124`（标签页与文件树也通过 `response.context_menu(...)` 打开右键菜单）

**证据**
- 仓库没有为右键菜单注册键盘唤起（egui 的 `Response::context_menu` 在 0.29 由次键点击触发）；`editor_context_menu` 仅处理打开后的 Esc 关闭（`menus.rs:1502-1505` 附近的 `consume_key(..., Key::Escape)`）。因此键盘用户无法在正文中打开该菜单。
- 全仓检索 `Shift+F10`、`ContextMenu`、`Key::F10`、`Key::F6` 均无绑定；标签页/文件树的右键菜单（`main.rs:4005-4007`、`4122-4124`）同样只由指针触发，树/标签的菜单动作没有键盘入口。
- 子菜单的显示依赖 `trigger_rect`（`menus.rs:1600-1616`），是鼠标悬停/点击状态驱动；`draw_context_menu_tree` 没有键盘方向键移动/确认逻辑。
- 选区工具条只在 `selection_toolbar_anchor(tab.selection_rect, ...)` 有锚点时显示（`menus.rs:1646-1648`），依赖指针选择产生的 `selection_rect`；没有对应的键盘触发或焦点进入路径。即使它出现，按钮也只有 hover 视觉（见 F-05），没有焦点环。

**用户影响**
- 键盘用户无法打开上下文相关的 Table 子菜单或右键菜单中的快捷操作，只能绕到菜单栏/命令面板/快捷键；如果某个上下文操作没有其它入口，就完全不可达。
- 读屏用户不会感知到“选中文本后出现了一个工具条”，也不知道可以进入它。

**复现/推演**
- 在编辑器中选中文本或把光标放进表格，只用键盘按 Shift+F10 或菜单键：源码中无绑定，菜单不会打开（源码推演；egui 侧是否在 Windows 把 ContextMenu 键映射为次键点击未在仓库内处理，需实机确认）。
- 鼠标拖选后工具条出现；全程用键盘选择文本不会产生 `selection_rect`，工具条不会出现。

**最小修复建议**
- 为编辑器增加“打开上下文菜单”的键盘绑定（Shift+F10 / ContextMenu 键，或打开命令面板中的上下文命令分组），在光标/选区位置打开同一菜单数据源。
- 菜单打开后把焦点移入根菜单，复用 `MenuRow`/`menus.rs` 现有的键盘菜单模式（或至少提供 ↑/↓/→/←/Enter/Esc），子菜单通过 → 进入、← 返回。
- 工具条可保留为鼠标增强，但需为键盘提供等价快捷命令；若实现工具条键盘进入，先给按钮补焦点环与名称。

**风险 / 工作量**
- **M**：需要把右键菜单状态从“指针位置弹出”扩展到键盘触发，并处理与 `/` 菜单、选区快捷键的优先级。
- 风险：与现有上下文菜单状态（`ContextSubmenu`、`editor-context-submenu` id）和 Esc 处理冲突；可能影响鼠标右键体验，需快照/手工验证。

---

## F-10 [Medium] 设置中的分段控件与步进器语义/命名不足；文字输入见 F-04

**位置**
- `crates/app/src/bin/sodamd/dialogs.rs:448-541`（`settings_body`、`appearance_rows`、`editor_metric_rows`、`latex_section_rows`）、`dialogs.rs:544-629`（LaTeX 工具与文档设置）
- `crates/app/src/bin/sodamd/dialogs.rs:1157-1204`（`stepper_row`）
- `crates/app/src/bin/sodamd/widgets.rs:381-450`（`choice_button`）、`widgets.rs:452-483`（`segmented_inner`）、`widgets.rs:487-518`（`segmented` / `segmented_compact`）
- `crates/app/src/bin/sodamd/dialogs.rs:1135-1154`、`dialogs.rs:1241-1285`（`switch_row` / `toggle_switch`，正面例子）
- 依赖源码：`egui-0.29.1/src/response.rs:1040-1062`（`selected` 映射为 `Toggled::True/False`；`WidgetType::SelectableLabel` 映射为 `Role::Button`）

**证据**
- 分段控件（语言、主题、LaTeX 引擎）的每个选项是带 `WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, label)` 的 `choice_button`（`widgets.rs:397-404`）；AccessKit 得到的是 `Role::Button` + `Toggled`，**不是** `RadioGroup`/`RadioButton`，也没有组名（例如“语言”“编辑器主题”“LaTeX 引擎”）与之关联。所有选项都在 Tab 序列中（没有 roving tabindex）。
- 步进器（字号、行高、页面宽度；`dialogs.rs:490-525`）的 `+` 与 `−` 是 `ghost_button(ui, tokens, "+", size)` / `ghost_button(ui, tokens, "−", size)`（`dialogs.rs:1184`、`1198`），可访问名称只有 `"+"` 和 `"−"`，没有关联左侧的指标名（`字号`/`行高`/`页面宽度`）；达到上下界时只是 `.min(*range.end())` / `.max(*range.start())` 静默夹紧，不会禁用按钮或说明边界（`dialogs.rs:1185`、`1199`）。数值标签是普通 `Label`（`dialogs.rs:1187-1197`），没有把“当前值+单位”与按钮关联。
- 正面：`switch_row` 的开关使用整行点击区、`WidgetInfo::selected(WidgetType::Checkbox, enabled, on, label)` 和焦点环（`dialogs.rs:1247-1254`、`1269-1275`），读屏可读到复选状态和名称；这是设置里完成度最高的控件。

**用户影响**
- 读屏用户听到三个“按钮，已选中/未选中”，不知道它们属于同一组单选设置，也不知道组名；Tab 要经过每个选项。
- 步进器读出“+，按钮”“−，按钮”，无法知道调整的是字号还是行高/页面宽度；到达边界时没有禁用或边界提示，用户可能重复按键却无变化。

**复现/推演**
- 读屏进入“设置 → 外观/编辑器”，聚焦主题分段项：应听不到“单选按钮组：主题”；聚焦字号步进器 `+`：只听到“加号按钮”。
- 将字号调到最小后继续按 `−`：数值不变，按钮仍可聚焦可点击（源码推演）。

**最小修复建议**
- 让分段控件有组名并把选项改为单选语义：给 `segmented*` 增加 `group_label`，作为容器 `Role::RadioGroup` 的名称，或至少让每个选项用 `WidgetType::RadioButton` 并关联组标签；两种方案都要保留现有焦点环与键盘选择逻辑，且只让当前选项 roving Tab（可选）。
- 步进器：为每个指标生成包含上下文与当前值的按钮名称（例如 `字号减小` / `字号增大`，用 i18n 模板），用 `labelled_by` 关联指标标签；在达到边界时通过 `ui.add_enabled(false, ...)` 或 `WidgetInfo` 的 enabled=false 表达禁用；数值标签可用 `Role::SpinButton` 或至少 live 状态播报变化（F-06）。
- 联系 F-04：`texlive bin` 与 `preamble` 用 `labelled_by` 关联现有 `settings_label`。

**风险 / 工作量**
- **S–M**（分段与步进器各 1 个 helper + 4–6 个调用点；不涉及底层 egui）。
- 风险：`WidgetType::RadioButton` 在 egui 中仅改变角色，不自动处理互斥组键导航；组名需要新增 i18n；禁用边界按钮会改变现有交互（点击无反应），需保留视觉提示。

---

## F-11 [Medium] 快捷键帮助、菜单显示与真实绑定不同源，存在平台文案漂移与缺漏

**位置**
- `crates/app/src/bin/sodamd/main.rs:5937-6003`（`ShortcutKeys`：29 个全局绑定；`5971` `let cmd = Modifiers::COMMAND;`；`5980-5981` 标签切换固定使用 `Modifiers::CTRL`）
- `crates/app/src/bin/sodamd/dialogs.rs:312-349`（快捷键帮助表：全部硬编码 `"Ctrl+..."` 字符串）
- `crates/app/src/bin/sodamd/menus.rs:946-1296`（菜单项内硬编码 `"Ctrl+..."` / `"F11"` 等快捷键显示；例如文件、视图、编辑、段落、格式菜单）
- `crates/app/src/bin/sodamd/dialogs.rs:1213-1238`（`shortcut_grid`：Row/`—` 占位硬编码）
- `crates/app/src/bin/sodamd/main.rs:3519-3533`（`shortcuts()` 消费顺序与 `handle_tab`/`handle_enter` 的守卫）

**证据**
- `ShortcutKeys` 大部分用 `Modifiers::COMMAND`（macOS 下映射为 Command），标签切换用 `Modifiers::CTRL | Modifiers::SHIFT` / `Modifiers::CTRL`（`main.rs:5980-5981`）；而帮助表和菜单文字在两种平台上都写死为 `Ctrl+...`，macOS 用户看到的组合键与实际不符。egui 的 `COMMAND` 语义见依赖源码 `egui-0.29.1/src/data/input.rs` 中 `Modifiers::COMMAND` 定义（macOS=MacCmd，其它=Ctrl）。
- 帮助表遗漏了实际存在的绑定：`Ctrl+T` 新标签（`main.rs:5978`）、`Alt+↑/↓` 移动行（`main.rs:6000-6001`）、`Ctrl+,` 打开设置（帮助表有）、`Ctrl+Shift+Alt+P` 打印（帮助表有）、`Ctrl+Shift+E` 导出 HTML（帮助表有）、导出 PDF 无快捷键（菜单有）。同时 `Ctrl+Y` 重做是否由编辑层处理未在 `ShortcutKeys` 出现，帮助表却列出；需要与真实实现对齐。帮助表还缺少 F2/F6/F10 等焦点导航键（当前不存在，见 F-02）。
- 菜单栏用 `ui.menu_button`（`menus.rs:928-944`），标签为普通文本，没有 Alt/F10 菜单助记键；egui 菜单内部方向键已有测试（`main.rs:6858`），但入口依赖 Tab 或点击。
- 未发现 `ShortcutKeys` 内部消费冲突：`Cmd/Ctrl+Shift+P` 命令面板与 `Ctrl+Shift+Alt+P` 打印因 `Shift/Alt` 更具体且顺序在前而区分；`Ctrl+Shift+F` 文件夹搜索与 `Ctrl+F` 查找也不冲突；`Ctrl+Shift+E` 导出 HTML 与 `Ctrl+Shift+E`（无其它）无冲突。macOS 上 `Cmd+H`（替换）与系统 Hide、`Cmd+W` 等可能被平台拦截，需实机确认，不在本次源码结论内。

**用户影响**
- macOS 用户按帮助表找快捷键会按错；所有平台用户无法从帮助表发现新标签 `Ctrl+T` 与移动行 `Alt+↑/↓`。
- 菜单/帮助/代码三份快捷键各自维护，后续增改容易真实漂移（已发生遗漏）。
- 无键盘助记键会使键盘用户必须依赖 Tab 到达菜单栏，而编辑器 Tab 又被缩进占用（F-02），进一步放大 F-02 的影响。

**复现/推演**
- 在 macOS 上打开快捷键帮助，看到 “Ctrl+S” 但真实绑定是 `Cmd+S`（`main.rs:5971-5974`）；按 Ctrl+S 在该平台不保存（源码推演，需 macOS 实机确认）。
- 按帮助表尝试“新标签页”快捷键：表中没有条目，但 `Ctrl+T` 实际可用（`main.rs:5978`）。

**最小修复建议**
- 建立单一快捷键元数据表（动作、主绑定、显示字符串或平台格式化函数），让 `ShortcutKeys::consume`、菜单显示和帮助表都从该表派生；至少统一 `format_shortcut` 将 `COMMAND` 映射为平台显示（macOS 显示 `⌘`/`Cmd`，其它显示 `Ctrl`），并显式保留标签切换的 `Ctrl+Tab` 显示。
- 用测试断言帮助表覆盖所有 `ShortcutKeys` 字段（或至少覆盖一组必选动作），避免再次遗漏。
- 增加区域焦点快捷键（F6 / Ctrl+F6）与菜单助记键的可行性评估；菜单栏可尝试 `Alt` 访问键或明确在帮助表说明 Tab 路径。

**风险 / 工作量**
- 重构为单一数据源 **M**；仅统一格式化与补表 **S–M**。
- 风险：菜单动作可能不在 `ShortcutKeys` 中（由 egui/编辑层处理，如撤销/重做），需要先盘点；平台显示差异需要防止破坏现有菜单宽度/测试；新增 i18n 字符串。

---

## F-12 [Low] 中英文案与硬编码一致性：中文界面出现英文 `line`，i18n 测试只守两个字段

**位置**
- `crates/app/src/bin/sodamd/dialogs.rs:702`（LaTeX 诊断位置：`format!("line {line}")` 硬编码英文）
- `crates/app/src/bin/sodamd/dialogs.rs:1184`、`dialogs.rs:1198`（`"+"`、`"−"` 按钮文本直接硬编码，未走 i18n，也不含指标上下文）
- `crates/app/src/bin/sodamd/dialogs.rs:1228`（`"—"` 占位硬编码，仅符号）
- `crates/app/src/bin/sodamd/dialogs.rs:314-349`、`menus.rs` 各菜单项（快捷键显示硬编码，不属于翻译字段）
- `crates/app/src/i18n.rs:984-994`（`en_and_zh_are_actually_translated` 仅断言 `menu_file`、`empty_state_title` 两个字段）

**证据**
- `latex_diagnostics` 在没有文件名只有行号时生成 `"line {line}"`（`dialogs.rs:702`），中文界面下仍是英文；这是明确的漏翻。
- `stepper_row` 的 `+`/`−` 与 `shortcut_grid` 的 `—` 是符号，是否本地化可讨论（放入本条的 Nit/一致性部分），但步进器缺少上下文名称已归入 F-10。
- `i18n.rs` 的测试只保证两个字段 EN 与 ZH 不同（`i18n.rs:984-993`）；`Strings` 有数百个字段（`i18n.rs:30` 起，EN `510` 行起，ZH `741` 行起），新增字段漏翻不会被现有测试发现。i18n 辅助函数在 `i18n.rs:325-508` 附近，可作为动态文案（计数、状态）统一出口。

**用户影响**
- 中文用户看到混杂英文 “line 12”，专业术语不一致；新增文案漏翻只能靠人工发现。
- 快捷键显示未按语言/平台调整（见 F-11），属于一致性问题。

**复现/推演**
- 触发一个没有文件路径的 `.tex` 编译诊断（或单测构造 `diagnostic.file=None, line=Some(12)`），中文界面显示 `line 12`（源码推演；`dialogs.rs:698-708`）。
- 新增一个 `Strings` 字段但不改 ZH 表，现有测试仍通过（源码推演）。

**最小修复建议**
- 为诊断位置增加 i18n 模板（例如 `line_ref(line)`，EN 为 `line {line}`，ZH 为 `第 {line} 行`），并在 `latex_diagnostics` 使用 `s` 的助手。
- 给 `Strings` 增加结构化一致性测试：至少对 EN/ZH 两表逐字段断言非空且满足翻译（可写宏/生成字段清单；对故意相同的符号/专有名词维护例外白名单）。如果维护成本高，至少为所有动态格式 helper（`i18n.rs:325-508`）及菜单/对话框关键文案补针对性断言。
- 把 `+`/`−` 的上下文名称统一放到 i18n（与 F-10 一起做）。

**风险 / 工作量**
- **S**（单个文案 + 测试模式；全字段测试生成需要宏或手工清单，约 **M**）。
- 风险：全字段测试可能遇到大量有意的相同项（如 “PDF”“LaTeX”“Ctrl+S”），需要白名单；不得为了测试而改动无关文案。

---

## F-13 [Low] 恢复（Recovery）对话框没有关闭按钮/Esc/初始焦点

**位置**
- `crates/app/src/bin/sodamd/dialogs.rs:1053-1120`（`recovery`：`overlay_dialog(..., s.recovery_title, "", ...)`，`close_hint` 为空）
- `dialogs.rs:1089-1096`（只有 `Restore` / `Discard` 两个按钮）
- `dialogs.rs:25-35`（由 `show` 调用）
- 对照：`dialogs.rs:160-164` 的冲突对话框源码注释说明“Reload 和 Keep mine 是唯一出路，Esc 与标题栏关闭会被忽略，避免静默选择 keep mine”，这是**有意的安全设计**，不是缺陷。

**证据**
- 恢复对话框 `close_hint` 传空字符串（`dialogs.rs:1064`），`overlay_header` 不画关闭按钮（`widgets.rs:245-250`）；函数没有 `escape` 参数，也不消费 Esc，因此 Esc 不关闭恢复对话框。其按钮“恢复/丢弃”都涉及数据处置，设计上可能需要强制选择，但至少应有明确的初始焦点与键盘可见的操作路径。
- 与 F-01 相同，没有 `request_focus`；恢复对话框出现时焦点仍在背景。

**用户影响**
- 崩溃恢复后，键盘用户打开应用会看到一个不在焦点上的恢复提示；必须自己摸索 Tab 到 Restore/Discard；Esc 无响应可能被误认为应用卡死。

**复现/推演**
- 构造非空 `recovered` 列表（或参考 `main.rs:4916-4925` 调用与恢复逻辑）后启动：源码上不设置焦点、Esc 不处理、无关闭按钮（源码推演；未做崩溃恢复实机测试）。

**最小修复建议**
- 给恢复对话框设置初始焦点（推荐“恢复”，默认安全动作），并像冲突对话框一样把“必须明确选择”的设计写进帮助/注释；若允许稍后处理，可加“稍后”按钮并让 Esc 走该路径（不能走 Discard）。
- 与 F-01 一起统一归还焦点；标题通过 F-04 的语义给对话框/内容命名（`overlay_title` 的 Label 不作为窗口可访问名称）。

**风险 / 工作量**
- **S**（加初始焦点/焦点归还；若引入“稍后”语义约 **M**，需考虑数据保留生命周期）。
- 风险：恢复流程涉及数据安全，不应让 Esc 默认丢弃；修改必须保留 `Restore`/`Discard` 明确措辞。

---

## F-14 [Low] 无障碍回归测试只覆盖少数控件，缺少模态焦点/背景惰性/live region 断言

**位置**
- `crates/app/src/bin/sodamd/main.rs:6415`、`main.rs:6443`（测试内 `ctx.enable_accesskit()` 与 `accesskit_update` 断言）
- `crates/app/src/bin/sodamd/main.rs:6858`（`menu_arrow_keys_move_focus_and_expose_accesskit_labels`）
- `crates/app/src/bin/sodamd/main.rs:6923`（`custom_widgets_expose_accesskit_labels`：仅覆盖部分自绘控件）
- 相关缺口对应源码：`widgets.rs:34-113`、`948-1036`、`main.rs:3561-3620`、`dialogs.rs:632-678`、`main.rs:4962-5028`

**证据**
- 现有测试已经能 dump AccessKit 树（`main.rs:6443`、`6872`、`6958`），但只对白名单控件或菜单断言，没有覆盖：
  - 打开设置/错误/快捷键对话框后焦点是否移入对话框、背景节点是否 inert；
  - Tab 在模态内的循环/焦点不逃逸；
  - 命令面板选中项移动是否有可感知状态更新；
  - 错误/导出状态是否产生 live region；
  - 帮助表是否覆盖 `ShortcutKeys` 全部项（F-11）。
- 测试命名显示菜单方向键与 AccessKit 标签已有守护，这是良好基础；缺口在于模态与焦点生命周期没有测试，导致 F-01/F-02 这类回归无声存在。

**用户影响**
- 修复 F-01/F-02/F-06 时缺少回归护栏，未来重构容易重新引入焦点逃逸或不可读控件；间接增加键盘/读屏用户遇到回归的概率。

**复现/推演**
- 查看上述测试源码即可确认断言范围；运行 `cargo test -p sodamd-app custom_widgets` 只验证白名单控件（本次仅文档改动未执行测试，见验证记录）。

**最小修复建议**
- 沿用现有 AccessKit dump 测试框架（`main.rs:6415-6958`），补一个“打开设置后 AccessKit 树不包含/禁用背景控件且焦点在对话框内”的测试，以及一个“Esc/关闭后焦点回到编辑器”的测试；为 `error` 对话框加 Alert/live 属性断言。
- 对 Tab 焦点顺序写 egui 输入事件模拟测试（`egui::RawInput`/`Context::run` 已有用法可复用），覆盖编辑器 Tab 缩进与 Esc 退出的既有行为，防止修 F-02 时回归。

**风险 / 工作量**
- **S–M**（1–3 个测试，需要搭好焦点断言助手）。
- 风险：egui 测试 harness 的焦点模拟需要处理帧时序；测试应面向行为（节点角色/名称/焦点 id），不要锁死具体内部实现。

---

## 覆盖矩阵（需求项 → 发现）

| 需求项 | 结论 | 对应发现 |
|---|---|---|
| 自定义控件可读名称/角色/状态 | 部分缺失：标签/树/大纲/分段有名称与 selected；搜索行、图标按钮、窗口按钮、遮罩缺节点；脏状态/展开状态/层级缺失 | F-03、F-08、F-10 |
| 模态/浮层初始焦点、焦点顺序、关闭归还 | 缺失：除命令面板、查找、文件夹搜索字段、树编辑字段外均无初始焦点；无焦点圈定；仅命令面板/查找关闭归还编辑器焦点 | F-01、F-13 |
| 纯键盘：标签栏 | 可 Tab 到达并用 Enter 激活；新标签 `+` 无名称/焦点环；关闭按钮只在悬停或选中时显示；Tab 需逐项经过 | F-03、F-05 |
| 纯键盘：菜单栏 | `ui.menu_button` 可 Tab 进入，菜单方向键有测试（`main.rs:6858`）；无 Alt/F10 助记键；焦点视觉与 hover 相同 | F-05、F-11 |
| 纯键盘：命令面板 | 打开聚焦查询框、↑↓/Enter/Esc 可用、关闭归还编辑器焦点（正面）；选中项不播报、无 listbox 语义、Tab 可离开面板 | F-01、F-06、F-07 |
| 纯键盘：查找/替换 | Ctrl+F / Ctrl+H 打开并聚焦查询框、Enter/Shift+Enter 跳转、Esc 关闭并归还焦点（正面）；输入框无名称、上下按钮无名称、计数不播报、替换行缺独立标签 | F-03、F-04、F-06、F-07 |
| 纯键盘：文件夹搜索 | Ctrl+Shift+F 打开并聚焦查询框、Enter 搜索、Esc 关闭（正面）；结果行不可读/无焦点环/无方向键导航、关闭不归还焦点 | F-03、F-05、F-07、F-01 |
| 纯键盘：设置 | Ctrl+, 打开；Tab 可达所有控件；Esc/关闭按钮可关；**焦点不进入设置导致误输入背景正文**；输入框/分段/步进器语义不足 | F-01、F-04、F-10 |
| 纯键盘：对话框确认/取消 | 内置按钮 Tab/Enter/Space 可用；错误 Esc 可关；未保存 Esc=Cancel、冲突框有意禁用 Esc、恢复框无 Esc；全无初始焦点，关闭多不归还 | F-01、F-13 |
| Tab 导航（全局） | 编辑器 Tab 陷阱（F-02）；模态不隔离背景（F-01）；树/列表每行 Tab（F-08）；无 F6 区域切换（F-02/F-11） | F-01、F-02、F-08、F-11 |
| 错误/状态消息辅助技术可感知性 | 缺失：无 live region/alert，错误/导出/搜索结果/LaTeX 状态/计数都是普通文本 | F-06、F-07 |
| 快捷键冲突/缺失 | 未发现内部消费冲突；帮助表与实现不同源，平台显示漂移，遗漏新标签/移动行等，无 F6/F10 与菜单助记键 | F-11、F-02 |
| 焦点环可见性 | 仅 `text_input`、`choice_button`、`toggle_switch`、`MenuRow`、编辑器有明确处理；内置按钮 active 态弱；其余自绘控件无焦点视觉 | F-05 |
| 中英文案一致性 | 中文界面 `line {line}` 漏翻；i18n 测试仅守两个字段；快捷键文案未按平台/语言生成 | F-12、F-11 |
| 屏幕阅读器实测 | **未进行**（见开头未验证声明与 F-14） | — |

## 做得好的地方（保留并复用）

- AccessKit 已在 eframe features 中启用（`Cargo.toml:15`），且测试可导出 AccessKit 更新（`main.rs:6415`、`6443`）。
- 标签、文件树、大纲、分段选项、开关、工具栏按钮已调用 `widget_info`（`widgets.rs:126-133`、`397-404`、`841-849`、`1086-1093`、`1172-1179`；`menus.rs:1870-1872`），基础不错，主要是缺名称/状态/焦点视觉和少数控件。
- `toggle_switch`（`dialogs.rs:1247-1275`）与 `choice_button`（`widgets.rs:397-435`）同时具备名称、selected/toggled、焦点环与足够大的点击区域，是其它自绘控件的参考模板。
- 命令面板 `close_palette`（`main.rs:5087-5093`）与查找栏 `close_find`（`main.rs:3825-3831`）关闭时归还编辑器焦点；查找栏 Esc 关闭（`main.rs:4430-4433`）。
- 查找查询框支持 Enter/Shift+Enter 来回跳转并保持焦点（`main.rs:993-1000`）。
- 冲突对话框对数据安全的处理明确且有注释（`dialogs.rs:160-164`）；未保存对话框 Esc 映射为 Cancel（`dialogs.rs:45-47`）、标题栏关闭映射为 Cancel（`dialogs.rs:84-86`）——修复 F-01 时不要破坏这些语义。

## Top 5 quick wins

按“改动小、风险低、立即改善键盘/读屏体验”排序（不替代 F-01 的最高优先级修复；F-01 因涉及焦点作用域与背景 inert，工作量 M–L，单列为关键路径）：

1. **让文件夹搜索结果可读、可见**：给 `search_result_row` 补 `WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, "{file}:{line} {snippet}")`，并按 `response.has_focus()` 画焦点环（`widgets.rs:34-113`，参考 `toggle_switch` `dialogs.rs:1269-1275`）。工作量 S；同时解决 F-03/F-05/F-07 中用户最痛的结果列表。
2. **给 `icon_button` 加名称并接入 `widget_info`**：增加 `label` 参数，内部 `response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label))`；优先覆盖 `overlay_header` 的 `×`（`widgets.rs:239-252`）、查找上下箭头（`main.rs:1024-1029`）、新标签 `+`（`main.rs:4023-4024`），并补 `window_buttons` 三个名称（`widgets.rs:973-1036`）；`modal_backdrop` 不注册为可聚焦/可读按钮（`widgets.rs:192-207`）。工作量 S–M，主要成本是补 i18n 文案。
3. **给文本输入框补程序化标签**：让 `text_input`/多行 `TextEdit` 关联可见标题或设置显式 AccessKit 名称：`overlay_title` 返回 `Response` 供命令面板/查找/文件夹搜索 `labelled_by`；让 `settings_label` 返回 id 供 `texlive bin`/`preamble` 使用；为替换框补名称。工作量 S–M（`widgets.rs:323-377`、`main.rs:4985-5001`、`968-1001`、`836-890`、`dialogs.rs:560-604`、`1364-1444`）。可顺手 verify `Response::labelled_by`（依赖 `response.rs:1074-1078`）。
4. **为自定义控件加焦点环**：抽 `paint_focus_ring`，复用 `tokens.colors.focus_ring`，接入 `document_tab`/`paint_tab_close`、`tree_row`、`outline_row`、`palette_row`、`toolbar_button`、`window_buttons`、`icon_button`（`widgets.rs:763-789`、`855-945`、`116-182`、`1039-1116`、`1157-1215`、`948-969`、`973-1036`；`menus.rs:1854-1900`）；标签关闭按钮在键盘聚焦时也要可见。工作量 S–M，纯视觉、低行为风险。
5. **错误与状态可播报**：错误对话框 `error` 的错误文本节点通过 `ctx.accesskit_node_builder(id, |b| { b.set_role(Role::Alert); b.set_live(Live::Assertive); })` 标记并为错误框设置初始焦点（`dialogs.rs:113-158`、`egui-0.29.1/src/context.rs:3206-3223`）；导出状态、文件夹搜索状态/计数、LaTeX 状态、查找计数加 `Role::Status` + `Live::Polite`，仅在文本变化时更新（`main.rs:4656-4659`、`dialogs.rs:1315-1346`、`dialogs.rs:632-645`、`main.rs:1018-1022`）。工作量 S–M；如果只做一项，先做错误对话框（Critical/High 的兜底）。

## 未验证项与建议的后续验证

1. **读屏实机**：Windows Narrator + 可选 NVDA，逐项验证 F-01（打开设置后焦点/输入去向）、F-03（标题栏/查找箭头/搜索结果是否有名称）、F-06（错误框是否被播报）、F-07（命令面板选中项是否播报）。本次仅源码推演，无法替代 UIA 实测。
2. **应用内按键抽查**：用临时 `SODAMD_CONFIG_DIR` 启动，按 F-01/F-02/F-07 的复现步骤按键并截图/记录焦点。本次因并行资源协调与时间未执行，报告中相应标注“待实机确认”。
3. **平台差异**：macOS 上 `Modifiers::COMMAND` 与 `Ctrl` 的实际显示/拦截（F-11）；高对比度与 125%/150% 缩放下焦点环可辨识度（F-05）；Windows UIA 对 egui `Role::Button + Toggled` 的播报（F-10）。
4. **未覆盖范围**：`rfd` 系统文件/文件夹对话框、原生标题栏拖拽/双击、输入法候选窗、拖放文件、主题高对比度适配、窗口最小化/还原时的焦点记忆、嵌入字体在屏幕阅读器下的实际表现。

## 复核记录

- 本报告新增前：`git status --short` 为空，分支 `docs/a11y-keyboard-audit`，基线 `bb1fd13`。
- 所有 `路径:行号` 引用已用脚本逐条核对文件存在且行号在文件范围内；关键函数/片段已用 `sed`/`grep` 复核（`overlay_dialog`、`modal_backdrop`、`request_focus`、`handle_tab`、`lock_focus`、`icon_button`、`window_buttons`、`search_result_row`、`text_input`、`describe_document_tab`、`stepper_row`、`ShortcutKeys`、`en_and_zh_are_actually_translated` 等）。
- `cargo fmt --all -- --check` 结果见提交前记录（纯文档改动，未改 `.rs`；其余 clippy/test/build 门禁由 lead 集成后统一执行）。

## 修复状态（2026-12-31 集成分支追加）

本报告原始发现的 `路径:行号` 写于 Folio 品牌重命名前，文中的 `crates/app/src/bin/sodamd/` 现对应 `crates/app/src/bin/folio/`（代码已重命名，行号以审计时点为准）；保留原文作为历史记录。

本报告原始发现与行号保留为审计记录；后续 `fix/a11y-keyboard-focus`（`5d3fc58`，已合入 `develop`）落地了第一批修复：

- **已修复并有回归测试**：F-01（模态/命令面板/设置/恢复的焦点作用域、背景惰性与关闭后归还编辑器焦点）、F-03（按钮、标签页/关闭按钮、文件树/大纲行、搜索结果、工具栏、窗口按钮、文档标签、独立标签页等的名称/角色/状态）、F-04（查找、命令面板、文件夹搜索、设置与替换输入的程序化名称）、F-05（统一焦点环与标签关闭按钮键盘可见）、F-06（错误对话框、导出状态、文件夹搜索状态/计数与 LaTeX 状态的 live region）、F-13（恢复对话框关闭按钮/Esc/初始焦点）、F-14（模态焦点陷阱/背景惰性/live region headless 回归测试）。
- **仍未完成/待后续**：F-02 的完整 Tab 焦点陷阱替代路径（本次仅更新快捷键帮助的 Esc/Tab 说明）、F-07 列表/选中语义、F-08 文件树/大纲树键盘导航、F-09 右键菜单键盘入口、F-10 设置分段/步进器完整语义、F-11 快捷键帮助与绑定同源、F-12 中英文案清理；以及本报告列出的 Narrator/NVDA 实机与高对比度/缩放验证。
- 修复后的完整验证以集成分支四道门禁为准（793 passed / 13 ignored）；无障碍相关 headless 测试覆盖模态焦点、AccessKit 节点名称/状态与 live region，不等同真实屏幕阅读器验证。
