# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.0] - 2026-12-31

### Added

- Adopted the Folio folded-page app icon and added an icon style picker in Settings.

- Optional local TeX Live integration (never bundled, no new Rust crates):
  automatic tool discovery from Settings/PATH/common directories; Markdown
  formulas render through `latex` + `dvipng` at 600 DPI with an on-disk cache
  and settings-configurable preamble, falling back to the built-in TeX subset
  when tools are missing, loading, or fail.
- HTML and PDF exports render Markdown math through the same TeX Live cache
  (with source fallback and fallback counts in reports).
- `.tex` document support: `.tex` appears in the workspace tree, folder search
  and open/save dialogs, opens in plain source mode, and compiles via File menu,
  command palette or `Ctrl+Shift+L` with `latexmk`/engine selection, in-app
  diagnostics/log dialog, and opening the PDF in the system default viewer.
- Settings for TeX Live bin directory, formula preamble, enable toggle, and
  document engine, persisted with backward-compatible defaults.
- Session restore now reopens saved tabs in order and restores the active tab,
  per-tab cursor and scroll position, sidebar visibility/panel/root/expanded
  folders, and find/replace bar state. Missing or unreadable files are skipped,
  out-of-range positions are clamped, old `session` path lists still load, and
  untitled documents and crash snapshots keep their existing semantics.
- Folder search now supports workspace-wide replacement: background previews,
  per-file and per-match selection, replacement of selected matches or all
  matches, preserved encoding/BOM/line endings, atomic writes, external-change
  and unsaved-tab safeguards, and a persistent per-folder multi-step undo
  stack backed by session backups. Replacement options include regex
  (`regex-lite`, with capture expansion and multiline matches), match case,
  Unicode-aware whole word, preserve case (UPPER/lower/Title), and NFC
  normalization. Folder results are capped at 200 hits with a visible
  truncation notice; Replace All acts on the listed results only.
- Added an ignored complex-document frame benchmark (table-, image-, formula-,
  and mixed-large documents) and its release baseline report, with hotspots
  and measurement limits.
- Added an accessibility and keyboard-only audit report (14 findings with code
  evidence and Top 5 quick wins) and landed the first remediation batch:
  modal/palette/settings/recovery focus trapping and editor-focus restoration,
  background shortcut suppression, accessible names/roles/states for custom
  controls and text inputs, visible focus rings (including tab close buttons),
  live-region announcements for errors/status messages, recovery-dialog
  close/Esc/initial focus, and headless AccessKit regression tests.

### Changed

- Rebranded the workspace and product from SodaMD to **Folio**: renamed
  workspace crates to `folio-{app,config,document,fs,markdown,theme}`, binary
  to `folio` / `Folio.exe`, default config directory to `%APPDATA%\folio`
  (`FOLIO_CONFIG_DIR`), asset quarantine folder to `.folio-trash`, installer
  script to `packaging/windows/Folio.iss`, and repository links to
  `TheQYQ/Folio`.
- Completed the UI visual polish pass: harmonized generated theme presets,
  unified small radii, footer hit targets and icon strokes, and refined
  document caret and text selection rendering.
- Complex-document editing and scrolling reuse a revision-scoped per-item
  Markdown parse cache in the block view (with a full-document seed and
  fallback to full parsing when cross-block structure changes). In the
  synthetic release benchmark, `mixed-large` input median dropped 162.2 →
  21.7 ms and scroll p95 152.4 → 15.1 ms; `table-dense` input median dropped
  26.5 → 5.3 ms; `formula-dense` input median dropped 4.6 → 1.8 ms. Cold
  opening and reflow are unchanged, and `mixed-large` input median remains
  slightly above the 16.7 ms frame budget.
- Maintenance batch (2026-12-28 → 2026-12-31): behavior-preserving refactors
  across the app shell, editor, menus, commands, export, math and filesystem
  modules (83 `refactor(...)` commits), tracked with the stdlib-only
  `.maintainability/collect_mi.py` collector and its append-only
  `observations.jsonl`. At 2026-12-31 the project maintainability index rose
  from 39.40 to 46.25 across 86 observations, with line coverage 83.07% and no
  red modules or crate dependency cycles. Added menu bar and Edit menu
  rendering tests (`6e92ce1`).

### Fixed

