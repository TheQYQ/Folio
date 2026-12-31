//! Folder-wide search with a replacement preview, selective apply and undo.
//!
//! Search, preview and replacement all go through `sodamd_fs::replace`, so
//! the matching rules (Unicode lowercase, literal, non-overlapping) are the
//! same in every step. The search result carries each file's fingerprint;
//! preview and apply refuse to touch a file whose bytes changed after the
//! search that produced the selection.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Color32, FontFamily, FontId, Key, Rect, Response, RichText, Rounding, Sense, Stroke, Ui,
};
use sodamd_fs::replace::{self, BackupEntry, MatchPreview, ReplaceError};
use sodamd_theme::Tokens;

use super::widgets::{
    TextInputOptions, dialog_copy, dialog_footer, overlay_dialog, search_result_row, segmented,
    text_input,
};
use super::{BackgroundResult, SEARCH_HITS, Shell, editor, files_under, fonts, icons, style, tabs};
use crate::i18n::{Strings, strings};

/// One folder-search match: file, zero-based line, trimmed line text.
pub(crate) type FolderHit = (PathBuf, usize, String);

/// How many problem rows are shown before collapsing the rest.
const PROBLEM_ROWS: usize = 6;

/// The two faces of the folder search dialog.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum ReplaceMode {
    #[default]
    Preview,
    Replace,
}

/// Which background file operation the dialog is waiting for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Busy {
    #[default]
    Idle,
    Replacing,
    Undoing,
}

/// Why one file's preview could not be produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PreviewError {
    /// The file no longer matches the bytes the search scanned.
    Conflict,
    /// Reading the file failed.
    Io(String),
}

/// Preview state for one selected file.
#[derive(Clone, Debug, Default)]
pub(crate) struct FolderPreview {
    pub(crate) file: PathBuf,
    pub(crate) matches: Option<Vec<MatchPreview>>,
    pub(crate) error: Option<PreviewError>,
}

/// Why a file was skipped or failed during apply/undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ProblemKind {
    #[default]
    Conflict,
    Unsaved,
    ConflictAfterReplace,
    Unencodable,
    Encoding,
    Backup,
    Io,
    Selection,
}

impl ProblemKind {
    /// Failed files are shown in the error colour; skipped ones in warning.
    fn failed(self) -> bool {
        matches!(self, Self::Backup | Self::Io | Self::Selection)
    }
}

/// One skipped or failed file in the latest apply/undo.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct FileProblem {
    pub(crate) path: PathBuf,
    pub(crate) kind: ProblemKind,
    pub(crate) detail: Option<String>,
    pub(crate) hits: usize,
}

/// State of the folder-wide search/replace window.
pub(crate) struct FolderSearch {
    pub(crate) open: bool,
    pub(crate) focus: bool,
    pub(crate) focus_replacement: bool,
    pub(crate) query: String,
    pub(crate) replacement: String,
    pub(crate) mode: ReplaceMode,
    pub(crate) searching: bool,
    pub(crate) searched: Option<String>,
    pub(crate) hits: Vec<FolderHit>,
    pub(crate) truncated: bool,
    pub(crate) generation: u64,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) fingerprints: Vec<(PathBuf, u128)>,
    pub(crate) selected_file: Option<PathBuf>,
    pub(crate) preview: Option<FolderPreview>,
    pub(crate) preview_job: u64,
    pub(crate) preview_cancel: Arc<AtomicBool>,
    pub(crate) selected: BTreeSet<usize>,
    pub(crate) status: Option<String>,
    pub(crate) problems: Vec<FileProblem>,
    pub(crate) busy: Busy,
    pub(crate) job: u64,
    pub(crate) backups: Vec<BackupEntry>,
    pub(crate) backups_dir: Option<PathBuf>,
    pub(crate) refresh_paths: Vec<PathBuf>,
}

impl Default for FolderSearch {
    fn default() -> Self {
        Self {
            open: false,
            focus: false,
            focus_replacement: false,
            query: String::new(),
            replacement: String::new(),
            mode: ReplaceMode::Preview,
            searching: false,
            searched: None,
            hits: Vec::new(),
            truncated: false,
            generation: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            fingerprints: Vec::new(),
            selected_file: None,
            preview: None,
            preview_job: 0,
            preview_cancel: Arc::new(AtomicBool::new(false)),
            selected: BTreeSet::new(),
            status: None,
            problems: Vec::new(),
            busy: Busy::Idle,
            job: 0,
            backups: Vec::new(),
            backups_dir: None,
            refresh_paths: Vec::new(),
        }
    }
}

/// A scanned file's preview result sent from the preview thread.
pub(crate) struct PreviewOutcome {
    pub(crate) job: u64,
    pub(crate) file: PathBuf,
    pub(crate) matches: Option<Vec<MatchPreview>>,
    pub(crate) error: Option<PreviewError>,
}

/// Outcome of one background replacement job.
pub(crate) struct ReplaceOutcome {
    pub(crate) job: u64,
    pub(crate) replaced: Vec<(PathBuf, usize)>,
    pub(crate) backups: Vec<BackupEntry>,
    pub(crate) replaced_hits: usize,
    pub(crate) skipped: usize,
    pub(crate) failed: usize,
    pub(crate) problems: Vec<FileProblem>,
    pub(crate) backup_dir: PathBuf,
}

