//! Scripted editing traces shared by page and segmented-view tests.
//!
//! These tests drive the real `Shell::shortcuts` + `editor::show` frame order
//! on a headless egui context and record the document-visible state after each
//! event. They are the safety net for unifying the two editing surfaces.

use std::ops::Range;

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, Vec2};
use sodamd_theme::Tokens;

use crate::{Shell, TextCommand, editor, fonts, style};

#[derive(Clone, Copy, Debug)]
struct PageSpec {
    mode: editor::EditMode,
    source: bool,
    readonly: bool,
    virtualize: bool,
}

impl PageSpec {
    fn page() -> Self {
        Self {
            mode: editor::EditMode::Page,
            source: false,
            readonly: false,
            virtualize: true,
        }
    }

    fn segmented() -> Self {
        Self {
            mode: editor::EditMode::Segmented,
            source: false,
            readonly: false,
            virtualize: true,
        }
    }

    fn build(self) -> editor::Page {
        editor::Page {
            mode: self.mode,
            source: self.source,
            readonly: self.readonly,
            virtualize: self.virtualize,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    text: String,
    selection: Range<usize>,
    history: (bool, bool),
    text_focus: bool,
    editor_focus: bool,
    has_selection_rect: bool,
    has_caret_rect: bool,
}

struct Harness {
    ctx: egui::Context,
    shell: Shell,
    id: egui::Id,
    images: editor::images::Images,
    spec: PageSpec,
}

impl Harness {
    fn new(id: u64, text: &str, spec: PageSpec) -> Self {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        style::install(&ctx);
        let mut shell = Shell::blank(sodamd_config::Preferences::default());
        let mut tab = crate::Tab::new(id);
        tab.text = text.to_owned();
        shell.tabs.push(tab);
        shell.active = Some(0);
        Self {
            ctx,
            shell,
            id: editor::edit_id(id),
            images: editor::images::Images::default(),
            spec,
        }
    }

    fn select(&mut self, range: Range<usize>, focus: bool) {
        editor::select_chars(&self.ctx, self.id, range, focus);
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.frame_with(events, |_, _| {})
    }

    fn frame_with(
        &mut self,
        events: Vec<Event>,
        before: impl FnOnce(&egui::Context, &mut Shell),
    ) -> egui::FullOutput {
        let tokens = Tokens::light();
        let mut input = egui::RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 720.0))),
            ..Default::default()
        };
        self.shell
            .filter_ime_input(&mut input.events, input.focused);
        let page = self.spec.build();
        let ctx = self.ctx.clone();
        let shell = &mut self.shell;
        let images = &mut self.images;
        let mut before = Some(before);
        ctx.run(input, |ctx| {
            if let Some(before) = before.take() {
                before(ctx, shell);
            }
            shell.shortcuts(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                editor::show(ui, &mut shell.tabs[0], &tokens, 16.0, &page, images);
            });
        })
    }

    fn snapshot(&self) -> Snapshot {
        let tab = &self.shell.tabs[0];
        Snapshot {
            text: tab.text.clone(),
            selection: editor::selection(&self.ctx, self.id),
            history: editor::history_available(&self.ctx, self.id, &tab.text),
            text_focus: editor::has_text_focus(&self.ctx, self.id),
            editor_focus: editor::has_editor_focus(&self.ctx, self.id),
            has_selection_rect: tab.selection_rect.is_some(),
            has_caret_rect: tab.caret_rect.is_some(),
        }
    }

    fn is_segmented(&self) -> bool {
        editor::is_segmented(&self.ctx, self.id)
    }
}

fn ctrl(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }
}

fn key_with(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn painted_char_pos(output: &egui::FullOutput, needle: &str, local: usize) -> Option<Pos2> {
    fn walk(shape: &egui::Shape, needle: &str, local: usize, found: &mut Option<Pos2>) {
        match shape {
            egui::Shape::Text(text) => {
                if found.is_none()
                    && let Some(at) = text.galley.text().find(needle)
                {
                    let base = text.galley.text()[..at].chars().count() + local;
                    let rect = text
                        .galley
                        .pos_from_ccursor(eframe::egui::text::CCursor::new(base))
                        .translate(text.pos.to_vec2());
                    *found = Some(rect.center());
                }
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    walk(shape, needle, local, found);
                }
            }
            _ => {}
        }
    }
    let mut found = None;
    for clipped in &output.shapes {
        walk(&clipped.shape, needle, local, &mut found);
    }
    found
}