- Wrapped lines in rendered/committed table cells now use the same hanging
  indent as body lists, tasks, and blockquotes; the actively edited cell still
  uses the independent text widget and keeps its existing behavior.
- Closing a file watcher now releases the target and parent directory handles
  synchronously (`1254621`), so an immediate rename or delete of a watched file
  no longer fails with a sharing violation on Windows.
- Software-rendered sessions (for example the WARP adapter on a Windows cloud
  VM) no longer repaint the whole window at idle: when wgpu selects a CPU
  adapter, the caret stops blinking, egui transitions are disabled, and
  per-pixel dithering is skipped. Focused idle CPU drops from roughly 60-100%
  of one core to zero; hardware-GPU sessions keep the normal look and motion.

### Security

- Ignored RUSTSEC-2026-0740 (zbus 4.4.0) and RUSTSEC-2026-0741 (zvariant 4.2.0)
  in `.cargo/audit.toml` and `deny.toml` with documented reasons: both arrive
  only through Linux-only `accesskit_unix` / `atspi-common` dependencies, and
  the fixed releases require a newer egui/accesskit stack.

## [0.5.1] - 2026-12-27

### Added

- Fenced multi-line display math (`$$...$$`) inside GFM table cells works when
  `<br>` supplies the line breaks: `math_source` now accepts the
  newline-trimmed content span, and `cell_text`/`cell_job` reserve each source
  line of the formula separately so subsequent cell lines collapse to zero
  height.
- TeX subset additions: `\overset`, `\underset`, `\stackrel`,
  `\phantom`, `\hphantom`, `\vphantom`, `\smash` (including `[t]`/`[b]`),
  `\substack`, and aliases `\dots`, `\lnot`, `\gets`, `\mid`, `\colon`,
  `\dfrac`; text wrappers `\textrm`, `\textnormal`, `\textbf`, `\textit` and
  `\texttt` now reuse the existing text styles.

### Fixed

- `split` and the new `flalign`/`flalign*` aliases now align like `aligned`
  rather than centering their columns.
- Documented reboot/session persistence as an accepted risk: the installer
  only copies files and writes HKCU associations (no service, driver or
  startup entry); normal exit saves saved-file paths and window size, while
  untitled tabs, cursor/scroll positions and crashes remain outside session
  restore.

## [0.5.0] - 2026-12-27

### Added

- Universal top-level block segmentation for all non-source WYSIWYG documents
  (tables remain grid widgets; surrounding blocks virtualize independently),
  with `blocks()` from `editor/blocks.rs` wired into `DocumentScan` /
  `segments` / `widget_ranges` and 7 unit tests.
- Cross-block selection: document-wide Ctrl+A, Shift+arrow boundary navigation,
  mouse drag across blocks, selection painting/rect, and typed text, delete,
  cut, paste and formatting over a multi-block selection; cross-block selection
  is preserved across formatting and represented as a document-level history
  step.
- Release builds also publish `SodaMD-<version>-portable.zip` with `SodaMD.exe`,
  a `SodaMD.cmd` launcher that keeps config beside the executable and a
  `README.txt`; `SHA256SUMS.txt` covers both the installer and the portable zip
  with LF line endings so standard `sha256sum -c` verification works.
- Optional Windows code signing in the release workflow using
  `WINDOWS_CERTIFICATE_BASE64` / `WINDOWS_CERTIFICATE_PASSWORD` secrets
  (`signtool` sign + verify); skipped with a notice when unconfigured.
- HTML export accepts `HtmlExportOptions` (theme palette, body font size, line
  height, content width, auto-dark switch); app HTML export now follows the
  active theme and editor typography instead of the hard-coded default palette.
- PDF export accepts `PdfStyle` (active theme palette plus body size, leading
  and page margins scaled from the editor font size, line height and content
  width preferences) and returns a `PdfReport` listing missing images, omitted
  raw HTML, unrendered footnotes and PDF writer warnings; the app surfaces these
  warnings without deleting the exported PDF.
- `to_html_commonmark` renders a CommonMark-only HTML fragment; the GFM HTML
  conformance test now applies extensions only in the spec's `(extension)`
  sections and passes **672/672**.
- Outline extraction recognizes Setext headings inside blockquotes and list
  items, matching pulldown-cmark while still rejecting thematic breaks after
  list items.