/// Outcome of one background undo job.
pub(crate) struct UndoOutcome {
    pub(crate) job: u64,
    pub(crate) restored_paths: Vec<PathBuf>,
    pub(crate) remaining_backups: Vec<BackupEntry>,
    pub(crate) restored: usize,
    pub(crate) skipped: usize,
    pub(crate) failed: usize,
    pub(crate) problems: Vec<FileProblem>,
}

type Wake = Option<Arc<dyn Fn() + Send + Sync>>;

fn send_result(tx: &Sender<BackgroundResult>, wake: &Wake, result: BackgroundResult) {
    let _ = tx.send(result);
    if let Some(wake) = wake {
        wake();
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
    } else {
        a == b
    }
}

fn backup_root() -> PathBuf {
    let base = sodamd_config::config_path()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    base.join("replace-backups")
        .join(format!("session-{}", std::process::id()))
}

fn classify_replace_error(error: ReplaceError) -> (ProblemKind, Option<String>, bool) {
    match error {
        ReplaceError::Conflict => (ProblemKind::Conflict, None, false),
        ReplaceError::Unencodable => (ProblemKind::Unencodable, None, false),
        ReplaceError::UnsafeEncoding => (ProblemKind::Encoding, None, false),
        ReplaceError::InvalidSelection => (ProblemKind::Selection, None, true),
        ReplaceError::Backup(error) => (ProblemKind::Backup, Some(error.to_string()), true),
        ReplaceError::Io(error) => (ProblemKind::Io, Some(error.to_string()), true),
    }
}

/// Replaces the selected hits for each file, skipping files that changed,
/// are open with unsaved changes, or cannot represent the replacement.
struct ReplaceJob {
    job: u64,
    query: String,
    replacement: String,
    hits: Vec<FolderHit>,
    selected: Vec<usize>,
    fingerprints: Vec<(PathBuf, u128)>,
    dirty: Vec<PathBuf>,
    backup_dir: PathBuf,
}

fn run_replace(request: ReplaceJob) -> ReplaceOutcome {
    let ReplaceJob {
        job,
        query,
        replacement,
        hits,
        selected,
        fingerprints,
        dirty,
        backup_dir,
    } = request;
    let mut outcome = ReplaceOutcome {
        job,
        replaced: Vec::new(),
        backups: Vec::new(),
        replaced_hits: 0,
        skipped: 0,
        failed: 0,
        problems: Vec::new(),
        backup_dir: backup_dir.clone(),
    };
    let selected: BTreeSet<usize> = selected.into_iter().collect();
    let mut files: Vec<(PathBuf, Vec<usize>)> = Vec::new();
    for (global, (path, _, _)) in hits.iter().enumerate() {
        if let Some((_, indices)) = files.iter_mut().find(|(known, _)| same_path(known, path)) {
            indices.push(global);
        } else {
            files.push((path.clone(), vec![global]));
        }
    }

    for (path, global_indices) in files {
        let chosen = global_indices
            .iter()
            .filter(|index| selected.contains(index))
            .count();
        if chosen == 0 {
            continue;
        }
        if dirty.iter().any(|dirty| same_path(dirty, &path)) {
            outcome.skipped += 1;
            outcome.problems.push(FileProblem {
                path,
                kind: ProblemKind::Unsaved,
                detail: None,
                hits: chosen,
            });
            continue;
        }
        let Some(expected) = fingerprints
            .iter()
            .find(|(known, _)| same_path(known, &path))
            .map(|(_, fingerprint)| *fingerprint)
        else {
            outcome.failed += 1;
            outcome.problems.push(FileProblem {
                path,
                kind: ProblemKind::Selection,
                detail: None,
                hits: chosen,
            });
            continue;
        };
        match replace::scan_file(&path, &query, usize::MAX) {
            Ok(Some(scan)) => {
                if scan.fingerprint != expected {
                    outcome.skipped += 1;
                    outcome.problems.push(FileProblem {
                        path,
                        kind: ProblemKind::Conflict,
                        detail: None,
                        hits: chosen,
                    });
                    continue;
                }
                let local: Vec<usize> = global_indices
                    .iter()
                    .enumerate()
                    .filter_map(|(ordinal, global)| selected.contains(global).then_some(ordinal))
                    .collect();
                if local.len() != chosen
                    || local
                        .iter()
                        .max()
                        .is_some_and(|&index| index >= scan.matches.len())
                {
                    outcome.failed += 1;
                    outcome.problems.push(FileProblem {
                        path,
                        kind: ProblemKind::Selection,
                        detail: None,
                        hits: chosen,
                    });
                    continue;
                }
                match replace::apply_file(
                    &path,
                    &query,
                    &replacement,
                    expected,
                    &local,
                    &backup_dir,
                ) {
                    Ok(entry) => {
                        outcome.replaced_hits += entry.replaced_matches;
                        outcome
                            .replaced
                            .push((entry.path.clone(), entry.replaced_matches));
                        outcome.backups.push(entry);
                    }
                    Err(error) => {
                        let (kind, detail, failed) = classify_replace_error(error);
                        if failed {
                            outcome.failed += 1;
                        } else {
                            outcome.skipped += 1;
                        }
                        outcome.problems.push(FileProblem {
                            path,
                            kind,
                            detail,
                            hits: chosen,
                        });
                    }
                }
            }
            Ok(None) => {
                outcome.skipped += 1;
                outcome.problems.push(FileProblem {
                    path,
                    kind: ProblemKind::Conflict,
                    detail: None,
                    hits: chosen,
                });
            }
            Err(error) => {
                outcome.failed += 1;
                outcome.problems.push(FileProblem {
                    path,
                    kind: ProblemKind::Io,
                    detail: Some(error.to_string()),
                    hits: chosen,
                });
            }
        }
    }
    outcome
}

