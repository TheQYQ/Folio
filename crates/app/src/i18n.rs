//! Bilingual (English / Simplified Chinese) strings for the app UI.
//!
//! Every user-visible literal lives here once, as a field of [`Strings`];
//! [`strings`] returns the table for a [`Lang`]. Labels that interpolate a
//! value (theme name, font size, line height, line count, …) are assembled by
//! the helper methods on [`Strings`], so each translation keeps control of its
//! own punctuation and word order.

/// UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// English (the default).
    #[default]
    En,
    /// Simplified Chinese.
    Zh,
}

impl Lang {
    /// The language's own name (`"English"` / `"中文"`), for a selector.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Zh => "中文",
        }
    }
}

/// All user-visible strings for one language.
pub struct Strings {
    /// The language this table belongs to; helper methods use it to pick
    /// punctuation and plural forms.
    pub lang: Lang,

    // ── Menu bar ──────────────────────────────────────────────────────
    pub menu_file: &'static str,
    pub menu_edit: &'static str,
    pub menu_view: &'static str,
    pub menu_help: &'static str,

    // ── File menu ─────────────────────────────────────────────────────
    pub item_new_file: &'static str,
    pub item_new_tab: &'static str,
    pub item_new_window: &'static str,
    pub item_open: &'static str,
    pub item_open_folder: &'static str,
    pub item_save: &'static str,
    pub item_save_as: &'static str,
    pub item_save_all: &'static str,
    pub item_reload: &'static str,
    pub item_open_location: &'static str,
    pub item_export_html: &'static str,
    pub item_export_pdf: &'static str,
    pub item_print: &'static str,
    pub item_compile_latex: &'static str,
    pub latex_filter: &'static str,
    pub print_failed: &'static str,
    /// Title of the native dialog shown when the graphics renderer fails to start.
    pub startup_error_title: &'static str,
    pub item_close_tab: &'static str,
    /// Close action label for the tab context menu.
    pub item_close_others: &'static str,
    /// Closes every tab without unsaved changes.
    pub item_close_saved: &'static str,
    /// Copies the active tab's file path to the clipboard.
    pub item_copy_path: &'static str,
    pub item_next_tab: &'static str,
    pub item_prev_tab: &'static str,

    // ── Edit menu ─────────────────────────────────────────────────────
    pub item_undo: &'static str,
    pub item_redo: &'static str,
    pub item_cut: &'static str,
    pub item_copy: &'static str,
    pub item_paste: &'static str,
    pub item_select_all: &'static str,
    pub item_delete_line: &'static str,
    pub item_jump_top: &'static str,
    pub item_jump_bottom: &'static str,
    pub item_find: &'static str,
    /// Placeholder of the find bar's query field.
    pub find_hint: &'static str,
    pub item_replace: &'static str,
    /// Placeholder of the find bar's replacement field.
    pub replace_hint: &'static str,
    /// Edit menu: search every file of the open folder.
    pub item_search_folder: &'static str,
    /// Empty state under the folder search field before anything is typed.
    pub folder_search_prompt: &'static str,
    /// Shown in the search window when nothing matched.
    pub no_results: &'static str,
    /// Shown in the search window while a background search is running.
    pub searching: &'static str,
    /// Button: replace the checked matches in the folder search preview.
    pub replace_selected: &'static str,
    /// Button: replace every match in the folder search preview.
    pub replace_all_matches: &'static str,
    /// Button: restore the files changed by the latest folder replacement.
    pub replace_undo: &'static str,
    /// Segmented choice: read-only match preview.
    pub replace_mode_preview: &'static str,
    /// Segmented choice: preview with replacement text and checkboxes.
    pub replace_mode_replace: &'static str,
    /// Shown while one file's preview is being scanned.
    pub replace_preview_loading: &'static str,
    /// Shown in the search window while a replacement is running.
    pub replacing: &'static str,
    /// Shown in the search window while backups are being restored.
    pub undoing: &'static str,
    /// Caption documenting folder-search matching and replacement semantics.
    pub replace_semantics: &'static str,
    /// Option label: treat the query as a regular expression.
    pub replace_opt_regex: &'static str,
    /// Option label: match case-sensitively.
    pub replace_opt_match_case: &'static str,
    /// Option label: require Unicode word boundaries around matches.
    pub replace_opt_whole_word: &'static str,
    /// Option label: map the matched text's case style onto the replacement.
    pub replace_opt_preserve_case: &'static str,
    /// Option label: normalize query, match view and output to NFC.
    pub replace_opt_nfc: &'static str,
    /// Accessible verb for selecting a file or match row.
    pub replace_select: &'static str,
    /// Shown when Replace is pressed with no match checked.
    pub replace_nothing_selected: &'static str,
    /// Skipped file: an open tab holds unsaved changes for it.
    pub replace_skip_unsaved: &'static str,
    /// Skipped file: it changed on disk after the preview was scanned.
    pub replace_skip_conflict: &'static str,
    /// Undo skipped file: it changed on disk after the replacement.
    pub replace_undo_skipped: &'static str,
    /// Skipped file: the replacement cannot be encoded in its encoding.
    pub replace_skip_unencodable: &'static str,
    /// Skipped file: the original bytes do not round-trip through its encoding.
    pub replace_skip_encoding: &'static str,
    /// Failure label: the backup file could not be written.
    pub replace_failed_backup: &'static str,
    /// Failure label: a file could not be read, written or removed.
    pub replace_failed_io: &'static str,
    /// Failure label: the selected match indices are stale.
    pub replace_failed_selection: &'static str,
    /// Status-bar text while a PDF is being rendered on a background thread.
    pub exporting_pdf: &'static str,
    /// Status-bar text while HTML export runs on a background thread.
    pub exporting_html: &'static str,
    /// Status-bar text while unused image attachments are being scanned.
    pub scanning_assets: &'static str,

    // ── Paragraph and Format menus ────────────────────────────────────
    pub menu_paragraph: &'static str,
    pub menu_format: &'static str,
    /// Submenu title for inserting Markdown blocks from the editor context menu.
    pub menu_insert: &'static str,
    /// Header label of the `/` slash quick-insert popup.
    pub slash_insert_title: &'static str,
    pub item_heading: &'static str,
    pub item_paragraph: &'static str,
    pub item_heading_up: &'static str,
    pub item_heading_down: &'static str,
    pub item_bullet_list: &'static str,
    pub item_ordered_list: &'static str,
    pub item_task_list: &'static str,
    pub item_task_status: &'static str,
    pub item_block_quote: &'static str,
    /// Action button revealed on code blocks to copy the block body.
    pub copy_code: &'static str,
    /// Temporary confirmation label shown after copying a code block.
    pub copied_code: &'static str,
    /// Label for fenced code blocks without a language tag.
    pub code_language_plain: &'static str,
    /// Tooltip for the clickable code-block language chip.
    pub code_language_hint: &'static str,
    pub item_code_block: &'static str,
    pub item_math_block: &'static str,
    pub item_horizontal_rule: &'static str,
    pub item_table: &'static str,
    pub item_table_row: &'static str,
    pub item_table_column: &'static str,
    pub item_table_row_delete: &'static str,
    pub item_table_column_delete: &'static str,
    pub item_align_left: &'static str,
    pub item_align_center: &'static str,
    pub item_align_right: &'static str,
    pub item_indent: &'static str,
    pub item_outdent: &'static str,
    pub item_bold: &'static str,
    pub item_italic: &'static str,
    pub item_strikethrough: &'static str,
    pub item_inline_code: &'static str,
    pub item_inline_math: &'static str,
    pub item_move_line_up: &'static str,
    pub item_move_line_down: &'static str,
    pub item_line_ending: &'static str,
    pub item_link: &'static str,
    /// Format menu entry and palette label for inserting an image file.
    pub item_image: &'static str,
    /// File-dialog filter name for image files.
    pub image_filter: &'static str,
    /// Shown instead of inserting an image into an unsaved document.
    pub image_requires_save: &'static str,
    /// Shown when the clipboard image cannot be read as RGBA pixels.
    pub image_read_failed: &'static str,
    /// File menu entry and palette label for moving unused local images aside.
    pub item_cleanup_assets: &'static str,
    pub asset_cleanup_title: &'static str,
    /// Shown when scanning finds no unreferenced image.
    pub asset_cleanup_none: &'static str,
    /// Explains where quarantined images go and how to recover them.
    pub asset_cleanup_hint: &'static str,
    /// Confirm button of the unused-image cleanup dialog.
    pub asset_cleanup_confirm: &'static str,