- `Shift+Insert` image-only clipboard paste works like Ctrl+V; undoing an image
  insertion moves its `.assets` copy into the existing quarantine and redo
  restores it.
- Table cells cache parsed Markdown spans per cell widget, and a manual release
  benchmark (`bench_plain_editing_frames`) reports headless typing and scrolling
  frame times for 1 MB and 5 MB plain text.
- Scripted editor trace tests cover the block surface (typing, external format
  command + undo/redo, CJK selection, cross-block selection).
- Bench corpus scenario `file-plain-5mb` for a table-free 5 MB control document;
  `Measure-SodamdStartup.ps1` and `Summarize-Bench.py` report it alongside the
  existing table-bearing scenario.

### Changed

- Removed the `Page::mode`/`EditMode` test seam; all non-source WYSIWYG
  documents now always use the block editor, while source mode keeps the
  whole-page plain `TextEdit` path.
- Removed the dead page-WYSIWYG branches and legacy table-geometry fixtures
  from `text_view`/`decorations`/`layout` (`TableColumns`, `align_tables`,
  `column_alignments`, `line_text`, `TableColumn` bands); source mode lays out
  an unstyled plain `TextEdit`.
- Added `editor::commit_external_edit` as the shared path for text commands,
  slash commands, smart-wrap/URL-paste hooks, clipboard paste, cut, image
  insertion and list/quote continuation: one revision bump, selection handoff,
  mode invalidation and undo recording per edit.
- Leaving the segmented editor surface for page/source mode clears its
  document-level undo stack (`clear_document_history`), so a source-mode round
  trip cannot report stale undo availability after editing outside the
  segmented widgets.
- Extracted the segmented editor's document-level undo/redo stacks into
  `editor/history.rs` (`DocumentHistory`), with direct tests for undo/redo
  selections, redo clearing and the 100-step bound; `table_grid.rs` keeps the
  widget-facing wrappers and the shared per-tab state is now named
  `EditorState`.
- Ultra-narrow pages clamp side padding and fall back to the un-hung layout when
  the hanging indent cannot fit; table row parsing now handles pipe-free body
  rows, deeper list-item indentation, and stops tables at thematic breaks and
  headings.
- Release workflow pins GitHub Actions to commit SHAs; it uses the runner's
  preinstalled Inno Setup 6 when present and falls back to choco 6.4.0.
- File → Version History is now History & Recovery. The window shows saved
  versions plus autosave, latest recovery-backup status and any history
  snapshot error, while the startup recovery prompt keeps its explicit
  Restore all / Discard all contract.
- Theme presets now come only from the 32 editor stylesheets containing
  `--editorBgColor:`. The 31 Prism syntax themes and 2 export stylesheets stay
  as source files but are no longer offered as editor themes; old stored
  preference names such as `"Dracula (Prism)"`, `"Academic"` or `"Liber"`
  migrate to a valid editor preset on load.
- The command palette and menus no longer expose the five commands that did
  not render as WYSIWYG: Table of Contents (`[TOC]` placeholder only),
  Underline, Superscript, Subscript and Comment (raw HTML source only).
  The command count is 70. Raw HTML remains supported in source mode and in
  HTML export.

### Fixed

- Cross-block selection now handles the platform clipboard events that
  `egui-winit` emits (`Event::Copy`, `Event::Cut`, `Event::Paste`) instead of
  synthetic `Ctrl+C/X/V` key events, so copying, cutting and pasting a
  multi-block selection works in the native window.
- `widget_ranges()` converts all block/cell byte ranges to character ranges in
  one linear pass instead of calling `char_index` per block (quadratic on 5 MB /
  31k-block documents). This was the root cause of the 4–6 s close delay when
  `editor::focus` ran on the first focused frame; close is now ~95–112 ms and the
  5 MB startup/memory/close performance gate passes.
- Enter on a list, task or blockquote line now continues the marker inside
  segmented documents through the shared external edit path instead of falling
  back to a plain newline.
- Restoring a saved version writes the current buffer as a snapshot first and
  aborts without changing the text when that snapshot cannot be recorded.
- Reloading a tab that conflicts with disk changes preserves the local edits in
  version history before replacing them, and refuses the reload if the snapshot
  fails.