/// Restores backups from the latest replacement, keeping entries whose file
/// changed since so they can be retried without overwriting newer edits.
fn run_undo(job: u64, entries: Vec<BackupEntry>) -> UndoOutcome {
    let mut outcome = UndoOutcome {
        job,
        restored_paths: Vec::new(),
        remaining_backups: Vec::new(),
        restored: 0,
        skipped: 0,
        failed: 0,
        problems: Vec::new(),
    };
    for entry in entries {
        match replace::undo_entry(&entry) {
            Ok(()) => {
                outcome.restored += 1;
                outcome.restored_paths.push(entry.path.clone());
            }
            Err(ReplaceError::Conflict) => {
                outcome.skipped += 1;
                outcome.problems.push(FileProblem {
                    path: entry.path.clone(),
                    kind: ProblemKind::ConflictAfterReplace,
                    detail: None,
                    hits: entry.replaced_matches,
                });
                outcome.remaining_backups.push(entry);
            }
            Err(error) => {
                outcome.failed += 1;
                let (kind, detail, _) = classify_replace_error(error);
                outcome.problems.push(FileProblem {
                    path: entry.path.clone(),
                    kind,
                    detail,
                    hits: entry.replaced_matches,
                });
                outcome.remaining_backups.push(entry);
            }
        }
    }
    outcome
}

/// Groups hit indices by file in first-seen order.
fn file_groups(hits: &[FolderHit]) -> Vec<(PathBuf, Vec<usize>)> {
    let mut groups: Vec<(PathBuf, Vec<usize>)> = Vec::new();
    for (index, (path, _, _)) in hits.iter().enumerate() {
        if let Some((_, indices)) = groups.iter_mut().find(|(known, _)| same_path(known, path)) {
            indices.push(index);
        } else {
            groups.push((path.clone(), vec![index]));
        }
    }
    groups
}

fn file_hit_indices(hits: &[FolderHit], path: &Path) -> Option<Vec<usize>> {
    let indices: Vec<usize> = hits
        .iter()
        .enumerate()
        .filter_map(|(index, (hit, _, _))| same_path(hit, path).then_some(index))
        .collect();
    (!indices.is_empty()).then_some(indices)
}

fn display_path(path: &Path, folder: Option<&Path>) -> String {
    if let Some(root) = folder
        && let Ok(relative) = path.strip_prefix(root)
    {
        let text = relative.to_string_lossy().replace('\\', "/");
        if !text.is_empty() {
            return text;
        }
    }
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn char_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn highlighted_job(
    tokens: &Tokens,
    text: &str,
    start: usize,
    end: usize,
    replacement: bool,
) -> LayoutJob {
    let (base, mark) = if replacement {
        (tokens.colors.text, tokens.colors.find_highlight_active)
    } else {
        (tokens.colors.text_secondary, tokens.colors.find_highlight)
    };
    let start = char_boundary(text, start);
    let end = char_boundary(text, end.max(start));
    let format = |background: Option<Color32>| TextFormat {
        font_id: FontId::new(tokens.typography.caption, FontFamily::Monospace),
        color: style::color(base),
        background: background.unwrap_or(Color32::TRANSPARENT),
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    for (range, background) in [
        (0..start, None),
        (start..end, Some(style::color(mark))),
        (end..text.len(), None),
    ] {
        if !range.is_empty() {
            job.append(&text[range], 0.0, format(background));
        }
    }
    job
}

fn checkbox(ui: &mut Ui, tokens: &Tokens, checked: bool) -> Response {
    let control = &tokens.control;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(control.hit_min, control.hit_min), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let side = (tokens.typography.body + control.space_xs)
        .min(control.hit_min - 2.0 * control.space_xs)
        .max(control.space_md);
    let box_rect = Rect::from_center_size(rect.center(), egui::vec2(side, side));
    let rounding = Rounding::same(control.radius_small);
    let painter = ui.painter();
    if checked {
        let fill = if response.hovered() {
            tokens.colors.accent_fill_hover
        } else {
            tokens.colors.accent_fill
        };
        painter.rect_filled(box_rect, rounding, style::color(fill));
        icons::check(
            painter,
            box_rect.center(),
            style::color(tokens.colors.on_accent),
        );
    } else {
        painter.rect_filled(box_rect, rounding, style::inset(tokens));
        let stroke = if response.hovered() {
            tokens.colors.border_strong
        } else {
            tokens.colors.border
        };
        painter.rect_stroke(
            box_rect,
            rounding,
            Stroke::new(control.border_width, style::color(stroke)),
        );
    }
    response
}

fn centered_copy(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.add_space(tokens.control.space_xl);
    ui.vertical_centered(|ui| {
        dialog_copy(ui, tokens, text);
    });
    ui.add_space(tokens.control.space_xl);
}

#[derive(Default)]
struct ReplaceDialogOutcome {
    close: bool,
    run_search: bool,
    open: Option<(PathBuf, usize)>,
    preview: bool,
    replace_selected: bool,
    replace_all: bool,
    undo: bool,
}

fn folder_hits_list(
    ui: &mut Ui,
    tokens: &Tokens,
    s: &Strings,
    search: &FolderSearch,
    folder: Option<&Path>,
    outcome: &mut ReplaceDialogOutcome,
) {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    if search.hits.is_empty() {
        centered_copy(ui, tokens, s.no_results);
        return;
    }
    ui.label(
        RichText::new(s.match_count(search.hits.len()))
            .font(FontId::proportional(typography.caption))
            .color(style::color(colors.text_tertiary)),
    );
    if search.truncated {
        ui.label(
            RichText::new(s.replace_truncated(SEARCH_HITS))
                .font(FontId::proportional(typography.caption))
                .color(style::color(colors.warning_text)),
        );
    }
    egui::ScrollArea::vertical()
        .id_salt("folder replace preview results")
        .max_height(tokens.layout.sidebar_width * 1.65)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = control.space_xs;
            for (path, line, text) in &search.hits {
                let name = display_path(path, folder);
                if search_result_row(ui, tokens, &name, *line, text).clicked() {
                    outcome.open = Some((path.clone(), *line));
                }
            }
        });
}