    // ── View menu ─────────────────────────────────────────────────────
    pub item_toggle_sidebar: &'static str,
    /// Settings: keep the outline and file tree visible.
    pub show_sidebar: &'static str,
    pub item_source_mode: &'static str,
    pub item_focus_mode: &'static str,
    pub item_typewriter_mode: &'static str,
    pub item_readonly_mode: &'static str,
    pub item_status_bar: &'static str,
    /// View menu entry and palette title of the command palette.
    pub command_palette: &'static str,
    /// Placeholder of the palette's query field.
    pub palette_hint: &'static str,
    /// Shown in the command palette when the query matches nothing.
    pub palette_empty: &'static str,
    /// Verb beside the arrow-key hint in the command palette footer.
    pub palette_select: &'static str,
    /// Verb beside the Enter hint in the command palette footer.
    pub palette_run: &'static str,
    /// Shown while files are dragged over the window.
    pub drop_hint: &'static str,
    pub item_zoom_in: &'static str,
    pub item_zoom_out: &'static str,
    pub item_zoom_reset: &'static str,
    pub item_fullscreen: &'static str,
    pub history_recovery: &'static str,
    pub saved_versions: &'static str,
    pub recovery_status: &'static str,
    pub autosave_on: &'static str,
    pub autosave_off: &'static str,
    pub backup_idle: &'static str,
    pub backup_ok: &'static str,
    pub backup_failed: &'static str,
    pub history_error: &'static str,
    pub history_record_failed: &'static str,
    pub no_history: &'static str,
    pub restore: &'static str,
    pub item_new_folder: &'static str,
    pub item_rename: &'static str,
    pub item_delete: &'static str,
    pub item_reveal: &'static str,
    pub delete_body: &'static str,
    pub confirm_delete: &'static str,
    pub recent_files: &'static str,
    pub clear_recent: &'static str,

    // ── Help menu ─────────────────────────────────────────────────────
    pub item_about: &'static str,
    pub item_shortcuts: &'static str,

    // ── Sidebar ──────────────────────────────────────────────────────
    pub outline: &'static str,
    /// Shown in the sidebar's Files tab while no folder is open.
    pub no_folder_open: &'static str,
    /// Shown in the sidebar's Outline tab for a document without headings.
    pub outline_empty: &'static str,
    pub open_file: &'static str,
    pub new_file: &'static str,

    // ── Search bar / command palette ──────────────────────────────────
    pub search_placeholder: &'static str,
    pub replace: &'static str,
    pub replace_all: &'static str,

    // ── Settings panel ───────────────────────────────────────────────
    pub settings: &'static str,
    pub font_size: &'static str,
    pub line_height: &'static str,
    pub page_width: &'static str,
    pub autosave: &'static str,
    pub theme: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
    pub app_icon: &'static str,
    pub icon_obsidian: &'static str,
    pub icon_paper: &'static str,
    pub icon_forest: &'static str,
    pub icon_crimson: &'static str,
    pub icon_espresso: &'static str,
    pub icon_indigo: &'static str,
    pub icon_teal: &'static str,
    pub icon_linen: &'static str,
    pub language: &'static str,

    // ── LaTeX / TeX Live ──────────────────────────────────────────────
    pub latex_section: &'static str,
    pub latex_enable: &'static str,
    pub latex_bin_dir: &'static str,
    pub latex_bin_hint: &'static str,
    pub latex_browse: &'static str,
    pub latex_preamble: &'static str,
    pub latex_preamble_hint: &'static str,
    pub latex_document_engine: &'static str,
    pub latex_engine_auto: &'static str,
    pub latex_engine_pdflatex: &'static str,
    pub latex_engine_xelatex: &'static str,
    pub latex_engine_lualatex: &'static str,
    pub latex_status: &'static str,
    pub latex_status_ready: &'static str,
    pub latex_status_formula_only: &'static str,
    pub latex_status_document_only: &'static str,
    pub latex_not_detected: &'static str,
    pub latex_status_missing: &'static str,
    pub latex_compile_title: &'static str,
    pub latex_compiling: &'static str,
    pub latex_compile_succeeded: &'static str,
    pub latex_compile_failed: &'static str,
    pub latex_compiled_and_opened: &'static str,
    pub latex_open_failed: &'static str,
    pub latex_recompile: &'static str,
    pub latex_open_pdf: &'static str,
    pub latex_open_log: &'static str,
    pub latex_diagnostics: &'static str,
    pub latex_no_diagnostics: &'static str,
    pub latex_requires_file: &'static str,
    pub latex_missing_engine: &'static str,
    pub latex_log_tail: &'static str,

    // ── About dialog / general ────────────────────────────────────────
    pub about_title: &'static str,
    pub about_subtitle: &'static str,
    pub about_tagline: &'static str,
    /// Title of the dialog for a failed file operation.
    pub error_title: &'static str,
    /// Title of the window that offers unsaved buffers found after a crash.
    pub recovery_title: &'static str,
    pub recovery_body: &'static str,
    /// Shown when the crash-recovery snapshot exists but cannot be read.
    pub recovery_unreadable: &'static str,
    pub discard: &'static str,
    /// Shown instead of an OS message when a file is not text.
    pub not_text: &'static str,
    /// Shown when the file's encoding cannot represent the edited text.
    pub encoding_unmappable: &'static str,
    /// Shown when Save As targets a file another tab already has open.
    pub already_open: &'static str,
    pub close: &'static str,
    pub save: &'static str,
    pub dont_save: &'static str,
    pub cancel: &'static str,
    /// The default button of a small dialog.
    pub confirm: &'static str,
    pub unsaved_title: &'static str,
    pub unsaved_body: &'static str,
    pub conflict_title: &'static str,
    pub conflict_body: &'static str,
    pub reload: &'static str,
    pub keep_mine: &'static str,
    pub untitled: &'static str,