- History snapshot failures after saving and recovery-backup failures are
  recorded and shown in the History & Recovery window instead of being silently
  discarded.

## [0.4.1] - 2026-12-26

### Added

- `docs/DOMAIN.md` domain-language and invariant reference (DDD-lite), wired
  into `docs/README.md` and both README files.
- Motion design tokens (`Motion::{fast, normal, slow}` in `sodamd_theme`) and
  `style::{blend, fade, fade_color, motion}` helpers; egui-driven
  hover/selected transitions on menus, tabs, tree/outline rows, palette rows,
  segmented buttons, icon buttons, window controls, the settings switch knob
  and code-copy feedback, with overlay fade-in using `motion.normal`.
- Per-process crash recovery snapshots (`recovery-<pid>-<ts>.snapshot`) with
  live-PID skipping so multiple windows never overwrite each other's backups.
- File-watcher wake callbacks and dirty-only scheduled repaints for idle
  autosave/backup timers.
- Bounded LRU eviction for the editor image texture cache (64 textures,
  128 MiB budget, 512 negative entries).
- `style::danger_button` styling for destructive delete confirmation actions.
- `Ctrl+Tab` / `Ctrl+Shift+Tab` tab cycling (`Command::NextTab` /
  `Command::PrevTab`), dropdown menu arrow-key navigation with `Enter`/`Space`
  activation (skipping disabled rows), and AccessKit `widget_info` metadata
  plus focus indicators across custom widgets (`MenuRow`, `toggle_switch`,
  `choice_button`, `document_tab` and close button, `tree_row`, `outline_row`,
  `palette_row`).
- Background worker threads (F16) keeping the UI thread responsive during
  folder-wide search (with cancellation and stale-generation dropping),
  unused-image asset scanning, PDF export/print rendering, and editor image
  decoding/downscaling, with paired EN/ZH status strings (`searching`,
  `exporting_pdf`, `scanning_assets`).
- Editor context menu (cut, copy, paste, select all, Insert and Format
  submenus, table row/column and alignment actions), a tab context menu
  (Close Others, Close Saved, Copy Path), and drag-to-reorder document tabs.
- A floating format strip above a non-empty selection (bold, italic,
  strikethrough, inline code, inline math, link), hidden while an IME
  composition is active.
- A `/` slash quick-insert popup at the start of a line for headings, lists,
  task lists, blockquotes, code blocks, math blocks, tables, horizontal rules
  and images; it stays inactive inside fenced code and YAML front matter.
- Code-block controls: a clickable language chip that rewrites the fence
  language and a hover-revealed Copy button; a table toolbar for adding and
  deleting rows and columns and setting column alignment.
- An interactive status bar: click the line-ending badge to switch LF/CRLF and
  the zoom badge to reset the zoom to 100%.
- Link tooltips showing the destination on hover, an outline that follows the
  viewport once the caret leaves it, and scrolling past the end of the page.
- GFM alert blockquotes (`> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`,
  `[!CAUTION]`) drawn as alert bands, and YAML front matter drawn as a
  metadata card with highlighted keys and values.
- Smart selection wrapping: typing `` ` ``, `*`, `~`, `$`, `"`, `[` or `(`
  around a non-empty selection wraps it, and pasting a web URL over a
  single-line selection turns it into a link.
- Native window behavior on Windows: resize borders, an Aero Snap caption and
  a DWM drop shadow for the borderless window, through a Win32 non-client
  subclass in `chrome.rs`.
- The Windows installer removes the legacy `ColaMD.exe`, its shortcuts and the
  `ColaMD.Markdown` file-association entries when upgrading.

### Changed

- Disabled unused default features of `pulldown-cmark` and `syntect`, dropping
  7 unused crates from `Cargo.lock` and removing `RUSTSEC-2024-0320`.
- Bumped `softprops/action-gh-release` from v2 to v3 in `release.yml`.
- Updated `docs/HANDOFF.md` to match the 581-test baseline, release binary
  size/checksum (`17,524,224 B`), and current `v0.4.0` tag status.
- Extracted 25 stateless egui widget helpers and 2 helper structs (`Chip`,
  `TextInputOptions`) from `crates/app/src/bin/sodamd/main.rs` into
  `crates/app/src/bin/sodamd/widgets.rs` (`main.rs`: 7,131 → 6,105 lines;
  no behavior change).