fn draw_feedback(
    ui: &mut Ui,
    tokens: &Tokens,
    s: &Strings,
    search: &FolderSearch,
    folder: Option<&Path>,
) {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    if search.busy != Busy::Idle {
        ui.add_space(control.space_sm);
        let label = if search.busy == Busy::Replacing {
            s.replacing
        } else {
            s.undoing
        };
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(typography.caption))
                .color(style::color(colors.accent_text)),
        );
    }
    if let Some(status) = &search.status {
        ui.add_space(control.space_sm);
        ui.add(
            egui::Label::new(
                RichText::new(status.as_str())
                    .font(FontId::proportional(typography.ui))
                    .color(style::color(colors.text)),
            )
            .wrap(),
        );
    }
    if !search.problems.is_empty() {
        ui.add_space(control.space_xs);
        let shown = search.problems.len().min(PROBLEM_ROWS);
        for problem in &search.problems[..shown] {
            let name = display_path(&problem.path, folder);
            let reason = match problem.kind {
                ProblemKind::Unsaved => s.replace_skip_unsaved.to_owned(),
                ProblemKind::Conflict => s.replace_skip_conflict.to_owned(),
                ProblemKind::ConflictAfterReplace => s.replace_undo_skipped.to_owned(),
                ProblemKind::Unencodable => s.replace_skip_unencodable.to_owned(),
                ProblemKind::Encoding => s.replace_skip_encoding.to_owned(),
                ProblemKind::Backup => match &problem.detail {
                    Some(detail) => format!("{}: {detail}", s.replace_failed_backup),
                    None => s.replace_failed_backup.to_owned(),
                },
                ProblemKind::Io => match &problem.detail {
                    Some(detail) => format!("{}: {detail}", s.replace_failed_io),
                    None => s.replace_failed_io.to_owned(),
                },
                ProblemKind::Selection => s.replace_failed_selection.to_owned(),
            };
            let color = if problem.kind.failed() {
                colors.error_text
            } else {
                colors.warning_text
            };
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{name}: {reason}"))
                        .font(FontId::proportional(typography.caption))
                        .color(style::color(color)),
                )
                .wrap(),
            );
        }
        if search.problems.len() > shown {
            ui.label(
                RichText::new(s.replace_more(search.problems.len() - shown))
                    .font(FontId::proportional(typography.caption))
                    .color(style::color(colors.text_tertiary)),
            );
        }
    }
    if let Some(dir) = &search.backups_dir {
        ui.add_space(control.space_xs);
        let text = s.replace_backup_hint(&dir.display().to_string());
        ui.add(
            egui::Label::new(
                RichText::new(text.as_str())
                    .font(FontId::proportional(typography.caption))
                    .color(style::color(colors.text_tertiary)),
            )
            .truncate(),
        )
        .on_hover_text(dir.display().to_string());
    }
}

fn match_preview_panel(
    ui: &mut Ui,
    tokens: &Tokens,
    s: &Strings,
    search: &mut FolderSearch,
    folder: Option<&Path>,
) {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let Some(path) = search.selected_file.clone() else {
        centered_copy(ui, tokens, s.folder_search_prompt);
        return;
    };
    let Some(indices) = file_hit_indices(&search.hits, &path) else {
        centered_copy(ui, tokens, s.folder_search_prompt);
        return;
    };
    let (matches, error) = match search.preview.as_ref() {
        Some(preview) if same_path(&preview.file, &path) => {
            (preview.matches.clone(), preview.error.clone())
        }
        _ => (None, None),
    };
    if let Some(error) = error {
        ui.add_space(control.space_md);
        let text = match error {
            PreviewError::Conflict => s.replace_skip_conflict.to_owned(),
            PreviewError::Io(detail) => format!("{}: {detail}", s.replace_failed_io),
        };
        ui.add(
            egui::Label::new(
                RichText::new(text)
                    .font(FontId::proportional(typography.caption))
                    .color(style::color(colors.warning_text)),
            )
            .wrap(),
        );
        Ui::add_space(ui, control.space_md);
        return;
    }
    let Some(matches) = matches else {
        ui.add_space(control.space_md);
        ui.vertical_centered(|ui| {
            dialog_copy(ui, tokens, s.replace_preview_loading);
        });
        ui.add_space(control.space_md);
        return;
    };

    let replacement = search.replacement.clone();
    let idle = search.busy == Busy::Idle;
    ui.label(
        RichText::new(s.replace_selected_count(search.selected.len(), search.hits.len()))
            .font(FontId::proportional(typography.caption))
            .color(style::color(colors.text_tertiary)),
    );
    ui.add_space(control.space_xs);
    egui::ScrollArea::vertical()
        .id_salt("folder replace matches")
        .max_height(tokens.layout.sidebar_width * 1.15)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = control.space_sm;
            for (local, matched) in matches.iter().enumerate() {
                let Some(global) = indices.get(local).copied() else {
                    continue;
                };
                let checked = search.selected.contains(&global);
                ui.horizontal(|ui| {
                    let box_response = checkbox(ui, tokens, checked);
                    if box_response.clicked() && idle {
                        if checked {
                            search.selected.remove(&global);
                        } else {
                            search.selected.insert(global);
                        }
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}:{}",
                            display_path(&path, folder),
                            matched.line + 1
                        ))
                        .font(FontId::proportional(typography.caption))
                        .color(style::color(colors.text_tertiary)),
                    );
                });
                ui.indent(("replace preview line", global), |ui| {
                    ui.add(
                        egui::Label::new(highlighted_job(
                            tokens,
                            &matched.before,
                            matched.rel_start,
                            matched.rel_end,
                            false,
                        ))
                        .wrap(),
                    );
                    let after = matched.after(&replacement);
                    let new_end = matched.rel_start + replacement.len();
                    ui.add(
                        egui::Label::new(highlighted_job(
                            tokens,
                            &after,
                            matched.rel_start,
                            new_end,
                            true,
                        ))
                        .wrap(),
                    );
                });
            }
        });
}