    // ── Status bar ───────────────────────────────────────────────────
    /// Noun after the line count (`"12 lines"`); see [`Strings::lines`].
    pub line_count_suffix: &'static str,
    pub word_count_suffix: &'static str,
    /// `1234 characters` / `1234 字符`.
    pub character_count_suffix: &'static str,
    /// `1100 without spaces` / `1100 不含空格`.
    pub no_space_count_suffix: &'static str,
    /// Tooltip for the clickable line-ending badge in the status bar.
    pub status_toggle_eol_hint: &'static str,
    /// Tooltip for the clickable zoom percentage badge in the status bar.
    pub status_reset_zoom_hint: &'static str,
    /// Accessible name of the find bar's previous-match button.
    pub prev_match: &'static str,
    /// Accessible name of the find bar's next-match button.
    pub next_match: &'static str,
    /// Appended to an open tab's name while it has unsaved edits.
    pub tab_unsaved: &'static str,
    /// Accessible names of the frameless window's caption buttons.
    pub window_minimize: &'static str,
    pub window_maximize: &'static str,
    pub window_restore: &'static str,
    pub window_close: &'static str,
    /// Keyboard help: how to move from the editor into the surrounding chrome.
    pub shortcut_leave_editor: &'static str,

    // ── Editor empty state ────────────────────────────────────────────
    pub empty_state_title: &'static str,
}

impl Strings {
    /// Paragraph menu and command palette: `Heading 1` / `标题 1`.
    pub fn heading(&self, level: u8) -> String {
        format!("{} {level}", self.item_heading)
    }

    /// Status-bar line count: `1 line`, `12 lines` / `12 行`.
    pub fn lines(&self, n: usize) -> String {
        match self.lang {
            Lang::En if n == 1 => "1 line".to_string(),
            Lang::En => format!("{n} {}", self.line_count_suffix),
            Lang::Zh => format!("{n} {}", self.line_count_suffix),
        }
    }

    /// Folder-search result count: `1 match`, `3 matches` / `3 处匹配`.
    pub fn match_count(&self, n: usize) -> String {
        match self.lang {
            Lang::En if n == 1 => "1 match".to_string(),
            Lang::En => format!("{n} matches"),
            Lang::Zh => format!("{n} 处匹配"),
        }
    }

    /// Folder-search header: `1 of 3 matches selected` / `已选 1 / 3 处匹配`.
    pub fn replace_selected_count(&self, selected: usize, total: usize) -> String {
        match self.lang {
            Lang::En => format!("{selected} of {total} matches selected"),
            Lang::Zh => format!("已选 {selected} / {total} 处匹配"),
        }
    }

    /// Folder-search truncation notice.
    pub fn replace_truncated(&self, limit: usize) -> String {
        match self.lang {
            Lang::En => {
                format!(
                    "Only the first {limit} matches are listed and Replace All acts on listed matches; narrow the query to see the rest."
                )
            }
            Lang::Zh => {
                format!(
                    "仅列出前 {limit} 处匹配，“全部替换”只作用于已列出的结果；请缩小搜索范围以查看其余结果。"
                )
            }
        }
    }

    /// Folder replacement finished without skipped or failed files.
    pub fn replace_done(&self, files: usize, hits: usize) -> String {
        match self.lang {
            Lang::En => {
                let file_word = if files == 1 { "file" } else { "files" };
                let hit_word = if hits == 1 { "match" } else { "matches" };
                format!("Replaced {hits} {hit_word} in {files} {file_word}.")
            }
            Lang::Zh => format!("已在 {files} 个文件中替换 {hits} 处匹配。"),
        }
    }

    /// Folder replacement finished with skipped or failed files.
    pub fn replace_partial(
        &self,
        files: usize,
        hits: usize,
        skipped: usize,
        failed: usize,
    ) -> String {
        match self.lang {
            Lang::En => {
                let file_word = if files == 1 { "file" } else { "files" };
                let hit_word = if hits == 1 { "match" } else { "matches" };
                format!(
                    "Replaced {hits} {hit_word} in {files} {file_word}; skipped {skipped}, failed {failed}."
                )
            }
            Lang::Zh => {
                format!(
                    "已替换 {hits} 处匹配（{files} 个文件）；跳过 {skipped} 个文件，失败 {failed} 个文件。"
                )
            }
        }
    }

    /// Undo finished: restored, skipped and failed file counts.
    pub fn replace_undo_done(&self, restored: usize, skipped: usize, failed: usize) -> String {
        match self.lang {
            Lang::En => {
                let file_word = if restored == 1 { "file" } else { "files" };
                format!("Restored {restored} {file_word}; skipped {skipped}, failed {failed}.")
            }
            Lang::Zh => {
                format!("已从备份恢复 {restored} 个文件；跳过 {skipped} 个，失败 {failed} 个。")
            }
        }
    }

    /// Undo button label showing how many replacement operations remain.
    pub fn replace_undo_count(&self, remaining: usize) -> String {
        match self.lang {
            Lang::En => format!("Undo Last Replace ({remaining})"),
            Lang::Zh => format!("撤销上次替换（{remaining} 步）"),
        }
    }

    /// Live feedback: replacement operations still available to undo.
    pub fn replace_undo_steps_left(&self, remaining: usize) -> String {
        match self.lang {
            Lang::En => {
                let step_word = if remaining == 1 { "step" } else { "steps" };
                format!("{remaining} undo {step_word} left.")
            }
            Lang::Zh => format!("还可撤销 {remaining} 步。"),
        }
    }

    /// Regex compilation error shown live in the replacement panel.
    pub fn replace_pattern_error(&self, detail: &str) -> String {
        match self.lang {
            Lang::En => format!("Regex error: {detail}"),
            Lang::Zh => format!("正则表达式错误：{detail}"),
        }
    }

    /// Where replacement backups are kept.
    pub fn replace_backup_hint(&self, dir: &str) -> String {
        match self.lang {
            Lang::En => format!("Backups are kept in {dir}"),
            Lang::Zh => format!("备份保留在 {dir}"),
        }
    }

    /// Extra problem rows hidden after the visible limit.
    pub fn replace_more(&self, n: usize) -> String {
        match self.lang {
            Lang::En => format!("+ {n} more"),
            Lang::Zh => format!("另有 {n} 项"),
        }
    }

    /// Status bar: `1 word` / `12 words` / `12 词`.
    pub fn words(&self, n: usize) -> String {
        match self.lang {
            Lang::En if n == 1 => "1 word".to_string(),
            Lang::En => format!("{n} {}", self.word_count_suffix),
            Lang::Zh => format!("{n} {}", self.word_count_suffix),
        }
    }

    /// Status bar details: `1 character` / `12 characters` / `12 字符`.
    pub fn characters(&self, n: usize) -> String {
        match self.lang {
            Lang::En if n == 1 => "1 character".to_string(),
            Lang::En => format!("{n} {}", self.character_count_suffix),
            Lang::Zh => format!("{n} {}", self.character_count_suffix),
        }
    }

    /// Status bar details: `12 without spaces` / `12 不含空格`.
    pub fn characters_no_spaces(&self, n: usize) -> String {
        format!("{n} {}", self.no_space_count_suffix)
    }