- Expanded embedded Noto Sans SC font subsets from GB2312 (6,763 hanzi,
  8,549 code points) to full GBK (`U+4E00–U+9FA5`, 20,902 hanzi, 22,874 code
  points including Hiragana/Katakana `U+3040–U+30FF` and `・`), eliminating
  missing-glyph boxes for non-GB2312 Simplified names and Traditional Chinese
  in both the editor and exported PDFs (`assets/fonts/gbk-subset.txt`,
  release binary `17,524,224 → 28,074,496 B`, `+10.06 MiB`).
- Switched `eframe` 0.29 from `glow` (OpenGL 2.0+ only) to `wgpu` with
  `dx12` enabled on Windows, so SodaMD runs on cloud desktops, VMs, RDP, and
  machines without OpenGL 2.0+ drivers (falling back to Windows WARP software
  rendering when needed) with `LowPower` default adapter preference
  (overridable via `WGPU_POWER_PREF`), and added a bilingual native error
  dialog (`rfd::MessageDialog`) if renderer initialization ever fails instead
  of silently exiting (`target/release/sodamd.exe`: `34,365,440 B`,
  `+6.00 MiB`; Inno Setup installer: `14,525,087 B`, `+1.39 MiB`).
- Blank lines holding the caret use a compact line height (`font_size × 1.25`)
  instead of the full body line height.
- The IME composition guard covers Microsoft Pinyin sequences (arrow-key
  candidate selection with Enter commit, Escape on an empty preedit, and
  continuous whole-sentence commits).
- Synchronized the documentation with the code as of `4067a4f`: the command
  palette size (75 commands), the CI line-coverage threshold (76%), the
  trilingual installer wizard, the 608-test baseline, and where undo/redo
  lives.

### Fixed

- **Segmented view and tables**: table-toolbar actions keep focus on the
  resulting cell; Select All targets one widget; task checkboxes toggle in
  table-bearing documents; `Jump::Line` onto a table row lands on its first
  cell; code-fence language rewrites adjust the caret; code-block control ids
  are scoped per tab/segment; edit-frame overlays no longer draw at stale byte
  offsets; cells report selection/caret rects, find highlights, focus dimming
  and typewriter scrolling; segmented documents get a document-level delta
  undo/redo stack shared by Ctrl+Z/Y and the Edit menu.
- **Outline and table model**: headings inside blockquotes and lists are
  collected (ATX) and container fences/HTML hide headings; list-item table
  headers keep their marker outside cells and deleting the first column keeps
  the marker and a valid one-column table; `tables()` rejects heading headers
  and light headers interrupting a paragraph and requires indented delimiting
  for list-item tables.
- **Tab/prompt state**: "Don't save" no longer clears dirty early (cancelled
  or failed delete/quit/reload flows keep edits protected); Close Others asks
  about every dirty tab; a window close request supersedes an open prompt;
  restoring recovery into an already-open tab resets editor state; new tabs
  receive the watcher wake callback; pending jumps are tab-scoped and failed
  folder-search opens do not hijack the active tab; switching language
  refreshes the untitled window title; source-mode round trips drop stale
  segmented pending selections; a failed conflict reload keeps the conflict
  pending and shows the error first.
- **Conflict and encoding**: the conflict dialog now requires an explicit
  Reload / Keep mine choice (Escape and the title-bar close button are
  ignored); saving in place into a legacy encoding that cannot represent every
  character is refused with a localized error (`encoding_unmappable`) instead
  of silently writing `&#NNNN;` references, and Save As converts that copy to
  UTF-8 so the characters survive.
- **File targets and history**: Save As targeting a path another tab already
  has open is refused with a localized error (`already_open`) instead of
  creating two tabs for one path; renaming a file or folder relocates the
  version history of open tabs to the new path (`VersionHistory::relocate`).
- **Segmented view rendering caches**: document shape (`tables`, segments and
  virtual items) is cached per tab revision; image positions and measured TeX
  formulas are cached per revision/font/theme for both whole pages and visible
  segments; find-match bands use a linear byte→char cursor and segment/cell
  lookups bisect or operate on the local slice; cell links reuse the cached
  document link list; all caches are cleared by `editor::clear_state`.