fn replace_panel(
    ui: &mut Ui,
    tokens: &Tokens,
    s: &Strings,
    search: &mut FolderSearch,
    folder: Option<&Path>,
    outcome: &mut ReplaceDialogOutcome,
) {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    if search.hits.is_empty() {
        centered_copy(ui, tokens, s.no_results);
        return;
    }
    ui.label(
        RichText::new(s.match_count(search.hits.len()))
            .font(FontId::proportional(typography.caption))
            .color(style::color(colors.text_tertiary)),
    );
    if search.truncated {
        ui.label(
            RichText::new(s.replace_truncated(SEARCH_HITS))
                .font(FontId::proportional(typography.caption))
                .color(style::color(colors.warning_text)),
        );
    }
    let groups = file_groups(&search.hits);
    egui::ScrollArea::vertical()
        .id_salt("folder replace files")
        .max_height(tokens.layout.sidebar_width * 0.7)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = control.space_xs;
            for (path, indices) in &groups {
                let chosen = indices
                    .iter()
                    .filter(|index| search.selected.contains(index))
                    .count();
                let all_chosen = chosen == indices.len();
                let current = search
                    .selected_file
                    .as_deref()
                    .is_some_and(|selected| same_path(selected, path));
                ui.horizontal(|ui| {
                    let box_response = checkbox(ui, tokens, all_chosen);
                    if box_response.clicked() && search.busy == Busy::Idle {
                        for index in indices {
                            if all_chosen {
                                search.selected.remove(index);
                            } else {
                                search.selected.insert(*index);
                            }
                        }
                    }
                    let name = format!(
                        "{}  ({chosen}/{})",
                        display_path(path, folder),
                        indices.len()
                    );
                    let color = if current {
                        colors.accent_text
                    } else {
                        colors.text
                    };
                    let label = ui
                        .add(
                            egui::Label::new(
                                RichText::new(name)
                                    .font(FontId::new(
                                        typography.ui,
                                        if current {
                                            FontFamily::Name(fonts::BOLD.into())
                                        } else {
                                            FontFamily::Proportional
                                        },
                                    ))
                                    .color(style::color(color)),
                            )
                            .sense(Sense::click())
                            .truncate(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if label.clicked() && !current && search.busy == Busy::Idle {
                        search.selected_file = Some(path.clone());
                        search.preview = None;
                        outcome.preview = true;
                    }
                });
            }
        });
    ui.add_space(control.space_sm);
    match_preview_panel(ui, tokens, s, search, folder);
}

