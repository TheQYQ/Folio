# 可维护性观测交接文档

> **日期**：2026-12-31
> **交接对象**：接手代码库可维护性观测与模块化重构的后续 agent
> **当前分支**：`develop`
> **当前 Project MI**：46.25（基线 39.40；阈值 35.00）
> **当前决策**：`MODULARIZE_AND_DEVELOP`（无红模块、无连续下降、依赖环 0、行覆盖率 83.07%）

---

## 一、你的角色与职责

你是 Folio 的**代码库可维护性观测与重构代理**：

1. 持续采集 Maintainability Index（MI，0-100，越高越易维护），维护观测历史。
2. 每轮计算 project MI、红模块占比、趋势，追加一条观测记录，更新报告。
3. 按决策规则判定 `FULL_REFACTOR_PROPOSAL` 或 `MODULARIZE_AND_DEVELOP`。
4. 在 `MODULARIZE_AND_DEVELOP` 下按 `lowest_functions` 排序，选低 MI 函数做行为等价的小步模块化重构，逐个提交、逐个记录观测、跑门禁。
5. 完成一批后走 `develop -> main` 的 PR 流程并收尾。

**方向注意**：MI 分数越高越易维护。触发重构提案是指 MI **低**到阈值以下，不是高分。

---

## 二、核心文件与口径

全部在 `.maintainability/` 下（均已入库；`__pycache__/` 已忽略）：

| 文件 | 作用 |
|---|---|
| `collect_mi.py` | 纯 Python 标准库 Rust 词法/分析器 + 报告生成器（唯一数据来源，不虚构数据） |
| `observations.jsonl` | 追加式历史记录，当前 86 条；**只能追加，不得覆盖或重写历史** |
| `MI_REPORT.md` | 由脚本生成的最新报告（每次 `--write` 重写，属预期） |

采集命令（在仓库根目录）：

```bash
export PATH="/d/develop/rust-tool/cargo/bin:$PATH"
cargo llvm-cov --workspace --locked --all-targets --json --summary-only --output-path target/coverage-summary.json
COV=$(python -I -c "import json;print(round(json.load(open('target/coverage-summary.json'))['data'][0]['totals']['lines']['percent'],2))")
python -I .maintainability/collect_mi.py --write --line-coverage "$COV"
git add .maintainability/MI_REPORT.md .maintainability/observations.jsonl
git commit -m "chore(maintainability): record <scope> observation"
```

脚本还支持 `--dry-run`（只打印不写）、`--config <json>`、`--commit/--root/--output-dir`（回放历史快照用）。

### 指标口径

- MI 公式（归一化 0-100，无注释加分）：`MI = clamp((171 - 5.2*ln(V) - 0.23*CC - 16.2*ln(SLOC)) * 100 / 171, 0, 100)`
- 函数 MI：对函数自身 SLOC、CC、Halstead Volume 套公式；子函数不计入父函数。
- 文件 MI：其函数的 SLOC 加权平均（无函数文件退回聚合公式）。
- 模块 MI：文件 MI 的 LOC 加权平均。
- Project MI：模块 MI 的 LOC 加权平均。
- 排除测试代码：`#[cfg(test)]` 区域、`#[test]` 函数、`tests/` 与 `*_tests.rs` 文件。
- 模块划分：`app::editor`、`app::tex`、`app::commands`、`app::export`、`app::shell`、`app::platform`、`app::ui`、`document`、`markdown`、`fs`、`config`、`theme`。

### 阈值与决策规则（当前配置：不自动整体重构）

| 规则 | 条件 | 当前值 |
|---|---|---|
| A1 | project MI < 35 且连续 3 次下降 | 46.25，趋势 `[46.21, 46.21, 46.25]` |
| A2 | 红模块 LOC 占比 > 30% 且存在核心模块为红 | 0% |
| A3 | 系统性结构证据（依赖环、集中 churn 等） | 依赖环 0 |
| 红线 | 模块 MI < 10 为红模块 | 无 |

