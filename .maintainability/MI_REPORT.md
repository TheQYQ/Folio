# SodaMD Maintainability Index Report

| Field | Value |
|---|---|
| Observed at | 2026-12-29T09:40:36+08:00 |
| Commit | `248b02a17bf10babd106cd0849477c5418353f7f` |
| Tool | `custom Python stdlib Rust token analyzer (.maintainability/collect_mi.py)` |
| Language / stack | Rust 2024 workspace (6 crates, egui/eframe) |
| Project MI (LOC-weighted) | **41.64** |
| Red modules (MI < 10.0) | 0 |
| Red module LOC ratio | 0.00% |
| Decision | **MODULARIZE_AND_DEVELOP** |

## 1. Scope and methodology

- Analyzed files: 48 Rust source files under `crates/` (production code).
- Excluded as test-only: `crates/*/tests/**` and `*_tests.rs` files; `#[cfg(test)]` items and `#[test]` functions are stripped from the token stream before metrics are computed.
- SLOC = physical lines containing at least one non-comment code token.
- Cyclomatic complexity (CC) = 1 + `if` + `for` + `while` + `loop` + `match` arms (`=>`) + `&&` + `||`. The `?` operator is not counted.
- Halstead: token-based; operators are punctuation and Rust keyword tokens, operands are identifiers, lifetimes and literals. Volume `V = (N1 + N2) * log2(n1 + n2)`.
- MI (normalized 0-100): `clamp((171 - 5.2*ln(V) - 0.23*CC - 16.2*ln(SLOC)) * 100 / 171, 0, 100)`.
- File MI = SLOC-weighted average of its functions' MI; a function-less file falls back to the formula over its aggregate values. Module MI = SLOC-weighted average of file MI. Project MI = SLOC-weighted average of module MI.
- Weights use production SLOC (test code excluded so tests do not mask production maintainability).

Thresholds in force: project MI < 35.0, red module MI < 10.0, red module LOC ratio > 30.0%, trend window 3 observations.

These are the suggested defaults from the task template; MI formulas that penalize file size and volume are sensitive to calibration. If these thresholds are intentional, no action is needed.

## 2. Current MI overview

| Module | Files | SLOC | Functions | Avg CC/fn | Module MI | Status |
|---|---:|---:|---:|---:|---:|---|
| `app::editor` | 13 | 10430 | 362 | 4.62 | 40.59 | OK |
| `app::ui` | 7 | 5548 | 133 | 4.17 | 38.27 | OK |
| `app::shell` | 3 | 5500 | 218 | 4.36 | 40.40 | OK |
| `app::commands` | 2 | 2396 | 88 | 5.75 | 42.20 | OK |
| `app::export` | 1 | 1789 | 77 | 3.62 | 43.36 | OK |
| `app::tex` | 7 | 1571 | 76 | 2.93 | 45.87 | OK |
| `markdown` | 2 | 1529 | 67 | 4.49 | 43.58 | OK |
| `document` | 3 | 1080 | 52 | 4.27 | 47.80 | OK |
| `theme` | 2 | 840 | 37 | 1.41 | 49.42 | OK |
| `fs` | 6 | 693 | 37 | 3.49 | 48.30 | OK |
| `app::platform` | 1 | 442 | 19 | 3.63 | 45.89 | OK |
| `config` | 1 | 147 | 15 | 0.60 | 60.84 | OK |
| **Total / project** | 48 | 31965 | 1181 | 5.15 | **41.64** | OK |

## 3. Red modules and red files

No red modules (all module MI >= 10.0).

Lowest-MI production files (top 10):

| File | Module | SLOC | CC | Volume | MI |
|---|---|---:|---:|---:|---:|
| `crates/app/src/bin/sodamd/editor/decorations.rs` | `app::editor` | 1104 | 167 | 82145 | 30.94 |
| `crates/app/src/bin/sodamd/menus.rs` | `app::ui` | 1648 | 243 | 111958 | 31.56 |
| `crates/app/src/bin/sodamd/dialogs.rs` | `app::ui` | 1368 | 164 | 92991 | 32.58 |
| `crates/app/src/bin/sodamd/widgets.rs` | `app::ui` | 1030 | 63 | 67573 | 37.39 |
| `crates/app/src/bin/sodamd/editor/blocks.rs` | `app::editor` | 182 | 42 | 9207 | 37.67 |
| `crates/app/src/bin/sodamd/editor/syntax.rs` | `app::editor` | 210 | 38 | 12368 | 37.92 |
| `crates/app/src/bin/sodamd/tex/document.rs` | `app::tex` | 368 | 72 | 21177 | 38.79 |
| `crates/app/src/bin/sodamd/editor/view.rs` | `app::editor` | 3187 | 434 | 237745 | 39.12 |
| `crates/app/src/bin/sodamd/editor/layout.rs` | `app::editor` | 656 | 164 | 45849 | 39.13 |
| `crates/app/src/bin/sodamd/main.rs` | `app::shell` | 4989 | 879 | 409697 | 39.37 |

Lowest-MI functions (top 10):

