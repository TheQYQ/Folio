# SodaMD Maintainability Index Report

| Field | Value |
|---|---|
| Observed at | 2026-12-30T12:27:37+08:00 |
| Commit | `58273d2faf10067d57c5a4da316695714a055536` |
| Tool | `custom Python stdlib Rust token analyzer (.maintainability/collect_mi.py)` |
| Language / stack | Rust 2024 workspace (6 crates, egui/eframe) |
| Project MI (LOC-weighted) | **45.10** |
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
| `app::editor` | 13 | 11125 | 428 | 3.92 | 44.16 | OK |
| `app::ui` | 7 | 5994 | 188 | 2.85 | 43.37 | OK |
| `app::shell` | 3 | 5732 | 262 | 3.64 | 45.33 | OK |
| `app::commands` | 2 | 2442 | 96 | 5.27 | 44.19 | OK |
| `app::export` | 1 | 1811 | 81 | 3.44 | 44.23 | OK |
| `app::tex` | 7 | 1614 | 82 | 2.74 | 47.87 | OK |
| `markdown` | 2 | 1570 | 78 | 3.78 | 48.34 | OK |
| `document` | 3 | 1095 | 56 | 4.00 | 49.66 | OK |
| `theme` | 2 | 840 | 37 | 1.41 | 49.42 | OK |
| `fs` | 6 | 693 | 37 | 3.49 | 48.30 | OK |
| `app::platform` | 1 | 442 | 19 | 3.63 | 45.89 | OK |
| `config` | 1 | 147 | 15 | 0.60 | 60.84 | OK |
| **Total / project** | 48 | 33505 | 1379 | 4.55 | **45.10** | OK |

## 3. Red modules and red files

No red modules (all module MI >= 10.0).

Lowest-MI production files (top 10):

| File | Module | SLOC | CC | Volume | MI |
|---|---|---:|---:|---:|---:|
| `crates/app/src/bin/sodamd/editor/blocks.rs` | `app::editor` | 182 | 42 | 9207 | 37.67 |
| `crates/app/src/bin/sodamd/dialogs.rs` | `app::ui` | 1467 | 162 | 99303 | 37.94 |
| `crates/app/src/bin/sodamd/widgets.rs` | `app::ui` | 1131 | 63 | 71960 | 40.66 |
| `crates/app/src/bin/sodamd/editor/decorations.rs` | `app::editor` | 1223 | 169 | 90759 | 41.10 |
| `crates/app/src/bin/sodamd/tex/process.rs` | `app::tex` | 196 | 22 | 10392 | 41.27 |
| `crates/app/src/bin/sodamd/editor/layout.rs` | `app::editor` | 679 | 164 | 47267 | 41.57 |
| `crates/app/src/bin/sodamd/menus.rs` | `app::ui` | 1894 | 225 | 126912 | 42.82 |
| `crates/fs/src/io.rs` | `fs` | 50 | 8 | 3227 | 43.02 |
| `crates/app/src/bin/sodamd/editor/history.rs` | `app::editor` | 153 | 23 | 7258 | 43.56 |
| `crates/app/src/bin/sodamd/commands.rs` | `app::commands` | 1983 | 416 | 143588 | 43.58 |

Lowest-MI functions (top 10):

| Function | File:line | SLOC | CC | Volume | MI |
|---|---|---:|---:|---:|---:|
| `measure_environment` | `crates/app/src/bin/sodamd/editor/math.rs:1929` | 93 | 21 | 5414 | 28.09 |
| `draw_blocks` | `crates/app/src/bin/sodamd/pdf_export.rs:1013` | 98 | 17 | 5196 | 28.26 |
| `content` | `crates/app/src/bin/sodamd/main.rs:4192` | 99 | 12 | 6276 | 28.26 |
| `text_view` | `crates/app/src/bin/sodamd/editor/view.rs:543` | 101 | 13 | 5505 | 28.34 |
| `menu_frame` | `crates/app/src/bin/sodamd/menus.rs:286` | 97 | 15 | 5400 | 28.51 |
| `macro_definition` | `crates/app/src/bin/sodamd/editor/math.rs:612` | 94 | 25 | 3594 | 28.70 |
| `fenced_code_blocks` | `crates/app/src/bin/sodamd/editor/decorations.rs:895` | 84 | 22 | 5572 | 28.84 |
| `code_language_chip` | `crates/app/src/bin/sodamd/editor/decorations.rs:1140` | 101 | 12 | 4634 | 28.99 |
| `cell_text` | `crates/app/src/bin/sodamd/editor/table_grid.rs:1091` | 93 | 20 | 4178 | 29.02 |
| `tree_row` | `crates/app/src/bin/sodamd/widgets.rs:1039` | 100 | 8 | 4926 | 29.44 |

## 4. Trend

- Observation history: 60 record(s) in `.maintainability/observations.jsonl` (this record included).
- Recent project MI series (window 3): `[44.99, 45.04, 45.1]`
- Trend: not a 3-point consecutive decline.

## 5. Decision basis and auxiliary evidence

- Reason: project_mi=45.10 (threshold 35.00); red_loc_ratio=0.00% (threshold 30.00%); red modules: none; trend points=3 (need 3 consecutive declines); crate dependency cycles=0; line coverage=82.49%
- Auxiliary evidence: crate dependency cycles = 0; line coverage = 82.49%; git churn (last 30 days, commits touching Rust) = 251; open defect rate unavailable offline (no issue tracker access, not fabricated).
- 30-day commit frequency by module (commits touching the module): `app::shell`=108, `app::editor`=107, `app::ui`=73, `app::commands`=27, `markdown`=23, `theme`=17, `document`=16, `fs`=16, `app::export`=11, `app::platform`=11, `config`=9, `app::tex`=3, `other`=2.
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