核心模块：`app::editor`、`app::shell`、`app::commands`、`app::tex`、`app::export`、`markdown`、`document`、`fs`。

---

## 三、当前状态快照（2026-12-31）

- 最近一次观测记录为 `.maintainability/observations.jsonl` 第 86 条（提交 `e06e6e6`）：project_mi 46.25、red_loc_ratio 0.00%、trend `[46.21, 46.21, 46.25]`、line coverage 83.07%、decision `MODULARIZE_AND_DEVELOP`。
- 注意：在 `e06e6e6` 之后，仓库又合入了 2026-12-31 功能/性能/无障碍批次并完成了 `SodaMD → Folio` 更名（`crates/app/src/bin/sodamd/` → `crates/app/src/bin/folio/`），因此当前 `.maintainability/MI_REPORT.md` 仍停留在改名前的 `e06e6e6` 快照；新一轮开工前应先运行 `collect_mi.py --write --line-coverage` 刷新当前 `folio` 代码树的观测记录与报告。

模块 MI（由低到高）：`app::ui` 44.57、`app::commands` 45.28、`app::export` 45.49、`app::editor` 45.84、`app::platform` 45.89、`app::shell` 46.40、`fs` 48.30、`markdown` 48.34、`app::tex` 49.26、`theme` 49.42、`document` 49.66、`config` 60.84。

### 下一批低 MI 函数候选（按 2026-12-31 第 86 条观测）

| MI | 函数 |
|---|---|
| 30.14 | `chrome.rs::subclass_proc` |
| 31.22 | `editor/table_grid.rs::show_table` |
| 31.33 | `commands.rs::block_prefix` |
| 31.35 | `editor/table_grid.rs::cell_job` |
| 31.47 | `main.rs::apply` |
| 31.76 | `main.rs::export_html` |
| 31.79 | `dialogs.rs::shortcuts` |
| 31.86 | `editor/decorations.rs::code_copy_chip` |
| 31.91 | `dialogs.rs::latex_compile` |
| 31.94 | `dialogs.rs::versions` |

排序会随重构变化：**每轮开工前重新读 `observations.jsonl` 最后一条的 `lowest_functions`**，以最新列表为准。

---

## 四、标准工作流（每一步都要执行）