fn replace_dialog(
    ctx: &egui::Context,
    tokens: &Tokens,
    s: &Strings,
    search: &mut FolderSearch,
    folder: Option<&Path>,
    focus: bool,
    focus_replacement: bool,
) -> ReplaceDialogOutcome {
    let mut outcome = ReplaceDialogOutcome::default();
    let trimmed = search.query.trim().to_owned();
    let results_current = !search.searching && search.searched.as_deref() == Some(trimmed.as_str());
    let shown = overlay_dialog(
        ctx,
        tokens,
        "folder search",
        s.item_search_folder,
        s.close,
        tokens.layout.sidebar_width * 2.4,
        |ui| {
            let (control, colors, typography) =
                (&tokens.control, &tokens.colors, &tokens.typography);
            ui.horizontal(|ui| {
                let gap = ui.spacing().item_spacing.x;
                let button_text_width = ui
                    .painter()
                    .layout_no_wrap(
                        s.item_find.to_owned(),
                        FontId::new(typography.ui, FontFamily::Proportional),
                        style::color(colors.on_accent),
                    )
                    .size()
                    .x;
                let button_width =
                    (button_text_width + 2.0 * control.space_md).max(control.space_xl * 2.5);
                let field_width =
                    (ui.available_width() - button_width - gap - 2.0 * control.space_md)
                        .max(control.hit_min * 3.0);
                let field = text_input(
                    ui,
                    tokens,
                    &mut search.query,
                    TextInputOptions {
                        id: "folder search query",
                        hint: s.search_placeholder,
                        width: field_width,
                        font_size: typography.ui,
                        leading: Some(icons::search),
                    },
                );
                if focus {
                    field.request_focus();
                }
                if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                    outcome.run_search = true;
                    field.request_focus();
                }
                if style::primary_button(
                    ui,
                    tokens,
                    s.item_find,
                    egui::vec2(button_width, control.button_height),
                )
                .clicked()
                {
                    outcome.run_search = true;
                }
            });
            ui.add_space(control.space_sm);
            let replacement_field = text_input(
                ui,
                tokens,
                &mut search.replacement,
                TextInputOptions {
                    id: "folder replace text",
                    hint: s.replace_hint,
                    width: ui.available_width(),
                    font_size: typography.ui,
                    leading: None,
                },
            );
            if focus_replacement {
                replacement_field.request_focus();
            }
            ui.add_space(control.space_sm);
            if let Some(index) = segmented(
                ui,
                tokens,
                &[s.replace_mode_preview, s.replace_mode_replace],
                usize::from(search.mode == ReplaceMode::Replace),
            ) {
                let mode = if index == 1 {
                    ReplaceMode::Replace
                } else {
                    ReplaceMode::Preview
                };
                if mode != search.mode {
                    search.mode = mode;
                    if mode == ReplaceMode::Replace {
                        let known = search.selected_file.as_ref().is_some_and(|path| {
                            search.hits.iter().any(|(hit, _, _)| same_path(hit, path))
                        });
                        if !known {
                            search.selected_file = search.hits.first().map(|hit| hit.0.clone());
                        }
                        search.preview = None;
                        outcome.preview = true;
                        search.focus_replacement = true;
                    }
                }
            }
            ui.add_space(control.space_sm);
            dialog_copy(ui, tokens, s.replace_semantics);
            ui.add_space(control.space_md);
            if search.searching {
                centered_copy(ui, tokens, s.searching);
            } else if !results_current {
                centered_copy(ui, tokens, s.folder_search_prompt);
            } else if search.mode == ReplaceMode::Replace {
                replace_panel(ui, tokens, s, search, folder, &mut outcome);
            } else {
                folder_hits_list(ui, tokens, s, search, folder, &mut outcome);
            }
            draw_feedback(ui, tokens, s, search, folder);
            dialog_footer(ui, tokens, |ui| {
                let idle = search.busy == Busy::Idle;
                if search.mode == ReplaceMode::Replace && results_current && !search.hits.is_empty()
                {
                    if style::primary_button(ui, tokens, s.replace_selected, egui::Vec2::ZERO)
                        .clicked()
                        && idle
                    {
                        outcome.replace_selected = true;
                    }
                    if style::secondary_button(ui, tokens, s.replace_all_matches, egui::Vec2::ZERO)
                        .clicked()
                        && idle
                    {
                        outcome.replace_all = true;
                    }
                }
                if !search.backups.is_empty()
                    && style::secondary_button(ui, tokens, s.replace_undo, egui::Vec2::ZERO)
                        .clicked()
                    && idle
                {
                    outcome.undo = true;
                }
                if style::ghost_button(ui, tokens, s.close, egui::Vec2::ZERO).clicked() {
                    outcome.close = true;
                }
            });
        },
    );
    if shown.is_some_and(|(_, closed)| closed) {
        outcome.close = true;
    }
    outcome
}

impl Shell {
    /// Cancels any running search/preview and drops results from the old folder.
    pub(crate) fn reset_folder_search(&mut self) {
        self.search.cancel.store(true, Ordering::Relaxed);
        self.search.generation = self.search.generation.wrapping_add(1);
        self.search.searching = false;
        self.search.searched = None;
        self.search.hits.clear();
        self.search.fingerprints.clear();
        self.search.truncated = false;
        self.search.selected.clear();
        self.search.selected_file = None;
        self.search.preview = None;
        self.search.preview_cancel.store(true, Ordering::Relaxed);
        self.search.preview_job = self.search.preview_job.wrapping_add(1);
        if self.search.busy == Busy::Idle {
            self.search.backups.clear();
            self.search.backups_dir = None;
            self.search.status = None;
            self.search.problems.clear();
        }
    }