    /// Status bar after a self-contained HTML export.
    pub fn html_exported(&self, embedded: usize) -> String {
        match (self.lang, embedded) {
            (Lang::En, 0) => "HTML exported".to_string(),
            (Lang::En, 1) => "HTML: 1 image embedded".to_string(),
            (Lang::En, n) => format!("HTML: {n} images embedded"),
            (Lang::Zh, 0) => "HTML 已导出".to_string(),
            (Lang::Zh, n) => format!("HTML：已内嵌 {n} 张图片"),
        }
    }

    /// Message shown in a native dialog if the graphics backend cannot start.
    pub fn startup_error_body(&self, error: &str) -> String {
        match self.lang {
            Lang::En => format!("Unable to initialize the graphics renderer.\n\nDetails: {error}"),
            Lang::Zh => format!("无法初始化图形渲染器。\n\n错误详情：{error}"),
        }
    }

    /// Explains which local image references could not be embedded after an
    /// HTML export succeeded with warnings.
    pub fn html_missing_images(&self, missing: &[String]) -> String {
        match self.lang {
            Lang::En => format!(
                "{} local image(s) could not be embedded: {}",
                missing.len(),
                missing.join(", ")
            ),
            Lang::Zh => format!(
                "有 {} 张本地图片无法内嵌：{}",
                missing.len(),
                missing.join("、")
            ),
        }
    }

    /// One-line TeX Live availability summary for the settings panel.
    pub fn latex_status_line(
        &self,
        formula_ready: bool,
        document_ready: bool,
        missing: &[&str],
    ) -> String {
        if formula_ready && document_ready {
            self.latex_status_ready.to_owned()
        } else if formula_ready {
            self.latex_status_formula_only.to_owned()
        } else if document_ready {
            self.latex_status_document_only.to_owned()
        } else if missing.is_empty() {
            self.latex_not_detected.to_owned()
        } else {
            let separator = match self.lang {
                Lang::En => ", ",
                Lang::Zh => "、",
            };
            format!("{}: {}", self.latex_status_missing, missing.join(separator))
        }
    }

    /// Count of formulas that fell back to source during export.
    pub fn math_fallbacks(&self, count: usize) -> String {
        match self.lang {
            Lang::En => format!("{count} formula(s) could not be rendered with TeX Live."),
            Lang::Zh => format!("有 {count} 个公式未能用 TeX Live 渲染。"),
        }
    }

    /// Explains PDF export warnings while keeping the exported file.
    pub fn pdf_export_warnings(
        &self,
        missing: &[String],
        raw_html: bool,
        footnotes: bool,
        save_warnings: &[String],
        math_fallbacks: usize,
    ) -> Option<String> {
        let mut parts = Vec::new();
        if math_fallbacks > 0 {
            parts.push(self.math_fallbacks(math_fallbacks));
        }
        if !missing.is_empty() {
            parts.push(match self.lang {
                Lang::En => format!(
                    "{} image(s) could not be embedded: {}",
                    missing.len(),
                    missing.join(", ")
                ),
                Lang::Zh => format!(
                    "有 {} 张图片无法内嵌：{}",
                    missing.len(),
                    missing.join("、")
                ),
            });
        }
        if raw_html {
            parts.push(match self.lang {
                Lang::En => "Raw HTML was omitted from the PDF.".to_string(),
                Lang::Zh => "PDF 已忽略原始 HTML。".to_string(),
            });
        }
        if footnotes {
            parts.push(match self.lang {
                Lang::En => "Footnotes are not rendered as footnotes in the PDF.".to_string(),
                Lang::Zh => "PDF 未按脚注格式渲染脚注。".to_string(),
            });
        }
        if !save_warnings.is_empty() {
            parts.push(match self.lang {
                Lang::En => format!("PDF writer warnings: {}", save_warnings.join("; ")),
                Lang::Zh => format!("PDF 写入器警告：{}", save_warnings.join("；")),
            });
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    /// Preview body for the unused-image cleanup dialog.
    pub fn asset_cleanup_body(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::En, 1) => "1 image in this document's asset folder is not referenced by the scanned workspace documents. It will be moved, not deleted:".to_string(),
            (Lang::En, n) => format!(
                "{n} images in this document's asset folder are not referenced by the scanned workspace documents. They will be moved, not deleted:"
            ),
            (Lang::Zh, n) => format!(
                "当前文档素材目录中有 {n} 张图片未被已扫描的工作区文档引用。它们将移到隔离目录，不会直接删除："
            ),
        }
    }

    /// Status bar after unused images were moved into the quarantine folder.
    pub fn assets_quarantined(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::En, 1) => "Moved 1 unused image to .folio-trash".to_string(),
            (Lang::En, n) => format!("Moved {n} unused images to .folio-trash"),
            (Lang::Zh, n) => format!("已将 {n} 张未引用图片移到 .folio-trash"),
        }
    }
}