#[test]
fn select_all_spans_blocks_and_typing_replaces_it() {
    let mut harness = Harness::new(411, "alpha\n\nbeta", PageSpec::segmented());
    harness.select(5..5, true);
    harness.frame(vec![]);
    harness.frame(vec![]);
    harness.frame(vec![ctrl(Key::A)]);
    let selected = harness.snapshot();
    assert_eq!(selected.selection, 0..11);
    assert!(selected.has_selection_rect, "cross selection is painted");
    assert!(editor::cross_selection(&harness.ctx, harness.id).is_some());

    harness.frame(vec![Event::Text("X".into())]);
    assert_eq!(harness.shell.tabs[0].text, "X");
    assert!(editor::cross_selection(&harness.ctx, harness.id).is_none());
}

#[test]
fn cross_block_selection_can_be_formatted_and_undone() {
    let mut harness = Harness::new(417, "alpha\n\nbeta", PageSpec::segmented());
    harness.select(0..0, true);
    harness.frame(vec![]);
    harness.frame(vec![]);
    harness.frame(vec![ctrl(Key::A)]);
    harness
        .shell
        .apply_command(&harness.ctx, TextCommand::Wrap("**", "**"));
    harness.frame(vec![]);
    assert_eq!(harness.shell.tabs[0].text, "**alpha\n\nbeta**");
    harness.frame(vec![ctrl(Key::Z)]);
    assert_eq!(harness.shell.tabs[0].text, "alpha\n\nbeta");
}

#[test]
fn deleting_or_cutting_a_cross_block_selection_removes_all_of_it() {
    let mut harness = Harness::new(412, "alpha\n\nbeta", PageSpec::segmented());
    harness.select(0..0, true);
    harness.frame(vec![]);
    harness.frame(vec![]);
    harness.frame(vec![ctrl(Key::A)]);
    harness.frame(vec![key_with(Key::Backspace, Modifiers::NONE)]);
    assert_eq!(harness.shell.tabs[0].text, "");

    let mut harness = Harness::new(413, "alpha\n\nbeta", PageSpec::segmented());
    harness.select(0..0, true);
    harness.frame(vec![]);
    harness.frame(vec![]);
    harness.frame(vec![ctrl(Key::A)]);
    harness.frame(vec![ctrl(Key::X)]);
    assert_eq!(harness.shell.tabs[0].text, "");
}

#[test]
fn shift_right_extends_selection_across_block_boundary() {
    let mut harness = Harness::new(414, "alpha\n\nbeta", PageSpec::segmented());
    // Start inside the first block, then keep Shift+Right through its end so
    // the third press extends the selection into the next block.
    harness.select(6..6, true);
    harness.frame(vec![]);
    harness.frame(vec![]);
    for _ in 0..3 {
        harness.frame(vec![key_with(Key::ArrowRight, Modifiers::SHIFT)]);
    }
    let selected = harness.snapshot();
    assert_eq!(selected.selection, 6..8);
    assert!(editor::cross_selection(&harness.ctx, harness.id).is_some());
    assert_eq!(harness.shell.tabs[0].text, "alpha\n\nbeta");
}