    /// Searches every Markdown/text file in the folder from a worker thread.
    pub(crate) fn run_search(&mut self) {
        self.search.cancel.store(true, Ordering::Relaxed);
        self.search.generation = self.search.generation.wrapping_add(1);
        self.search.hits.clear();
        self.search.fingerprints.clear();
        self.search.truncated = false;
        self.search.searched = None;
        self.search.searching = false;
        self.search.selected.clear();
        self.search.selected_file = None;
        self.search.preview = None;
        self.search.preview_cancel.store(true, Ordering::Relaxed);
        self.search.preview_job = self.search.preview_job.wrapping_add(1);
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let trimmed = self.search.query.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let generation = self.search.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.search.cancel = Arc::clone(&cancel);
        self.search.searching = true;
        let tx = self.bg_tx.clone();
        let wake = self.repaint_wake.clone();
        let worker_folder = folder.clone();
        let spawned = thread::Builder::new()
            .name("sodamd-folder-search".into())
            .spawn(move || {
                let mut hits: Vec<FolderHit> = Vec::new();
                let mut fingerprints: Vec<(PathBuf, u128)> = Vec::new();
                for path in files_under(&worker_folder) {
                    if cancel.load(Ordering::Relaxed) || hits.len() >= SEARCH_HITS {
                        break;
                    }
                    let text_file = path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| {
                            matches!(extension, "md" | "markdown" | "txt" | "tex")
                        });
                    if !text_file {
                        continue;
                    }
                    let remaining = SEARCH_HITS - hits.len();
                    let Ok(Some(scan)) = replace::scan_file(&path, &trimmed, remaining) else {
                        continue;
                    };
                    if scan.matches.is_empty() {
                        continue;
                    }
                    fingerprints.push((path.clone(), scan.fingerprint));
                    for matched in scan.matches {
                        hits.push((path.clone(), matched.line, matched.before.trim().to_owned()));
                    }
                }
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let truncated = hits.len() >= SEARCH_HITS;
                send_result(
                    &tx,
                    &wake,
                    BackgroundResult::FolderReplaceSearch {
                        generation,
                        query: trimmed,
                        hits,
                        fingerprints,
                        truncated,
                    },
                );
            });
        if let Err(error) = spawned {
            self.search.searching = false;
            self.error = Some((folder, error.to_string()));
        }
    }

    /// Applies a finished search if it still belongs to the current query.
    pub(crate) fn apply_replace_search(
        &mut self,
        generation: u64,
        query: String,
        hits: Vec<FolderHit>,
        fingerprints: Vec<(PathBuf, u128)>,
        truncated: bool,
    ) {
        if generation != self.search.generation {
            return;
        }
        self.search.searching = false;
        self.search.searched = Some(query);
        self.search.truncated = truncated;
        self.search.selected = (0..hits.len()).collect();
        self.search.hits = hits;
        self.search.fingerprints = fingerprints;
        self.search.selected_file = self
            .search
            .selected_file
            .take()
            .filter(|previous| {
                self.search
                    .hits
                    .iter()
                    .any(|(path, _, _)| same_path(path, previous))
            })
            .or_else(|| self.search.hits.first().map(|hit| hit.0.clone()));
        self.search.preview = None;
        self.search.preview_cancel.store(true, Ordering::Relaxed);
        self.search.preview_job = self.search.preview_job.wrapping_add(1);
        if self.search.mode == ReplaceMode::Replace {
            self.start_preview();
        }
    }

    /// Scans the selected file for the replace preview in the background.
    pub(crate) fn start_preview(&mut self) {
        self.search.preview_cancel.store(true, Ordering::Relaxed);
        self.search.preview_job = self.search.preview_job.wrapping_add(1);
        self.search.preview = None;
        if self.search.mode != ReplaceMode::Replace || self.search.busy != Busy::Idle {
            return;
        }
        let Some(query) = self.search.searched.clone() else {
            return;
        };
        let Some(file) = self.search.selected_file.clone() else {
            return;
        };
        let Some(indices) = file_hit_indices(&self.search.hits, &file) else {
            return;
        };
        let Some(expected) = self
            .search
            .fingerprints
            .iter()
            .find(|(path, _)| same_path(path, &file))
            .map(|(_, fingerprint)| *fingerprint)
        else {
            self.search.preview = Some(FolderPreview {
                file,
                matches: None,
                error: Some(PreviewError::Conflict),
            });
            return;
        };
        let job = self.search.preview_job;
        let cancel = Arc::new(AtomicBool::new(false));
        self.search.preview_cancel = Arc::clone(&cancel);
        self.search.preview = Some(FolderPreview {
            file: file.clone(),
            matches: None,
            error: None,
        });
        let limit = indices.len().max(1);
        let tx = self.bg_tx.clone();
        let wake = self.repaint_wake.clone();
        let spawned = thread::Builder::new()
            .name("sodamd-folder-preview".into())
            .spawn(move || {
                let outcome = match replace::scan_file(&file, &query, limit) {
                    Ok(Some(scan)) if scan.fingerprint == expected => PreviewOutcome {
                        job,
                        file,
                        matches: Some(scan.matches),
                        error: None,
                    },
                    Ok(Some(_)) | Ok(None) => PreviewOutcome {
                        job,
                        file,
                        matches: None,
                        error: Some(PreviewError::Conflict),
                    },
                    Err(error) => PreviewOutcome {
                        job,
                        file,
                        matches: None,
                        error: Some(PreviewError::Io(error.to_string())),
                    },
                };
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                send_result(&tx, &wake, BackgroundResult::FolderReplacePreview(outcome));
            });
        if let Err(error) = spawned {
            self.search.preview = Some(FolderPreview {
                file: self.search.selected_file.clone().unwrap_or_default(),
                matches: None,
                error: Some(PreviewError::Io(error.to_string())),
            });
        }
    }

    /// Applies a finished preview if its file and search are still current.
    pub(crate) fn apply_replace_preview(&mut self, outcome: PreviewOutcome) {
        if outcome.job != self.search.preview_job
            || self.search.mode != ReplaceMode::Replace
            || self
                .search
                .selected_file
                .as_deref()
                .is_none_or(|file| !same_path(file, &outcome.file))
        {
            return;
        }
        self.search.preview = Some(FolderPreview {
            file: outcome.file,
            matches: outcome.matches,
            error: outcome.error,
        });
    }

    /// Starts replacing either the checked hits or every hit in the results.
    pub(crate) fn start_replace(&mut self, all: bool) {
        if self.search.busy != Busy::Idle || self.search.searching {
            return;
        }
        let Some(query) = self.search.searched.clone() else {
            return;
        };
        if query != self.search.query.trim() || self.search.hits.is_empty() {
            return;
        }
        let selected: Vec<usize> = if all {
            (0..self.search.hits.len()).collect()
        } else {
            self.search
                .selected
                .iter()
                .copied()
                .filter(|index| *index < self.search.hits.len())
                .collect()
        };
        if selected.is_empty() {
            self.search.status = Some(strings(self.lang).replace_nothing_selected.to_owned());
            return;
        }
        let dirty: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter(|tab| tab.is_dirty())
            .filter_map(|tab| tab.path.clone())
            .collect();
        let job = self.search.job.wrapping_add(1);
        self.search.job = job;
        self.search.busy = Busy::Replacing;
        self.search.status = None;
        self.search.problems.clear();
        let backup_dir = backup_root();
        let hits = self.search.hits.clone();
        let fingerprints = self.search.fingerprints.clone();
        let replacement = self.search.replacement.clone();
        let tx = self.bg_tx.clone();
        let wake = self.repaint_wake.clone();
        let spawned = thread::Builder::new()
            .name("sodamd-folder-replace".into())
            .spawn(move || {
                let outcome = run_replace(ReplaceJob {
                    job,
                    query,
                    replacement,
                    hits,
                    selected,
                    fingerprints,
                    dirty,
                    backup_dir,
                });
                send_result(&tx, &wake, BackgroundResult::FolderReplaceApplied(outcome));
            });
        if let Err(error) = spawned {
            self.search.busy = Busy::Idle;
            self.search.status = Some(error.to_string());
        }
    }

    /// Restores the backups written by the latest replacement.
    pub(crate) fn start_undo(&mut self) {
        if self.search.busy != Busy::Idle || self.search.backups.is_empty() {
            return;
        }
        let job = self.search.job.wrapping_add(1);
        self.search.job = job;
        self.search.busy = Busy::Undoing;
        self.search.status = None;
        self.search.problems.clear();
        let entries = self.search.backups.clone();
        let tx = self.bg_tx.clone();
        let wake = self.repaint_wake.clone();
        let spawned = thread::Builder::new()
            .name("sodamd-folder-undo".into())
            .spawn(move || {
                let outcome = run_undo(job, entries);
                send_result(&tx, &wake, BackgroundResult::FolderReplaceUndone(outcome));
            });
        if let Err(error) = spawned {
            self.search.busy = Busy::Idle;
            self.search.status = Some(error.to_string());
        }
    }

    /// Applies a finished replacement and queues clean tabs for reload.
    pub(crate) fn apply_replace_outcome(&mut self, outcome: ReplaceOutcome) {
        if outcome.job != self.search.job || self.search.busy != Busy::Replacing {
            return;
        }
        self.search.busy = Busy::Idle;
        let s = strings(self.lang);
        self.search.status = Some(if outcome.skipped == 0 && outcome.failed == 0 {
            s.replace_done(outcome.replaced.len(), outcome.replaced_hits)
        } else {
            s.replace_partial(
                outcome.replaced.len(),
                outcome.replaced_hits,
                outcome.skipped,
                outcome.failed,
            )
        });
        self.search.problems = outcome.problems;
        self.search.backups = outcome.backups;
        self.search.backups_dir = Some(outcome.backup_dir);
        for (path, _) in outcome.replaced {
            self.search.refresh_paths.push(path);
        }
        self.run_search();
    }

    /// Applies a finished undo and queues clean tabs for reload.
    pub(crate) fn apply_replace_undo(&mut self, outcome: UndoOutcome) {
        if outcome.job != self.search.job || self.search.busy != Busy::Undoing {
            return;
        }
        self.search.busy = Busy::Idle;
        self.search.backups = outcome.remaining_backups;
        self.search.problems = outcome.problems;
        self.search.status = Some(strings(self.lang).replace_undo_done(
            outcome.restored,
            outcome.skipped,
            outcome.failed,
        ));
        for path in outcome.restored_paths {
            self.search.refresh_paths.push(path);
        }
        self.run_search();
    }

    /// Reloads open, clean tabs whose files were replaced or restored.
    pub(crate) fn refresh_replace_tabs(&mut self, ctx: &egui::Context) {
        let paths = std::mem::take(&mut self.search.refresh_paths);
        if paths.is_empty() {
            return;
        }
        let indices: Vec<usize> =
            self.tabs
                .iter()
                .enumerate()
                .filter(|(_, tab)| {
                    !tab.is_dirty()
                        && tab.path.as_deref().is_some_and(|path| {
                            paths.iter().any(|changed| same_path(changed, path))
                        })
                })
                .map(|(index, _)| index)
                .collect();
        for index in indices {
            let _ = self.reload(index, ctx);
        }
    }

    /// The folder-wide search window: preview, selective replacement, undo.
    pub(crate) fn folder_search(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        if !self.search.open {
            return;
        }
        let s = strings(self.lang);
        let folder = self.folder.clone();
        let focus = std::mem::take(&mut self.search.focus);
        let focus_replacement = std::mem::take(&mut self.search.focus_replacement);
        let outcome = replace_dialog(
            ctx,
            tokens,
            s,
            &mut self.search,
            folder.as_deref(),
            focus,
            focus_replacement,
        );
        if outcome.close || ctx.input(|input| input.key_pressed(Key::Escape)) {
            self.search.open = false;
        }
        if outcome.run_search {
            self.run_search();
        }
        if let Some((path, line)) = outcome.open {
            self.search.open = false;
            self.open_file(path.clone());
            let plain = tabs::plain(&path);
            if self.active_tab().and_then(|tab| tab.path.as_deref()) == Some(plain.as_path()) {
                self.jump = Some(editor::Jump::Line(line));
            }
        }
        if outcome.preview {
            self.start_preview();
        }
        if outcome.replace_selected {
            self.start_replace(false);
        }
        if outcome.replace_all {
            self.start_replace(true);
        }
        if outcome.undo {
            self.start_undo();
        }
    }
}