/// English strings.
pub static EN: Strings = Strings {
    lang: Lang::En,

    menu_file: "File",
    menu_edit: "Edit",
    menu_view: "View",
    menu_help: "Help",

    item_new_file: "New File",
    item_new_tab: "New Tab",
    item_new_window: "New Window",
    item_open: "Open...",
    item_open_folder: "Open Folder...",
    item_save: "Save",
    item_save_as: "Save As...",
    item_save_all: "Save All",
    item_reload: "Reload from Disk",
    item_open_location: "Open File Location",
    item_export_html: "Export HTML...",
    item_export_pdf: "Export PDF...",
    item_print: "Print...",
    item_compile_latex: "Compile LaTeX Document",
    latex_filter: "LaTeX",
    print_failed: "The system could not send this PDF to a printer. Export the PDF and print it from a PDF reader.",
    startup_error_title: "Folio failed to start",
    item_close_tab: "Close Tab",
    item_close_others: "Close Others",
    item_close_saved: "Close Saved",
    item_copy_path: "Copy Path",
    item_next_tab: "Next Tab",
    item_prev_tab: "Previous Tab",

    item_undo: "Undo",
    item_redo: "Redo",
    item_cut: "Cut",
    item_copy: "Copy",
    item_paste: "Paste",
    item_select_all: "Select All",
    item_delete_line: "Delete Line",
    item_jump_top: "Jump to Top",
    item_jump_bottom: "Jump to Bottom",
    item_find: "Find",
    find_hint: "Find…",
    item_replace: "Replace",
    replace_hint: "Replace with…",
    item_search_folder: "Search in Folder",
    folder_search_prompt: "Search every text file in this folder.",
    no_results: "No results",
    searching: "Searching...",
    replace_selected: "Replace Selected",
    replace_all_matches: "Replace All",
    replace_undo: "Undo Last Replace",
    replace_mode_preview: "Preview",
    replace_mode_replace: "Replace",
    replace_preview_loading: "Loading preview…",
    replacing: "Replacing...",
    undoing: "Restoring backups...",
    replace_semantics: "Literal match ignores case (Unicode lowercase). Enable Regex for regex-lite syntax: $1, ${name} and $$ expansion are supported; lookaround, backreferences, \\p{...} and Unicode \\w are not. Regex matches may span lines; empty matches are ignored. Whole word is Unicode-aware. Preserve case maps ALL CAPS, all lower and Title Case from the matched text. NFC normalization matches canonically equivalent forms and writes NFC; off keeps original bytes. Encoding, BOM and line endings are preserved. Both Replace buttons act on the listed results; undo history is kept per folder, survives restarts and skips conflicting files.",
    replace_opt_regex: "Regex",
    replace_opt_match_case: "Match case",
    replace_opt_whole_word: "Whole word",
    replace_opt_preserve_case: "Preserve case",
    replace_opt_nfc: "NFC normalize",
    replace_select: "Select",
    replace_nothing_selected: "Check at least one match to replace.",
    replace_skip_unsaved: "skipped: the open tab has unsaved changes",
    replace_skip_conflict: "skipped: file changed on disk since the search",
    replace_undo_skipped: "not restored: file changed on disk after the replacement",
    replace_skip_unencodable: "skipped: replacement cannot be encoded in this file's encoding",
    replace_skip_encoding: "skipped: file encoding does not round-trip safely",
    replace_failed_backup: "backup failed",
    replace_failed_io: "file operation failed",
    replace_failed_selection: "match selection is out of date",
    exporting_pdf: "Exporting PDF...",
    exporting_html: "Exporting HTML...",
    scanning_assets: "Scanning unused images...",

    menu_paragraph: "Paragraph",
    menu_format: "Format",
    menu_insert: "Insert",
    slash_insert_title: "Insert block",
    item_heading: "Heading",
    item_paragraph: "Paragraph",
    item_heading_up: "Increase Heading Level",
    item_heading_down: "Decrease Heading Level",
    item_bullet_list: "Bullet List",
    item_ordered_list: "Ordered List",
    item_task_list: "Task List",
    item_task_status: "Task Status",
    item_block_quote: "Block Quote",
    copy_code: "Copy",
    copied_code: "Copied",
    code_language_plain: "Plain Text",
    code_language_hint: "Click to change language",
    item_code_block: "Code Block",
    item_math_block: "Math Block",
    item_horizontal_rule: "Horizontal Rule",
    item_table: "Table",
    item_table_row: "Insert Row",
    item_table_column: "Insert Column",
    item_table_row_delete: "Delete Row",
    item_table_column_delete: "Delete Column",
    item_align_left: "Align Left",
    item_align_center: "Align Center",
    item_align_right: "Align Right",
    item_indent: "Indent",
    item_outdent: "Outdent",
    item_bold: "Bold",
    item_italic: "Italic",
    item_strikethrough: "Strikethrough",
    item_inline_code: "Inline Code",
    item_inline_math: "Inline Math",
    item_move_line_up: "Move Line Up",
    item_move_line_down: "Move Line Down",
    item_line_ending: "Line Endings",
    item_link: "Link",
    item_image: "Image...",
    image_filter: "Images",
    image_requires_save: "Save the document before inserting images.",
    image_read_failed: "The clipboard image could not be read.",
    item_cleanup_assets: "Clean Up Unused Images",
    asset_cleanup_title: "Clean Up Unused Images",
    asset_cleanup_none: "No unused images found.",
    asset_cleanup_hint: "They are moved to the .folio-trash folder inside the asset folder and can be restored manually. No files are deleted.",
    asset_cleanup_confirm: "Move to Trash",

    item_toggle_sidebar: "Toggle Sidebar",
    show_sidebar: "Show sidebar",
    item_source_mode: "Source Mode",
    item_focus_mode: "Focus Mode",
    item_typewriter_mode: "Typewriter Mode",
    item_readonly_mode: "Read-only Mode",
    item_status_bar: "Status Bar",
    command_palette: "Command Palette",
    palette_hint: "Type a command…",
    palette_empty: "No matching commands",
    palette_select: "Select",
    palette_run: "Run",
    drop_hint: "Drop to open files or insert images",
    item_zoom_in: "Zoom In",
    item_zoom_out: "Zoom Out",
    item_zoom_reset: "Reset Zoom",
    item_fullscreen: "Fullscreen",
    history_recovery: "History & Recovery",
    saved_versions: "Saved Versions",
    recovery_status: "Recovery & Autosave",
    autosave_on: "Autosave is on",
    autosave_off: "Autosave is off",
    backup_idle: "Unsaved changes are backed up every 5 seconds.",
    backup_ok: "The latest recovery backup was written.",
    backup_failed: "The latest recovery backup failed",
    history_error: "The latest history snapshot failed",
    history_record_failed: "Could not record a history snapshot; the document was left unchanged.",
    no_history: "No versions yet. Saving the file records one.",
    restore: "Restore",
    item_new_folder: "New Folder",
    item_rename: "Rename",
    item_delete: "Delete",
    item_reveal: "Reveal in Explorer",
    delete_body: "This cannot be undone.",
    confirm_delete: "Delete",
    recent_files: "RECENT FILES",
    clear_recent: "Clear Recent Files",

    item_about: "About Folio",
    item_shortcuts: "Keyboard Shortcuts",

    outline: "Outline",
    no_folder_open: "No folder open",
    outline_empty: "No headings yet",
    open_file: "Open File...",
    new_file: "New File",

    search_placeholder: "Search...",
    replace: "Replace",
    replace_all: "Replace All",

    settings: "Settings",
    font_size: "Font size",
    line_height: "Line height",
    page_width: "Page width",
    autosave: "Autosave",
    theme: "Theme",
    light: "Light",
    dark: "Dark",
    app_icon: "App icon",
    icon_obsidian: "Obsidian",
    icon_paper: "Paper & Ink",
    icon_forest: "Forest",
    icon_crimson: "Crimson",
    icon_espresso: "Espresso",
    icon_indigo: "Indigo",
    icon_teal: "Deep Teal",
    icon_linen: "Warm Linen",
    language: "Language",

    latex_section: "LaTeX / TeX Live",
    latex_enable: "Use TeX Live for formulas",
    latex_bin_dir: "TeX Live bin directory",
    latex_bin_hint: "Auto-detect (PATH or leave empty)",
    latex_browse: "Browse...",
    latex_preamble: "Formula preamble",
    latex_preamble_hint: r"\usepackage{amsmath,amssymb,mathtools,bm,xcolor}",
    latex_document_engine: "Document engine",
    latex_engine_auto: "Auto",
    latex_engine_pdflatex: "pdfLaTeX",
    latex_engine_xelatex: "XeLaTeX",
    latex_engine_lualatex: "LuaLaTeX",
    latex_status: "Status",
    latex_status_ready: "TeX Live: formulas and documents ready",
    latex_status_formula_only: "TeX Live: formulas ready; document engines missing",
    latex_status_document_only: "TeX Live: document engines ready; formula tools missing",
    latex_not_detected: "TeX Live not detected; using the built-in formula subset",
    latex_status_missing: "TeX Live tools missing",
    latex_compile_title: "LaTeX Compilation",
    latex_compiling: "Compiling LaTeX...",
    latex_compile_succeeded: "Compilation succeeded",
    latex_compile_failed: "Compilation failed",
    latex_compiled_and_opened: "LaTeX PDF compiled and opened",
    latex_open_failed: "Could not open the generated PDF in the system viewer.",
    latex_recompile: "Recompile",
    latex_open_pdf: "Open PDF",
    latex_open_log: "Open Log",
    latex_diagnostics: "Diagnostics",
    latex_no_diagnostics: "No diagnostics reported.",
    latex_requires_file: "Open a saved .tex file to compile.",
    latex_missing_engine: "No TeX Live PDF engine was found. Set the TeX Live bin directory in Settings.",
    latex_log_tail: "Log",

    about_title: "Folio",
    about_subtitle: "Pure Rust, no Electron",
    about_tagline: "A calm, focused Markdown editor.",
    error_title: "Error",
    recovery_title: "Recover Unsaved Work",
    recovery_body: "These buffers were open when Folio ended unexpectedly:",
    recovery_unreadable: "The crash-recovery snapshot could not be read. Folio has left it untouched and will not overwrite it. Back it up or move it before restarting Folio to resume crash recovery.",
    discard: "Discard",
    not_text: "Not a text file",
    encoding_unmappable: "This text contains characters the file's encoding cannot represent. Use Save As to save it as UTF-8.",
    already_open: "That file is already open in another tab.",
    close: "Close",
    save: "Save",
    dont_save: "Don't Save",
    cancel: "Cancel",
    confirm: "OK",
    unsaved_title: "Unsaved changes",
    unsaved_body: "Do you want to save the changes before closing?",
    conflict_title: "File changed on disk",
    conflict_body: "Reload the file and lose your changes, or keep your version?",
    reload: "Reload",
    keep_mine: "Keep my version",
    untitled: "Untitled",

    line_count_suffix: "lines",
    word_count_suffix: "words",
    character_count_suffix: "characters",
    no_space_count_suffix: "without spaces",
    status_toggle_eol_hint: "Click to switch line ending (LF / CRLF)",
    status_reset_zoom_hint: "Click to reset zoom (Ctrl+0)",
    prev_match: "Previous match",
    next_match: "Next match",
    tab_unsaved: "unsaved",
    window_minimize: "Minimize",
    window_maximize: "Maximize",
    window_restore: "Restore",
    window_close: "Close window",
    shortcut_leave_editor: "Leave the editor (press Esc, then Tab)",

    empty_state_title: "No document open",
};