- **Audit fixes (batch 4, segmented view)**:
  - Tab in the last cell of a table no longer appends a row on a read-only
    page; find jumps in table-bearing documents keep the keyboard in the
    find field and mark the current match in its segment; entering or
    leaving the segmented view carries the caret and focus into the widget
    that takes over (a table document can be typed in right after opening,
    source mode keeps the caret) and no longer restores the stale
    pre-invalidate grid state.
- **Audit fixes (batches 1–3)**:
  - Deleting a folder asks about every unsaved tab under it, not just the
    first; restoring a recovery buffer whose file cannot be opened keeps the
    text as a new document instead of writing it into the active tab; a
    failing autosave reports once per edit instead of re-opening the error
    dialog every two seconds; the outline sidebar no longer swallows pending
    jumps from the find bar, folder search or undo/redo.
  - Print falls back to opening the PDF with the default viewer when the
    system has no `print` verb for PDFs (Edge and Chrome register none).
  - Inserting a row below a table header puts it under the delimiter row;
    toggling a list recognises any numbering, bullet character, task box or
    nesting and converts other list kinds in place; task status only flips a
    checkbox that opens a list item; heading commands rewrite setext headings
    cleanly; image targets are read after a nested alt closes.
  - The standalone HTML export sanitizer ends tags outside quoted attribute
    values and decodes character references before checking script schemes;
    `atomic_write` leaves a taken temp name alone and retries the next
    counter; outline titles keep a literal `<!--` inside code spans; the
    context menu's Table submenu uses the shared table check; the window
    title refreshes after a file rename.
- **Data safety**: UTF-16LE/BE save corruption (`encode_text`), delete
  confirmation ordering after unsaved-changes prompt, `Pending` tab keying by
  id, modal shortcut blocking, Windows `GetWindowLongW` return type, hardened
  `atomic_write`, `JumpTop`/`JumpBottom` inversion, `move_lines` trailing
  newline loss, tree-name path traversal rejection, folder rename/delete
  watcher disarming and prefix remapping, multi-conflict queueing, corrupt
  preferences clamping, empty interior table cells (`||`), `VirtualScroll`
  12-frame cap, CommonMark `closing_fence` matching, and saturating ordered
  list start rendering.
- **Security**: blocked UNC/network paths, symlinks, spoofed image magic bytes,
  oversized files/decompression bombs, and unsafe PDF link schemes; added CSP
  and XSS sanitization to standalone HTML document exports while keeping GFM
  fragment output unchanged; validated image import extension/size before read
  and rejected symlinked `.assets` directories.
- **Performance & memory**: iterative linear `outline::strip_links`, incremental
  `ByteCursor` and merged code-block spans in `decorations`, cached markdown
  links and layouter span reuse, closed-tab/epoch egui memory cleanup, cached
  Edit-menu undo/redo availability, linear HTML export text buffering and
  autolink skip, linear table cell `decode()`, and cached tab char counts and
  find matches.
- **UI & theme**: fixed `adjust_brightness` and `rgb()`/`#RRGGBBAA` theme
  parsing, shortcut sheet `"Export PDF"` row, high-DPI scrollable settings
  dialog, folder search unsearched empty state, command palette arrow-key
  scrolling, and menu label truncation before shortcuts.
- Ctrl+wheel zoom advances in discrete 10% steps read from the raw events,
  instead of dozens of fractional zoom calls per notch through egui's
  multi-frame wheel smoothing.
- Inline-code pills no longer overlap neighbouring pills or adjacent lines.
- Empty fenced code blocks and blocks with trailing blank lines stay one
  contiguous band; a code block inserted with an empty selection is isolated
  from neighbouring blocks by blank lines, and a code-block band no longer
  bleeds over the list item that follows it.
- Linux builds: `HitZone` and `hit_test_zone` in `chrome.rs` are gated with
  `#[cfg(any(windows, test))]`, so `Clippy (ubuntu-latest)` no longer fails
  on dead code under `-D warnings`.
- The quarantine rollback test asserts that nothing stays quarantined instead
  of requiring the best-effort directory cleanup to succeed; it failed
  intermittently on Windows.

## [0.4.0] - 2026-12-24

### Changed