#[test]
fn mouse_drag_selects_across_block_boundary() {
    let mut harness = Harness::new(416, "alpha\n\nbeta", PageSpec::segmented());
    harness.select(1..1, true);
    harness.frame(vec![]);
    harness.frame(vec![]);
    let output = harness.frame(vec![]);
    let start = painted_char_pos(&output, "alpha", 2).expect("alpha is painted");
    let end = painted_char_pos(&output, "beta", 2).expect("beta is painted");
    let press = Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    harness.frame(vec![press]);
    harness.frame(vec![Event::PointerMoved(end)]);
    harness.frame(vec![Event::PointerButton {
        pos: end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);
    harness.frame(vec![]);
    let selected = harness.snapshot();
    assert!(
        selected.selection.start <= 2 && selected.selection.end >= 9,
        "drag selection crossed blocks: {:?}",
        selected.selection
    );
    assert!(editor::cross_selection(&harness.ctx, harness.id).is_some());
}

#[test]
fn mode_seam_forces_each_surface() {
    let table = "| a | b |\n| - | - |\n| c | d |";
    let mut harness = Harness::new(301, table, PageSpec::page());
    harness.frame(vec![]);
    assert!(!harness.is_segmented(), "Page must ignore tables");

    let mut harness = Harness::new(302, "plain text", PageSpec::segmented());
    harness.frame(vec![]);
    assert!(
        harness.is_segmented(),
        "Segmented must not wait for a table"
    );
}

#[test]
fn typing_a_character_matches_between_page_and_segmented() {
    let mut traces = Vec::new();
    for (id, spec) in [(311, PageSpec::page()), (312, PageSpec::segmented())] {
        let mut harness = Harness::new(id, "alpha\n\nbeta", spec);
        let end = harness.shell.tabs[0].text.chars().count();
        harness.select(end..end, true);
        harness.frame(vec![]);
        harness.frame(vec![Event::Text("!".into())]);
        traces.push(harness.snapshot());
    }
    assert_eq!(traces[0].text, "alpha\n\nbeta!");
    assert_eq!(traces[0].text, traces[1].text);
    assert_eq!(traces[0].selection, traces[1].selection);
    assert_eq!(traces[0].history, traces[1].history);
}

#[test]
fn external_format_command_is_undoable_from_both_surfaces() {
    for (id, spec) in [(321, PageSpec::page()), (322, PageSpec::segmented())] {
        let mut harness = Harness::new(id, "hello\n", spec);
        harness.select(0..5, true);
        harness.frame(vec![]);
        harness.frame(vec![]);
        harness
            .shell
            .apply_command(&harness.ctx, TextCommand::Wrap("**", "**"));
        harness.frame(vec![]);
        assert_eq!(harness.shell.tabs[0].text, "**hello**\n");

        harness.frame(vec![ctrl(Key::Z)]);
        assert_eq!(harness.shell.tabs[0].text, "hello\n");
        harness.frame(vec![ctrl(Key::Y)]);
        assert_eq!(harness.shell.tabs[0].text, "**hello**\n");
    }
}

#[test]
fn external_edit_helper_bumps_revision_once_and_sets_selection() {
    let ctx = egui::Context::default();
    fonts::install(&ctx);
    style::install(&ctx);
    let mut tab = crate::Tab::new(401);
    tab.text = "ab".to_owned();
    let id = editor::edit_id(tab.id);
    let before_revision = tab.revision;
    editor::commit_external_edit(&ctx, &mut tab, "abc".to_owned(), 3..3);
    assert_eq!(tab.text, "abc");
    assert_eq!(tab.revision, before_revision + 1);
    assert!(tab.is_dirty());
    assert_eq!(editor::selection(&ctx, id), 3..3);
}

#[test]
fn enter_continues_a_list_in_a_segmented_document() {
    let text = "| A | B |\n| - | - |\n| 1 | 2 |\n\n- item";
    let mut harness = Harness::new(351, text, PageSpec::segmented());
    let end = harness.shell.tabs[0].text.chars().count();
    harness.select(end..end, true);
    harness.frame(vec![]);
    harness.frame(vec![]);
    assert!(harness.is_segmented());
    harness.frame(vec![Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(harness.shell.tabs[0].text, format!("{text}\n- "));
}

#[test]
fn leaving_segmented_view_drops_stale_document_history() {
    let mut harness = Harness::new(341, "alpha\n\nbeta", PageSpec::segmented());
    let end = harness.shell.tabs[0].text.chars().count();
    harness.select(end..end, true);
    harness.frame(vec![]);
    harness.frame(vec![Event::Text("!".into())]);
    assert!(harness.snapshot().history.0, "typing leaves an undo step");
    assert!(harness.is_segmented());

    harness.spec.source = true;
    harness.frame(vec![]);
    assert!(!harness.is_segmented());
    harness.spec.source = false;
    harness.frame(vec![]);
    assert!(harness.is_segmented());
    assert!(
        !harness.snapshot().history.0,
        "stale segmented history must not survive a source-mode round trip"
    );
}

#[test]
fn cjk_text_and_selection_survive_both_surfaces() {
    for (id, spec) in [(331, PageSpec::page()), (332, PageSpec::segmented())] {
        let mut harness = Harness::new(id, "中文 **加粗**", spec);
        let end = harness.shell.tabs[0].text.chars().count();
        harness.select(end..end, true);
        harness.frame(vec![]);
        harness.frame(vec![Event::Text("结束".into())]);
        assert_eq!(harness.shell.tabs[0].text, "中文 **加粗**结束");
        let snap = harness.snapshot();
        assert_eq!(snap.selection, end + 2..end + 2);
        assert_eq!(snap.history, (true, false));
    }
}