1. **同步与分支**：`git fetch origin`；确认 `develop` 干净；按 `AGENTS.md` 第 9 节从 `origin/develop` 建分支（如 `refactor/<scope>-<target>`）。本仓库习惯：多子代理并行时用独立 worktree（放 `target/wt-*`，gitignored），按文件划分写作用域，避免同文件并发写。
2. **重构**：只做行为等价的任务拆分/抽取，保持公共 API 不变、顺序与副作用不变；不加依赖、不加 `unsafe`、不用 `#[allow]` 压 lint；注释只写“为什么”。
3. **单函数一提交**：先验证 `cargo fmt --all`，然后提交（如 `refactor(editor): split ...`）。工作区只暂存明确路径。
4. **四道门禁**（每提交或每批都跑，报告退出码）：
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo test --workspace --locked --all-targets --no-fail-fast`
   - `cargo build --workspace --locked`
   - 涉及 markdown/解析/导出时加跑 `cargo test -p folio-markdown --locked --test conformance`，确认 GFM round-trip 672/672 与 HTML 导出 672/672。
5. **记录观测**：按上面“二”的命令测覆盖率并调用 `collect_mi.py --write --line-coverage`，随后提交 `chore(maintainability): record <scope> observation`（只提交 `.maintainability/MI_REPORT.md` 与 `.maintainability/observations.jsonl`）。**不得跳过，不得手改观测历史。**
6. **合并与发布**：把分支的提交逐个 cherry-pick 到 `develop`（保持单函数提交历史），在 `develop` 上重跑四道门禁，`git push origin develop`；开 PR `develop -> main`，等 `gh pr checks <N> --watch` 全部通过且 `CI gate` 为 pass，再 `gh pr merge <N> --merge --delete-branch=false`；切回本地 `main` 做 `git pull --ff-only origin main`，再切回 `develop`。
7. **每轮输出**：一段 JSON 决策摘要（含 `project_mi`、`red_module_ratio`、`red_loc_ratio`、`trend`、`decision`、`reason`、门禁退出码） + 一份 Markdown 报告（当前 MI 概览、红模块、趋势、决策依据、本轮工作、测试结果、下一步）。

---

## 五、环境与命令备忘（本机 Windows + Git Bash）

```bash
export PATH="/d/develop/rust-tool/cargo/bin:$PATH"   # cargo 不在默认 PATH
```

- Python 使用已安装的 Python 3（隔离模式 `python -I`；仓库脚本只用标准库）。
- cargo 版本 1.100.1；若本机未安装 `cargo-llvm-cov`，可在 CI 的 Coverage job 或安装后采集覆盖率。
- 本地没有 `cargo-audit` / `cargo-deny` 可执行文件；安全审计靠 CI 的 Security audit job（`cargo audit` + `cargo deny`）。若新增 RustSec 公告导致 CI 审计失败，按既有做法同步更新 `.cargo/audit.toml` 与 `deny.toml` 的 ignore 并写明原因（漏洞项两处同步，unmaintained 项只写 `deny.toml`）。
- 运行中的 `folio.exe` 会锁住构建产物，构建前先关闭。
- `core.autocrlf=true` 会让被工具改为 LF 的文件在 `git status` 显示修改但 `git diff` 为空；确认为空后可直接 `git add` 刷新索引。
- bash 的 `ls`/`grep` 等若不在 PATH，用 `/usr/bin/ls` 等绝对路径。
- 并行子代理：在 `target/wt-<name>` 建 worktree 和独立分支，子代理只改自己的文件，完成后由集成者复核 diff、逐个 cherry-pick 到 `develop`、跑全量门禁再清理 worktree。分支名若与历史残留分支冲突，换一个后缀。

---

## 六、硬约束与红线

- 不引入 Chromium/Electron；不新增 GPL 依赖；不新增基础依赖（先 std、再已有依赖）。
- 不引入 `unsafe`（唯一例外是 `chrome.rs` 的 Win32 边界）。
- GFM 一致性只升不降：672/672 是下限。
- 四道门禁必须全绿；不得删除测试、不得屏蔽静态检查来“改善” MI。
- 不得只凭 MI 做破坏性重构；不得覆盖 `.maintainability/observations.jsonl` 历史；不得虚构数据（缺失项如实写出）。
- 分支流程：不得在 `main`/`develop` 上直接开发；`develop` 验证通过后才能合入 `main`；`main` 通过 PR 合并。
- 禁止 `git reset --hard`、`git checkout .`、`git clean -fd`、`git stash`、force push、`git commit --no-verify`、`git add -A`/`git add .`。
- 不修改仓库外的原版参考 `D:\code\VibeCoding_Self\tmp\acrhive\`；不覆盖 `%APPDATA%\colamd`。
- 未经明确批准不执行不可逆/高成本操作（删除数据集或权重、长时间训练、批量收费 API、清空目录、覆盖生产配置等）。

---

## 七、接手后第一步

1. 读 `AGENTS.md`（项目规则与门禁）与本文档。
2. 在 `develop` 跑一遍四道门禁确认基线（预期全部退出码 0；测试约 793 项通过、13 项忽略）。
3. 读取 `.maintainability/observations.jsonl` 最后一条的 `lowest_functions`，按最新排序选下一批 6-8 个目标。
4. 按第四节流程开工；如需并行，按第五节搭建独立 worktree 并派发子代理。
5. 每轮结束按第四节第 7 步输出 JSON 决策摘要与 Markdown 报告。