| Function | File:line | SLOC | CC | Volume | MI |
|---|---|---:|---:|---:|---:|
| `segmented_view` | `crates/app/src/bin/sodamd/editor/view.rs:1392` | 190 | 30 | 11145 | 17.92 |
| `segment_editor` | `crates/app/src/bin/sodamd/editor/view.rs:1782` | 224 | 15 | 10742 | 18.49 |
| `find_bar` | `crates/app/src/bin/sodamd/main.rs:3983` | 181 | 28 | 8962 | 19.31 |
| `paint` | `crates/app/src/bin/sodamd/editor/decorations.rs:586` | 190 | 20 | 10854 | 19.34 |
| `code_block_controls` | `crates/app/src/bin/sodamd/editor/decorations.rs:974` | 179 | 24 | 10610 | 19.44 |
| `latex_compile` | `crates/app/src/bin/sodamd/dialogs.rs:628` | 175 | 27 | 8453 | 19.94 |
| `footer` | `crates/app/src/bin/sodamd/main.rs:4293` | 178 | 21 | 9760 | 20.15 |
| `tab_row` | `crates/app/src/bin/sodamd/main.rs:3474` | 141 | 31 | 8325 | 21.50 |
| `editor_context_menu` | `crates/app/src/bin/sodamd/menus.rs:1025` | 151 | 27 | 7700 | 21.62 |
| `handle_block_navigation` | `crates/app/src/bin/sodamd/editor/view.rs:2607` | 137 | 33 | 7233 | 21.93 |

## 4. Trend

- Observation history: 13 record(s) in `.maintainability/observations.jsonl` (this record included).
- Recent project MI series (window 3): `[41.52, 41.52, 41.64]`
- Trend: not a 3-point consecutive decline.

## 5. Decision basis and auxiliary evidence

- Reason: project_mi=41.64 (threshold 35.00); red_loc_ratio=0.00% (threshold 30.00%); red modules: none; trend points=3 (need 3 consecutive declines); crate dependency cycles=0; line coverage=82.69%
- Auxiliary evidence: crate dependency cycles = 0; line coverage = 82.69%; git churn (last 30 days, commits touching Rust) = 204; open defect rate unavailable offline (no issue tracker access, not fabricated).
- 30-day commit frequency by module (commits touching the module): `app::shell`=98, `app::editor`=88, `app::ui`=63, `app::commands`=25, `markdown`=20, `theme`=17, `fs`=16, `document`=15, `app::platform`=11, `app::export`=10, `config`=9, `app::tex`=2, `other`=2.
- Test-only code excluded from MI weights: yes; tests remain in the normal test/gate runs.

## 6. This round's execution

- Record baseline maintainability observation and keep history in .maintainability/observations.jsonl
- Adopt the documented module boundary map and interface contracts
- Work module-by-module using the prioritized task list; keep public API and GFM conformance baseline intact
- Re-run .maintainability/collect_mi.py after each commit and append a new observation

## 7. Module boundary map (for modular development)

| Module | Ownership | Primary files |
|---|---|---|
| `app::shell` | App lifecycle, window/event loop, tab model, workspace/session state | `crates/app/src/bin/sodamd/main.rs`, `tabs.rs`, `build.rs` |
| `app::ui` | Menus, dialogs, widgets, design-token styling, embedded fonts, icons, i18n | `dialogs.rs`, `menus.rs`, `widgets.rs`, `style.rs`, `fonts.rs`, `icons.rs`, `crates/app/src/i18n.rs` |
| `app::platform` | OS-specific window chrome and shell integration (only Win32 boundary) | `chrome.rs` |
| `app::editor` | Markdown editing surface: spans, layout, view, table grid, decorations, undo bridge, images | `editor/**`, `editor.rs` |
| `app::commands` | Text commands, table model, editing transformations | `commands.rs`, `commands/table_model.rs` |
| `app::export` | PDF/HTML export pipeline and print integration | `pdf_export.rs` |
| `app::tex` | TeX Live discovery, process runner, formula/document compile, cache and service | `tex/**` |
| `document` | Block tree (GFM corpus only), outline extraction, disk version history | `crates/document/src/**` |
| `markdown` | pulldown-cmark parse/serialize, HTML export, GFM conformance suite | `crates/markdown/src/**` |
| `fs` | Encoding detection, atomic writes, watcher, tree ops, media import | `crates/fs/src/**` |
| `config` | Preferences persistence | `crates/config/src/**` |
| `theme` | Design tokens, theme presets, generated preset table | `crates/theme/src/**`, `crates/theme/build.rs` |

Interface contracts (current, to preserve during modular work):

- Dependencies stay one-directional: `app` -> `{config, document, fs, markdown, theme}` and `markdown` -> `document`; no crate cycles (verified: 0).
- `Tab.text` remains the single runtime source of truth; every edit goes through `Tab::edited()` and the external-edit closure (`select_chars` -> `text_replaced` -> `feed_undo`).
- `editor::markdown::spans` returns ordered, non-overlapping document-byte ranges covering the source; `editor::layout` preserves exact coverage.
- Cross-module UI state stays in `Shell`; background work returns through typed results carrying generation counters.
- Public API, GFM block-tree round-trip 672/672, GFM HTML export assertions 672/672, and all four gates must not regress.

Migration order and prioritized development task list:

1. `app::shell` / `app::editor` boundary: extract non-rendering helpers from `main.rs` and `editor/view.rs` into their owning modules before adding features; keep re-exports stable.
2. `app::ui` / `app::platform`: keep Win32 `unsafe` isolated in `chrome.rs`; route platform actions through existing shell/chrome functions.
3. `app::commands` / `app::editor`: preserve the char/byte offset conversion entry points and avoid duplicate conversions.
4. `app::tex` / `app::export`: keep TeX services behind the existing service queue; exports must degrade gracefully when TeX Live is absent.
5. `document`, `markdown`, `fs`, `config`, `theme`: hold public APIs and GFM baselines; change only behind existing entry points.

## 8. Test and gate results

See the final response/commit record for this round; run the four gates after any product change:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
```

## 9. Next steps

- Continue module-by-module development under `MODULARIZE_AND_DEVELOP`; each commit appends a fresh observation with `python .maintainability/collect_mi.py --write`.
- Track project MI, red module LOC ratio and trend; if A1/A2/A3 trigger, revert to a `FULL_REFACTOR_PROPOSAL` with impact and rollback plan.