- Rebranded the project from ColaMD to **SodaMD**: renamed workspace crates to
  `sodamd-{app,config,document,fs,markdown,theme}`, binary to `sodamd` /
  `SodaMD.exe`, default config directory to `%APPDATA%\sodamd` /
  `~/.config/sodamd` (`SODAMD_CONFIG_DIR`), asset quarantine folder to
  `.sodamd-trash`, recovery snapshot magic to `SDMDREC1`, Windows installer to
  `SodaMD-0.4.0-setup.exe`, and active documentation/workflows.
- Switched default Light/Dark brand accent tokens from cola-red to a fresh
  ice-blue palette (`#1E78D6` light / `#5BA4F5` dark) meeting WCAG AA
  contrast guards, and replaced the app icon, `.md` file association icon, and
  in-app `brand_mark` with an original SodaMD geometric `S` and bubbles mark.
- Redesigned the app chrome and Markdown typography: refined centralized design
  tokens, top menu bar, rounded pill tabs with short centered brand indicator,
  segmented `Files / Outline` sidebar toggle, empty-folder state, blended
  status bar, heading/paragraph/blockquote/code-block/table styling, and
  unified 1.5px linear in-app vector icons.
- The README is split into `README.md` (Simplified Chinese) and
  `README.en.md` (English), with clickable language links at the top of each
  file instead of an appended English section and default-language label.

### Added

- Unreferenced image cleanup moves orphaned attachments into
  `<document>.assets/.sodamd-trash/quarantine-…/` with rollback protection
  instead of deleting them directly, scanning workspace, document directory,
  and open tabs (including unsaved pathless buffers).

### Fixed

- Blurred table segments now restore image and math previews instead of
  keeping stale `TextEdit` source view when focus leaves the editor.
- New documents keep the tab strip and paper page in one column: tabs start at
  the page's left edge, and the page meets the strip flush with square top
  corners instead of leaving an offset rounded corner and grey gap.

## [0.3.1] - 2026-12-23

### Fixed

- The Windows installer now always shows the destination page, including on
  upgrades, so the installation folder can be chosen.
- The Windows installer follows the current Windows display language with
  English, Simplified Chinese and Traditional Chinese wizard text; the
  Markdown file-association task is localized as well.

## [0.3.0] - 2026-12-22

### Changed

- Documentation refresh: the README is now bilingual with Chinese as the
  default language, and the project, contributing, handoff, plan and font
  documents were reviewed and updated; the current test baseline is 452.
- The Markdown document icon is now a brand-red sheet with a folded corner,
  soft shadow and a bold white M↓ glyph that stays legible down to 16 px.
- The sidebar's Files/Outline switch is a full-width tab bar: larger labels,
  no gaps, and an underline spanning the active tab's half of the sidebar.
- Dropdown menus draw compact full-width rows with a marker gutter,
  right-aligned shortcuts and a scrolling body, so every entry lines up and
  long menus stay reachable.
- The default shell uses graphite-neutral surfaces, quieter tabs and controls,
  and updated radii and spacing.
- Markdown parsing and syntax highlighting are cached by document revision
  instead of being rerun for every frame and layouter invocation.
- The project's own license is MITNC-1.0 (`LicenseRef-MITNC-1.0`); earlier MIT
  grants and third-party dependency/font licenses are unchanged.
- The egui shell is now the product: the iced shell, the `colamd-editor` crate
  and the remaining `iced` dependency were removed, and the binary is
  `colamd` (`crates/app/src/bin/colamd/`).

### Added

- Stronger CI/CD: `--locked` CI with release-mode tests, rustdoc warnings,
  MSRV 1.98, unused-dependency and workflow linting, line coverage threshold
  (75%), daily RustSec / cargo-deny audits, Dependabot, and a gated release
  workflow that verifies tags and publishes `SHA256SUMS.txt`.
- Read-only mode: the page still allows selecting and copying text, but
  refuses edits, formatting commands and find-and-replace.
- New Tab (Ctrl+T) and New Window entries: a new tab in the current window, or
  a second editor window with its own state.
- Menus gained the remaining Typora-style entries: Save All, Reload from Disk,
  Open File Location, Delete Line, Jump to Top/Bottom, Task Status, inline math,
  superscript/subscript, and a Status Bar toggle in the View menu.
- Paragraph, Format and Edit menus follow Typora's grouping: heading level
  up/down, task lists, math blocks, horizontal rules, tables of contents,
  underlines, comments, and moving the caret's lines with Alt+Up/Down.
