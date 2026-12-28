//! Document-level undo/redo for segmented editor widgets.
//!
//! Each step is a byte-range delta with the document-character selections on
//! either side, so a widget rebuilt from the document every frame can still
//! undo across segments and table cells. The stack is bounded to match egui's
//! per-widget undo bound.

use std::ops::Range;

/// Selects per-tab document history, matching egui's per-widget bound.
const MAX_DOCUMENT_HISTORY: usize = 100;

/// One document-level edit: `removed` at byte range `start..end` was replaced
/// by `inserted`, with the document-char selection on either side.
#[derive(Clone, Debug)]
struct DocumentEdit {
    start: usize,
    removed: String,
    inserted: String,
    before: Range<usize>,
    after: Range<usize>,
}

/// Undo and redo stacks for one document.
#[derive(Clone, Debug, Default)]
pub(super) struct DocumentHistory {
    undo: Vec<DocumentEdit>,
    redo: Vec<DocumentEdit>,
}

impl DocumentHistory {
    fn push(&mut self, edit: DocumentEdit) {
        self.undo.push(edit);
        if self.undo.len() > MAX_DOCUMENT_HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Records a whole-document text change (external rewrite) as one step.
    pub(super) fn record_text_change(
        &mut self,
        before_text: &str,
        before_selection: Range<usize>,
        after_text: &str,
        after_selection: Range<usize>,
    ) {
        if before_text == after_text {
            return;
        }
        let mut prefix = 0;
        for (a, b) in before_text.chars().zip(after_text.chars()) {
            if a == b {
                prefix += a.len_utf8();
            } else {
                break;
            }
        }
        let mut suffix = 0;
        for (a, b) in before_text[prefix..]
            .chars()
            .rev()
            .zip(after_text[prefix..].chars().rev())
        {
            if a == b {
                suffix += a.len_utf8();
            } else {
                break;
            }
        }
        let before_end = before_text.len() - suffix;
        let after_end = after_text.len() - suffix;
        self.push(DocumentEdit {
            start: prefix,
            removed: before_text[prefix..before_end].to_owned(),
            inserted: after_text[prefix..after_end].to_owned(),
            before: before_selection,
            after: after_selection,
        });
    }

    /// Records non-overlapping source replacements as one step.
    pub(super) fn record_replacements(
        &mut self,
        text: &str,
        replacements: &[(Range<usize>, String)],
        before_selection: Range<usize>,
        after_selection: Range<usize>,
    ) {
        if replacements.is_empty() {
            return;
        }
        let mut sorted: Vec<&(Range<usize>, String)> = replacements.iter().collect();
        sorted.sort_by_key(|(range, _)| range.start);
        let Some(first) = sorted.first() else {
            return;
        };
        let Some(last) = sorted.last() else {
            return;
        };
        let (start, end) = (first.0.start, last.0.end);
        if start > end
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            return;
        }
        let mut inserted = String::new();
        let mut at = start;
        for entry in &sorted {
            let (range, new_text) = *entry;
            if range.start < at
                || range.end > end
                || range.start > range.end
                || text.get(range.clone()).is_none()
            {
                return;
            }
            inserted.push_str(&text[at..range.start]);
            inserted.push_str(new_text);
            at = range.end;
        }
        inserted.push_str(&text[at..end]);
        let removed = text[start..end].to_owned();
        if removed == inserted {
            return;
        }
        self.push(DocumentEdit {
            start,
            removed,
            inserted,
            before: before_selection,
            after: after_selection,
        });
    }

    /// Whether undo or redo has a step.
    pub(super) fn available(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    /// Stack lengths, used to key the Edit menu's cached availability.
    pub(super) fn lengths(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    /// Applies one undo or redo step to `text`, returning the restored
    /// document selection. Leaves the stacks consistent with the restored text.
    pub(super) fn step(&mut self, text: &mut String, redo: bool) -> Option<Range<usize>> {
        let edit = if redo {
            self.redo.last()?.clone()
        } else {
            self.undo.last()?.clone()
        };
        let (range, replacement, selection) = if redo {
            let end = edit.start.checked_add(edit.removed.len())?;
            if text.get(edit.start..end)? != edit.removed {
                return None;
            }
            (edit.start..end, edit.inserted.clone(), edit.after.clone())
        } else {
            let end = edit.start.checked_add(edit.inserted.len())?;
            if text.get(edit.start..end)? != edit.inserted {
                return None;
            }
            (edit.start..end, edit.removed.clone(), edit.before.clone())
        };
        text.replace_range(range, &replacement);
        if redo {
            self.redo.pop();
            self.undo.push(edit);
        } else {
            self.undo.pop();
            self.redo.push(edit);
        }
        Some(selection)
    }
}

#[cfg(test)]
mod tests {
    use super::DocumentHistory;

    #[test]
    fn text_change_steps_undo_and_redo_with_selections() {
        let mut history = DocumentHistory::default();
        let mut text = "hello!".to_string();
        history.record_text_change("hello", 5..5, "hello!", 6..6);
        assert_eq!(history.available(), (true, false));
        assert_eq!(history.step(&mut text, false), Some(5..5));
        assert_eq!(text, "hello");
        assert_eq!(history.available(), (false, true));
        assert_eq!(history.step(&mut text, true), Some(6..6));
        assert_eq!(text, "hello!");
    }

    #[test]
    fn a_new_edit_clears_redo_and_the_stack_is_bounded() {
        let mut history = DocumentHistory::default();
        let mut text = String::new();
        for index in 0..120 {
            let before = text.clone();
            text.push('x');
            history.record_text_change(&before, index..index, &text, index + 1..index + 1);
        }
        assert_eq!(history.lengths(), (100, 0));
        assert!(history.step(&mut text, false).is_some());
        assert_eq!(history.available(), (true, true));
        let before = text.clone();
        text.push('y');
        history.record_text_change(
            &before,
            text.len() - 1..text.len() - 1,
            &text,
            text.len()..text.len(),
        );
        assert_eq!(history.available(), (true, false));
    }
}