/// Simplified Chinese strings.
pub static ZH: Strings = Strings {
    lang: Lang::Zh,

    menu_file: "文件",
    menu_edit: "编辑",
    menu_view: "视图",
    menu_help: "帮助",

    item_new_file: "新建文件",
    item_new_tab: "新建标签页",
    item_new_window: "新建窗口",
    item_open: "打开…",
    item_open_folder: "打开文件夹…",
    item_save: "保存",
    item_save_as: "另存为…",
    item_save_all: "保存全部",
    item_reload: "从磁盘重新加载",
    item_open_location: "打开文件位置",
    item_export_html: "导出 HTML…",
    item_export_pdf: "导出 PDF…",
    item_print: "打印…",
    item_compile_latex: "编译 LaTeX 文档",
    latex_filter: "LaTeX",
    print_failed: "系统无法将 PDF 发送到打印机。请导出 PDF 后用 PDF 阅读器打印。",
    startup_error_title: "Folio 启动失败",
    item_close_tab: "关闭标签页",
    item_close_others: "关闭其他标签页",
    item_close_saved: "关闭已保存标签页",
    item_copy_path: "复制路径",
    item_next_tab: "下一个标签页",
    item_prev_tab: "上一个标签页",

    item_undo: "撤销",
    item_redo: "重做",
    item_cut: "剪切",
    item_copy: "复制",
    item_paste: "粘贴",
    item_select_all: "全选",
    item_delete_line: "删除当前行",
    item_jump_top: "跳转到文首",
    item_jump_bottom: "跳转到文末",
    item_find: "查找",
    find_hint: "查找…",
    item_replace: "替换",
    replace_hint: "替换为…",
    item_search_folder: "在文件夹中搜索",
    folder_search_prompt: "搜索此文件夹中的全部文本文件。",
    no_results: "没有匹配项",
    searching: "正在搜索…",
    replace_selected: "替换选中",
    replace_all_matches: "全部替换",
    replace_undo: "撤销上次替换",
    replace_mode_preview: "预览",
    replace_mode_replace: "替换",
    replace_preview_loading: "正在加载预览…",
    replacing: "正在替换…",
    undoing: "正在恢复备份…",
    replace_semantics: "字面匹配默认忽略大小写（Unicode 小写映射）。启用“正则”后使用 regex-lite 语法：支持 $1、${name}、$$ 捕获展开；不支持环视、反向引用、\\p{...} 与 Unicode \\w。正则匹配可跨行，空匹配会被忽略。全词匹配按 Unicode 词边界判断。保留大小写按匹配原文的全大写、全小写或首字母大写样式映射替换文本。启用 NFC 归一化后，规范等价形式可命中并写回 NFC；关闭时保留原字节。各文件保留原编码、BOM 与换行符。两个替换按钮只作用于已列出的结果；撤销历史按文件夹保存，跨重启保留并跳过外部修改的文件。",
    replace_opt_regex: "正则",
    replace_opt_match_case: "区分大小写",
    replace_opt_whole_word: "全词匹配",
    replace_opt_preserve_case: "保留大小写",
    replace_opt_nfc: "NFC 归一化",
    replace_select: "选择",
    replace_nothing_selected: "请先勾选至少一处匹配。",
    replace_skip_unsaved: "已跳过：打开的标签页有未保存修改",
    replace_skip_conflict: "已跳过：文件在搜索后已被磁盘上的其他程序修改",
    replace_undo_skipped: "未恢复：文件在替换后又被磁盘上的其他程序修改",
    replace_skip_unencodable: "已跳过：替换文本无法用该文件的编码表示",
    replace_skip_encoding: "已跳过：该文件的编码无法安全往返重写",
    replace_failed_backup: "备份失败",
    replace_failed_io: "文件读写失败",
    replace_failed_selection: "匹配选择已过期",
    exporting_pdf: "正在导出 PDF…",
    exporting_html: "正在导出 HTML…",
    scanning_assets: "正在扫描未引用图片…",

    menu_paragraph: "段落",
    menu_format: "格式",
    menu_insert: "插入",
    slash_insert_title: "插入块",
    item_heading: "标题",
    item_paragraph: "正文",
    item_heading_up: "提升标题级别",
    item_heading_down: "降低标题级别",
    item_bullet_list: "无序列表",
    item_ordered_list: "有序列表",
    item_task_list: "任务列表",
    item_task_status: "任务状态",
    item_block_quote: "引用",
    copy_code: "复制",
    copied_code: "已复制",
    code_language_plain: "纯文本",
    code_language_hint: "点击切换代码语言",
    item_code_block: "代码块",
    item_math_block: "公式块",
    item_horizontal_rule: "水平分割线",
    item_table: "表格",
    item_table_row: "插入行",
    item_table_column: "插入列",
    item_table_row_delete: "删除行",
    item_table_column_delete: "删除列",
    item_align_left: "左对齐",
    item_align_center: "居中",
    item_align_right: "右对齐",
    item_indent: "增加缩进",
    item_outdent: "减少缩进",
    item_bold: "粗体",
    item_italic: "斜体",
    item_strikethrough: "删除线",
    item_inline_code: "行内代码",
    item_inline_math: "内联公式",
    item_move_line_up: "上移该行",
    item_move_line_down: "下移该行",
    item_line_ending: "换行符",
    item_link: "链接",
    item_image: "图片…",
    image_filter: "图片",
    image_requires_save: "请先保存文档，再插入图片。",
    image_read_failed: "无法读取剪贴板中的图片。",
    item_cleanup_assets: "清理未引用图片",
    asset_cleanup_title: "清理未引用图片",
    asset_cleanup_none: "没有发现未引用的图片。",
    asset_cleanup_hint: "它们会被移到素材目录内的 .folio-trash 文件夹，可手动找回，不会直接删除任何文件。",
    asset_cleanup_confirm: "移入隔离区",

    item_toggle_sidebar: "切换侧边栏",
    show_sidebar: "显示侧边栏",
    item_source_mode: "源码模式",
    item_focus_mode: "专注模式",
    item_typewriter_mode: "打字机模式",
    item_readonly_mode: "只读模式",
    item_status_bar: "状态栏",
    command_palette: "命令面板",
    palette_hint: "输入命令…",
    palette_empty: "没有匹配的命令",
    palette_select: "选择",
    palette_run: "执行",
    drop_hint: "松开以打开文件或插入图片",
    item_zoom_in: "放大",
    item_zoom_out: "缩小",
    item_zoom_reset: "重置缩放",
    item_fullscreen: "全屏",
    history_recovery: "历史与恢复",
    saved_versions: "已保存版本",
    recovery_status: "自动保存与恢复",
    autosave_on: "自动保存：已开启",
    autosave_off: "自动保存：已关闭",
    backup_idle: "未保存内容每 5 秒写入恢复快照。",
    backup_ok: "最近一次恢复快照已写入。",
    backup_failed: "最近一次恢复快照写入失败",
    history_error: "最近一次历史快照记录失败",
    history_record_failed: "无法保存历史快照；当前内容未被修改。",
    no_history: "暂无版本。保存文件时自动记录。",
    restore: "恢复",
    item_new_folder: "新建文件夹",
    item_rename: "重命名",
    item_delete: "删除",
    item_reveal: "在资源管理器中显示",
    delete_body: "此操作无法撤销。",
    confirm_delete: "删除",
    recent_files: "最近文件",
    clear_recent: "清除最近文件",

    item_about: "关于 Folio",
    item_shortcuts: "快捷键",

    outline: "大纲",
    no_folder_open: "未打开文件夹",
    outline_empty: "暂无标题",
    open_file: "打开文件…",
    new_file: "新建文件",

    search_placeholder: "搜索…",
    replace: "替换",
    replace_all: "全部替换",

    settings: "设置",
    font_size: "字号",
    line_height: "行高",
    page_width: "页面宽度",
    autosave: "自动保存",
    theme: "主题",
    light: "浅色",
    dark: "深色",
    app_icon: "应用图标",
    icon_obsidian: "曜石黑",
    icon_paper: "纸墨白",
    icon_forest: "森绿",
    icon_crimson: "朱砂红",
    icon_espresso: "浓缩棕",
    icon_indigo: "靛紫",
    icon_teal: "深青",
    icon_linen: "暖亚麻",
    language: "语言",

    latex_section: "LaTeX / TeX Live",
    latex_enable: "公式优先使用 TeX Live",
    latex_bin_dir: "TeX Live 可执行文件目录",
    latex_bin_hint: "自动检测（PATH 或留空）",
    latex_browse: "浏览…",
    latex_preamble: "公式导言区",
    latex_preamble_hint: r"\usepackage{amsmath,amssymb,mathtools,bm,xcolor}",
    latex_document_engine: "文档引擎",
    latex_engine_auto: "自动",
    latex_engine_pdflatex: "pdfLaTeX",
    latex_engine_xelatex: "XeLaTeX",
    latex_engine_lualatex: "LuaLaTeX",
    latex_status: "状态",
    latex_status_ready: "TeX Live：公式与文档编译均可用",
    latex_status_formula_only: "TeX Live：公式可用；缺少文档引擎",
    latex_status_document_only: "TeX Live：文档引擎可用；缺少公式工具",
    latex_not_detected: "未检测到 TeX Live，将使用内置公式子集",
    latex_status_missing: "缺少 TeX Live 工具",
    latex_compile_title: "LaTeX 编译",
    latex_compiling: "正在编译 LaTeX…",
    latex_compile_succeeded: "编译成功",
    latex_compile_failed: "编译失败",
    latex_compiled_and_opened: "LaTeX PDF 已编译并打开",
    latex_open_failed: "无法用系统默认查看器打开生成的 PDF。",
    latex_recompile: "重新编译",
    latex_open_pdf: "打开 PDF",
    latex_open_log: "打开日志",
    latex_diagnostics: "诊断信息",
    latex_no_diagnostics: "没有诊断信息。",
    latex_requires_file: "请先打开已保存的 .tex 文件。",
    latex_missing_engine: "未找到 TeX Live PDF 引擎，请在设置中配置 TeX Live 可执行文件目录。",
    latex_log_tail: "日志",

    about_title: "Folio",
    about_subtitle: "纯 Rust，不含 Electron",
    about_tagline: "安静、专注的 Markdown 编辑器。",
    error_title: "错误",
    recovery_title: "恢复未保存的内容",
    recovery_body: "上次 Folio 意外退出时，这些内容还没保存：",
    recovery_unreadable: "无法读取崩溃恢复快照。Folio 已保留该文件，不会覆盖它；请先备份或移走它，再重启 Folio，以恢复崩溃保护。",
    discard: "放弃",
    not_text: "不是文本文件",
    encoding_unmappable: "文本包含当前文件编码无法表示的字符，请使用“另存为”以 UTF-8 保存。",
    already_open: "该文件已在另一个标签页中打开。",
    close: "关闭",
    save: "保存",
    dont_save: "不保存",
    cancel: "取消",
    confirm: "确定",
    unsaved_title: "未保存的更改",
    unsaved_body: "关闭前是否保存更改？",
    conflict_title: "文件已在磁盘上更改",
    conflict_body: "重新加载会丢失你的更改，是否保留当前版本？",
    reload: "重新加载",
    keep_mine: "保留我的版本",
    untitled: "无标题",

    line_count_suffix: "行",
    word_count_suffix: "词",
    character_count_suffix: "字符",
    no_space_count_suffix: "不含空格",
    status_toggle_eol_hint: "点击切换换行符（LF / CRLF）",
    status_reset_zoom_hint: "点击重置缩放（Ctrl+0）",
    prev_match: "上一个匹配",
    next_match: "下一个匹配",
    tab_unsaved: "未保存",
    window_minimize: "最小化",
    window_maximize: "最大化",
    window_restore: "还原",
    window_close: "关闭窗口",
    shortcut_leave_editor: "离开编辑器（先按 Esc，再按 Tab）",

    empty_state_title: "没有打开的文档",
};