- The active document tab sits flush on the editor with an accent edge.
- Math rendering in the editor: inline `$…$`, single-line `$$…$$` and standalone
  multi-line display blocks are drawn over their hidden source with a TeX subset
  (Greek letters and common symbols, superscripts and subscripts, fractions,
  square roots, `\text`, matrices, `cases`, `aligned`/`gathered`/`split`,
  `\newcommand`/`\renewcommand`/`\def` macros, binomials, accents and font
  commands), and the caret's line shows the source again for editing.
  Inline and single-line display math also render inside table cells; display
  blocks with row breaks still lay out as one centered formula.
- Wrapped list, task and blockquote items keep a hanging indent aligned with the
  item text. Enter continues those blocks (including nested and ordered markers)
  and exits empty items, including ordered items after multi-line items or table
  rows; malformed or non-table pipe lines (headings, fences, lists, HTML-starting
  headers) are not mistaken for tables. Ctrl+Click opens links, including in table cells.
- Hanging-indent continuation rows wrap within the width left beside their
  indent, so narrow windows no longer clip their right edge.
- IME composition keeps Enter, Tab, Escape and arrow keys for candidate
  selection and commit before the editor, command palette or rename dialog
  handles them.
- The Edit menu offers Undo/Redo across whole documents and table cells. The
  command palette now lists 72 commands including heading levels 1–6 and
  paragraph/format/edit commands, Ctrl+Shift+M inserts a math block, zoom is
  remembered, and cutting can be undone.
- The Format menu and command palette can insert an image from disk as Markdown
  with a document-relative path.
- The HTML exporter autolinks GFM literals (`www.`, URLs, emails) and applies
  the tagfilter to inline HTML; GFM HTML conformance is 664/672 (98.81%).
  Image/link scanning now also handles angle-bracket destinations and soft breaks.
- Separate application and Markdown document icons, plus an optional per-user
  `.md` / `.markdown` association in the Windows installer.
- The markdown parser enables the GFM extensions (tables, strikethrough, task
  lists, GFM autolinks); tables are kept in the block model as canonical
  pipe-table markdown.

### Fixed

- Segmented editing relayouts with fresh spans after text changes, avoiding a
  crash when the stale spans no longer matched the edited text.
- Enter continuation and table detection distinguish inline HTML table headers
  (`<b>a</b> | b`) from HTML blocks, comments, declarations and raw-text blocks,
  and handle indented delimiters and tables inside list items.
- File watching reports external atomic replacements and deletions; atomic writes
  use unique temporary names, clean up failed writes, and case-only renames are
  allowed on case-insensitive filesystems.
- The outline handles multi-line setext headings, tables, HTML blocks, footnotes
  and quote/code boundaries correctly, and no longer mistakes ATX headings,
  fenced code, HTML blocks or mismatched table headers for table rows;
  preferences tolerate a UTF-8 BOM and empty environment directories; version
  history cleans up failed index writes.
- Test shells no longer load the real crash-recovery directory, keeping Enter/Tab
  regression tests independent of leftover recovery files.
- Inline end tags (emphasis, links, strikethrough) no longer end the block that
  contains them, which used to drop the rest of the paragraph.

## [0.2.0] - 2026-12-20

The first release of the pure-Rust rewrite (the previous 0.1.x releases were the
Electron implementation).

### Added

- Windows installer (`packaging/windows/ColaMD.iss`, Inno Setup 6) and a
  `Release` workflow that builds it: pushing a `v*` tag publishes a GitHub
  Release with the installer, a manual run uploads it as an artifact.
- GitHub Actions CI running the four quality gates (fmt, clippy, test, build)
  on Windows and Linux.
- `LICENSE`, `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`,
  `CHANGELOG.md`, and `.editorconfig` at the repository root.
- Table columns are laid out from real column geometry, so the column rules no
  longer depend on the gaps between glyph boxes.

### Changed

- Restructured the repository to an enterprise-style open-source layout: the
  Rust workspace now lives at the repository root (previously `colamd-rs/`),
  handoff documents moved to `docs/`, and contribution templates were added
  under `.github/`.
- The find bar uses the shared overlay header (title row with the accent tick
  and a close button).