/// The string table for `lang`.
pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &EN,
        Lang::Zh => &ZH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn en_and_zh_are_actually_translated() {
        assert_eq!(strings(Lang::En).menu_file, "File");
        assert_eq!(strings(Lang::Zh).menu_file, "文件");
        assert_ne!(strings(Lang::En).menu_file, strings(Lang::Zh).menu_file);
        assert_ne!(
            strings(Lang::En).empty_state_title,
            strings(Lang::Zh).empty_state_title
        );
    }

    #[test]
    fn every_lang_reports_its_own_name() {
        for lang in [Lang::En, Lang::Zh] {
            // The returned table belongs to the requested language.
            assert_eq!(strings(lang).lang, lang);
            assert!(!lang.native_name().is_empty());
        }
        assert_eq!(Lang::default(), Lang::En);
        assert_eq!(Lang::En.native_name(), "English");
        assert_eq!(Lang::Zh.native_name(), "中文");
    }

    #[test]
    fn heading_labels_use_each_languages_punctuation() {
        let en = strings(Lang::En);
        let zh = strings(Lang::Zh);

        assert_eq!(en.heading(2), "Heading 2");
        assert_eq!(zh.heading(2), "标题 2");
    }

    #[test]
    fn replace_dialog_strings_are_localized() {
        let en = strings(Lang::En);
        let zh = strings(Lang::Zh);
        for (english, chinese) in [
            (en.replace_selected, zh.replace_selected),
            (en.replace_all_matches, zh.replace_all_matches),
            (en.replace_undo, zh.replace_undo),
            (en.replace_mode_preview, zh.replace_mode_preview),
            (en.replace_mode_replace, zh.replace_mode_replace),
            (en.replace_preview_loading, zh.replace_preview_loading),
            (en.replacing, zh.replacing),
            (en.undoing, zh.undoing),
            (en.replace_semantics, zh.replace_semantics),
            (en.replace_opt_regex, zh.replace_opt_regex),
            (en.replace_opt_match_case, zh.replace_opt_match_case),
            (en.replace_opt_whole_word, zh.replace_opt_whole_word),
            (en.replace_opt_preserve_case, zh.replace_opt_preserve_case),
            (en.replace_opt_nfc, zh.replace_opt_nfc),
            (en.replace_select, zh.replace_select),
            (en.replace_nothing_selected, zh.replace_nothing_selected),
            (en.replace_skip_unsaved, zh.replace_skip_unsaved),
            (en.replace_skip_conflict, zh.replace_skip_conflict),
            (en.replace_undo_skipped, zh.replace_undo_skipped),
            (en.replace_skip_unencodable, zh.replace_skip_unencodable),
            (en.replace_skip_encoding, zh.replace_skip_encoding),
            (en.replace_failed_backup, zh.replace_failed_backup),
            (en.replace_failed_io, zh.replace_failed_io),
            (en.replace_failed_selection, zh.replace_failed_selection),
        ] {
            assert!(!english.is_empty());
            assert!(!chinese.is_empty());
            assert_ne!(english, chinese);
        }
        assert_eq!(en.replace_done(1, 1), "Replaced 1 match in 1 file.");
        assert_eq!(en.replace_done(2, 3), "Replaced 3 matches in 2 files.");
        assert_eq!(zh.replace_done(2, 3), "已在 2 个文件中替换 3 处匹配。");
        assert_eq!(
            en.replace_partial(1, 2, 3, 4),
            "Replaced 2 matches in 1 file; skipped 3, failed 4."
        );
        assert_eq!(
            en.replace_undo_done(1, 0, 0),
            "Restored 1 file; skipped 0, failed 0."
        );
        assert_eq!(en.replace_selected_count(1, 2), "1 of 2 matches selected");
        assert_eq!(zh.replace_selected_count(1, 2), "已选 1 / 2 处匹配");
        assert_eq!(en.replace_backup_hint("C:/x"), "Backups are kept in C:/x");
        assert!(en.replace_truncated(10).contains("10"));
        assert_eq!(en.replace_more(2), "+ 2 more");
        assert_eq!(en.replace_undo_count(3), "Undo Last Replace (3)");
        assert_eq!(zh.replace_undo_count(3), "撤销上次替换（3 步）");
        assert_eq!(en.replace_undo_steps_left(1), "1 undo step left.");
        assert_eq!(en.replace_undo_steps_left(2), "2 undo steps left.");
        assert_eq!(zh.replace_undo_steps_left(2), "还可撤销 2 步。");
        assert_eq!(
            en.replace_pattern_error("look-around is not supported"),
            "Regex error: look-around is not supported"
        );
        assert_eq!(
            zh.replace_pattern_error("look-around is not supported"),
            "正则表达式错误：look-around is not supported"
        );
    }

    #[test]
    fn line_counts_pluralize_in_english() {
        let en = strings(Lang::En);
        let zh = strings(Lang::Zh);

        assert_eq!(en.lines(1), "1 line");
        assert_eq!(en.lines(0), "0 lines");
        assert_eq!(en.lines(12), "12 lines");
        assert_eq!(zh.lines(1), "1 行");
        assert_eq!(zh.lines(12), "12 行");
    }

    #[test]
    fn html_export_status_reports_embedded_and_missing_images() {
        let en = strings(Lang::En);
        assert_eq!(en.html_exported(0), "HTML exported");
        assert_eq!(en.html_exported(1), "HTML: 1 image embedded");
        assert_eq!(en.html_exported(3), "HTML: 3 images embedded");
        let missing = vec!["a.png".to_string(), "b.png".to_string()];
        assert_eq!(
            en.html_missing_images(&missing),
            "2 local image(s) could not be embedded: a.png, b.png"
        );

        let zh = strings(Lang::Zh);
        assert_eq!(zh.html_exported(0), "HTML 已导出");
        assert_eq!(zh.html_exported(2), "HTML：已内嵌 2 张图片");
        assert_eq!(
            zh.html_missing_images(&missing),
            "有 2 张本地图片无法内嵌：a.png、b.png"
        );
        assert_ne!(en.image_requires_save, zh.image_requires_save);
        assert_ne!(en.image_read_failed, zh.image_read_failed);
        assert_eq!(
            en.asset_cleanup_body(1),
            "1 image in this document's asset folder is not referenced by the scanned workspace documents. It will be moved, not deleted:"
        );
        assert!(en.asset_cleanup_body(2).starts_with("2 images "));
        assert!(zh.asset_cleanup_body(1).contains("1 张"));
        assert_eq!(
            en.assets_quarantined(1),
            "Moved 1 unused image to .folio-trash"
        );
        assert_eq!(
            en.assets_quarantined(3),
            "Moved 3 unused images to .folio-trash"
        );
        assert!(zh.assets_quarantined(2).contains("2 张"));
        assert_ne!(en.item_cleanup_assets, zh.item_cleanup_assets);
        assert_ne!(en.asset_cleanup_hint, zh.asset_cleanup_hint);
        assert_ne!(en.searching, zh.searching);
        assert_ne!(en.exporting_pdf, zh.exporting_pdf);
        assert_ne!(en.scanning_assets, zh.scanning_assets);
        assert!(!en.searching.is_empty() && !zh.searching.is_empty());
        assert!(!en.exporting_pdf.is_empty() && !zh.exporting_pdf.is_empty());
        assert!(!en.scanning_assets.is_empty() && !zh.scanning_assets.is_empty());
        assert_ne!(en.startup_error_title, zh.startup_error_title);
        assert!(en.startup_error_body("boom").contains("boom"));
        assert!(zh.startup_error_body("boom").contains("boom"));
    }
}
