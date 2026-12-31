//! The editable page: a document's text on the centered content column.
//!
//! Text editing, cursor, selection, IME and undo come from egui's
//! `TextEdit`; this module configures it (fonts, tokens, per-tab scroll and
//! focus) and feeds it the token layout.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui::TextBuffer;
use eframe::egui::text::{CCursor, LayoutJob};
use eframe::egui::text_selection::CCursorRange;
use eframe::egui::widgets::text_edit::TextEditState;
use eframe::egui::{
    self, Align, Color32, FontFamily, FontId, Frame, Galley, Layout, Margin, Pos2, Rect, Stroke,
    TextEdit, Ui, UiBuilder, Vec2,
};
use sodamd_theme::Tokens;

use super::images::Images;
use super::table_grid::{self, EditorState};
use super::{decorations, layout, markdown, math, syntax};
use crate::commands::table_model;
use crate::style;
use crate::tabs::Tab;
use crate::tex::service::TexService;

/// The widget id of a tab's text, stable while the tab lives.
pub fn edit_id(tab_id: u64) -> egui::Id {
    egui::Id::new(("editor", tab_id))
}

/// Where the page moves the caret to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Jump {
    /// The start of a 0-based line.
    Line(usize),
    /// A byte range to select and scroll to.
    Range(Range<usize>),
}

/// Search matches to highlight over the text, and which one is current.
pub struct Found {
    pub matches: Vec<Range<usize>>,
    pub current: Option<usize>,
}

/// Everything a page shows besides the text itself.
#[derive(Default)]
pub struct Page {
    /// Where to move the caret before drawing.
    pub jump: Option<Jump>,
    /// The find bar's matches to highlight.
    pub found: Option<Found>,
    /// Show the Markdown source instead of the styled text.
    pub source: bool,
    /// Fade every line but the caret's.
    pub focus: bool,
    /// Keep the caret's line in the middle of the view.
    pub typewriter: bool,
    /// Show the text but refuse edits; selection and copying still work.
    pub readonly: bool,
    /// Skip laying out segments and tables far outside the scroll viewport.
    pub virtualize: bool,
    /// Keep the sheet's restored scroll offset instead of scrolling a restored
    /// caret or focused segment into view on the first frame.
    pub restore_scroll: bool,
    /// UI language for inline editor controls (code copy button, table toolbar).
    pub lang: crate::Lang,
}

/// Draws the document on the page column: at most `content_max_width` wide,
/// centered, scrolled vertically. `page` moves the caret, highlights the find
/// bar's matches and switches to source mode; images are decoded and kept by
/// `images`.
pub fn show(
    ui: &mut Ui,
    tab: &mut Tab,
    tokens: &Tokens,
    font_size: f32,
    page: &Page,
    images: &mut Images,
    tex: &mut TexService,
) {
    let layout = &tokens.layout;
    let available = ui.available_size();
    let column = available.x.min(layout.content_max_width);
    let left = ui.min_rect().left() + (available.x - column) / 2.0;
    let padding = page_padding(available, tokens);
    ui.scope_builder(
        UiBuilder::new()
            .id_salt("page")
            .max_rect(Rect::from_min_size(
                egui::pos2(left, ui.min_rect().top()),
                egui::vec2(column, available.y),
            ))
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            Frame::none().inner_margin(padding).show(ui, |ui| {
                text_view(ui, tab, tokens, font_size, page, images, tex);
            });
        },
    );
}

/// The spacing around the text for a page whose sheet is `available` big.
///
/// Wide pages keep the layout tokens. Below `content_max_width` the side
/// padding eases to `space_xl` so narrow windows, with or without
/// the sidebar open, give the extra width to the text instead of the margins.
/// Short windows do the same vertically: they keep about six body lines of
/// viewing room in place of a tall page's generous top and bottom rest.
pub fn page_padding(available: Vec2, tokens: &Tokens) -> Margin {
    let (layout, control) = (&tokens.layout, &tokens.control);
    let side = egui::remap_clamp(
        available.x,
        layout.content_max_width * 0.5..=layout.content_max_width,
        control.space_xl..=layout.content_pad_x,
    )
    .min((available.x - 2.0).max(0.0) / 2.0);
    let line = tokens.typography.body * tokens.typography.line_height_body;
    let rest = layout.content_pad_top + layout.content_pad_bottom;
    let air = egui::remap_clamp(
        available.y,
        (rest + 6.0 * line)..=(rest + 14.0 * line),
        0.0..=1.0,
    );
    Margin {
        left: side,
        right: side,
        top: egui::lerp(control.space_xl..=layout.content_pad_top, air),
        bottom: egui::lerp((control.space_xl * 2.0)..=layout.content_pad_bottom, air),
    }
}

fn parse_spans(text: &str, source_mode: bool) -> Vec<markdown::Span> {
    if source_mode {
        Vec::new()
    } else {
        syntax::highlight(text, markdown::spans(text))
    }
}

#[derive(Clone)]
struct CachedSpans {
    revision: u64,
    source_mode: bool,
    spans: Arc<Vec<markdown::Span>>,
    links: Arc<Vec<markdown::Link>>,
}

/// Parsed Markdown of one virtual item, with offsets local to that item.
struct ItemParse {
    front_matter: bool,
    text: Box<str>,
    spans: Vec<markdown::Span>,
    links: Vec<markdown::Link>,
}

/// Content-addressed parse results of the current document's items. Blocks
/// that were not edited keep their parse (and syntax colouring) across
/// revisions; exact text comparison keeps hash collisions harmless.
#[derive(Default)]
struct ItemParseCache {
    source_mode: bool,
    by_hash: HashMap<u64, Vec<Arc<ItemParse>>>,
}

fn parse_document_incrementally(
    text: &str,
    items: &[VirtualItem],
    source_mode: bool,
    cache: &mut ItemParseCache,
) -> (Vec<markdown::Span>, Vec<markdown::Link>) {
    if cache.source_mode != source_mode {
        cache.by_hash.clear();
        cache.source_mode = source_mode;
    }
    let mut current: HashMap<u64, Vec<Arc<ItemParse>>> = HashMap::with_capacity(items.len());
    let mut spans = Vec::new();
    let mut links = Vec::new();
    for item in items {
        let slice = &text[item.range.clone()];
        let front_matter = item.range.start == 0;
        let hash = fnv_bytes(FNV_OFFSET, slice.as_bytes());
        let find = |entries: &HashMap<u64, Vec<Arc<ItemParse>>>| {
            entries.get(&hash).and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| {
                        entry.front_matter == front_matter && entry.text.as_ref() == slice
                    })
                    .cloned()
            })
        };
        let entry = find(&cache.by_hash)
            .or_else(|| find(&current))
            .unwrap_or_else(|| {
                let spans = if source_mode {
                    Vec::new()
                } else {
                    syntax::highlight(slice, markdown::spans_fragment(slice, front_matter))
                };
                Arc::new(ItemParse {
                    front_matter,
                    text: slice.into(),
                    spans,
                    links: markdown::links_fragment(slice, front_matter),
                })
            });
        let offset = item.range.start;
        spans.extend(entry.spans.iter().map(|span| markdown::Span {
            range: offset + span.range.start..offset + span.range.end,
            style: span.style,
        }));
        links.extend(entry.links.iter().map(|link| markdown::Link {
            source: offset + link.source.start..offset + link.source.end,
            text: offset + link.text.start..offset + link.text.end,
            target: link.target.clone(),
        }));
        let slot = current.entry(hash).or_default();
        if !slot.iter().any(|existing| Arc::ptr_eq(existing, &entry)) {
            slot.push(entry);
        }
    }
    cache.by_hash = current;
    (spans, links)
}

/// Splits a whole-document parse into the per-item cache so the first edit
/// already hits cached spans instead of reparsing every unchanged block.
fn seed_item_cache(
    text: &str,
    items: &[VirtualItem],
    source_mode: bool,
    spans: &[markdown::Span],
    links: &[markdown::Link],
    cache: &mut ItemParseCache,
) -> bool {
    if cache.source_mode != source_mode {
        cache.by_hash.clear();
        cache.source_mode = source_mode;
    }
    let mut current: HashMap<u64, Vec<Arc<ItemParse>>> = HashMap::with_capacity(items.len());
    let mut span_index = 0;
    let mut link_index = 0;
    for item in items {
        let start = item.range.start;
        let end = item.range.end;
        let span_start = span_index;
        while span_index < spans.len() && spans[span_index].range.start < end {
            let range = &spans[span_index].range;
            if range.start < start || range.end > end {
                return false;
            }
            span_index += 1;
        }
        let link_start = link_index;
        while link_index < links.len() && links[link_index].source.start < end {
            let link = &links[link_index];
            if link.source.start < start
                || link.source.end > end
                || link.text.start < start
                || link.text.end > end
            {
                return false;
            }
            link_index += 1;
        }
        let slice = &text[item.range.clone()];
        let front_matter = start == 0;
        let hash = fnv_bytes(FNV_OFFSET, slice.as_bytes());
        let slot = current.entry(hash).or_default();
        if slot
            .iter()
            .any(|entry| entry.front_matter == front_matter && entry.text.as_ref() == slice)
        {
            continue;
        }
        let spans = spans[span_start..span_index]
            .iter()
            .map(|span| markdown::Span {
                range: span.range.start - start..span.range.end - start,
                style: span.style,
            })
            .collect();
        let links = links[link_start..link_index]
            .iter()
            .map(|link| markdown::Link {
                source: link.source.start - start..link.source.end - start,
                text: link.text.start - start..link.text.end - start,
                target: link.target.clone(),
            })
            .collect();
        slot.push(Arc::new(ItemParse {
            front_matter,
            text: slice.into(),
            spans,
            links,
        }));
    }
    if span_index != spans.len() || link_index != links.len() {
        return false;
    }
    cache.by_hash = current;
    true
}

/// Whether per-item parsing is guaranteed equivalent to parsing the whole
/// buffer. Reference/footnote definitions span blocks, and block segmentation
/// attaches a following top-level indented code block's leading whitespace to
/// the previous item, which would turn it into ordinary text in isolation.
fn incremental_parse_eligible(text: &str, items: &[VirtualItem]) -> bool {
    if markdown::has_reference_definitions(text) {
        return false;
    }
    !items.windows(2).any(|pair| {
        let previous = &text[pair[0].range.clone()];
        let next = &text[pair[1].range.clone()];
        !next.is_empty() && trailing_indent_columns(previous) >= 4
    })
}

/// Display columns of a trailing whitespace-only partial line, or zero when
/// the text ends with content or a line break.
fn trailing_indent_columns(text: &str) -> usize {
    let tail = text.rsplit(['\n', '\r']).next().unwrap_or(text);
    let mut columns = 0usize;
    for byte in tail.bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns = (columns / 4 + 1) * 4,
            _ => return 0,
        }
    }
    columns
}

/// Parsing depends only on the buffer, not on caret, width or theme. Keeping
/// it in egui memory avoids a full scan for every frame and layouter call.
fn document_spans(
    ctx: &egui::Context,
    id: egui::Id,
    tab: &Tab,
    scan: &DocumentScan,
    source_mode: bool,
) -> Arc<CachedSpans> {
    let cache_id = id.with("markdown-spans");
    let cached = ctx.data(|data| data.get_temp::<Arc<CachedSpans>>(cache_id));
    if let Some(cached) = cached
        && cached.revision == tab.revision
        && cached.source_mode == source_mode
    {
        return cached;
    }
    let (spans, links) = if incremental_parse_eligible(&tab.text, &scan.items) {
        let cache_id = id.with("item-parse-cache");
        let cache = ctx
            .data(|data| data.get_temp::<Arc<Mutex<ItemParseCache>>>(cache_id))
            .unwrap_or_else(|| Arc::new(Mutex::new(ItemParseCache::default())));
        let parsed = {
            let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
            if cache.by_hash.is_empty() || cache.source_mode != source_mode {
                let spans = parse_spans(&tab.text, source_mode);
                let links = markdown::links(&tab.text);
                seed_item_cache(
                    &tab.text,
                    &scan.items,
                    source_mode,
                    &spans,
                    &links,
                    &mut cache,
                );
                (spans, links)
            } else {
                parse_document_incrementally(&tab.text, &scan.items, source_mode, &mut cache)
            }
        };
        ctx.data_mut(|data| data.insert_temp(cache_id, cache));
        parsed
    } else {
        (
            parse_spans(&tab.text, source_mode),
            markdown::links(&tab.text),
        )
    };
    let parsed = Arc::new(CachedSpans {
        revision: tab.revision,
        source_mode,
        spans: Arc::new(spans),
        links: Arc::new(links),
    });
    ctx.data_mut(|data| data.insert_temp(cache_id, parsed.clone()));
    parsed
}

/// Document shape cached per revision: tables, non-table segments and the
/// virtual item list. Building them parses/scans the whole buffer, so they
/// must not be rebuilt on every scroll or cursor frame.
#[derive(Clone)]
struct DocumentScan {
    revision: u64,
    tables: Arc<Vec<table_model::TableBlock>>,
    items: Arc<Vec<VirtualItem>>,
}

fn document_scan(ctx: &egui::Context, id: egui::Id, tab: &Tab) -> Arc<DocumentScan> {
    let cache_id = id.with("document-scan");
    if let Some(cached) = ctx.data(|data| data.get_temp::<Arc<DocumentScan>>(cache_id))
        && cached.revision == tab.revision
    {
        return cached;
    }
    let tables = table_model::tables(&tab.text);
    let ranges = block_segments(&tab.text, &tables);
    let items = virtual_items(&tab.text, &ranges, &tables);
    let scan = Arc::new(DocumentScan {
        revision: tab.revision,
        tables: Arc::new(tables),
        items: Arc::new(items),
    });
    ctx.data_mut(|data| data.insert_temp(cache_id, scan.clone()));
    scan
}

/// The openable link for a click at `char_index` in a widget's buffer.
///
/// `at` resolves one character boundary to the link covering it. A press on
/// the right half of a label's last glyph makes egui report the boundary just
/// past the label, where no link starts, so the character before it is tried
/// too. Relative targets and schemes [`markdown::openable`] rejects are not
/// followed, and do not fall back to a neighbouring link.
fn link_to_open(
    char_index: usize,
    at: impl Fn(usize) -> Option<markdown::Link>,
) -> Option<markdown::Link> {
    at(char_index)
        .or_else(|| char_index.checked_sub(1).and_then(at))
        .filter(|link| markdown::openable(&link.target))
}

/// The link under `pointer`, if it lands on the drawn text of a `TextEdit`
/// and inside an openable link label.
#[cfg(test)]
fn link_under_pointer(
    pointer: Pos2,
    galley: &Galley,
    galley_pos: Pos2,
    at: impl Fn(usize) -> Option<markdown::Link>,
) -> Option<markdown::Link> {
    if !galley
        .rect
        .translate(galley_pos.to_vec2())
        .contains(pointer)
    {
        return None;
    }
    let index = galley.cursor_from_pos(pointer - galley_pos).ccursor.index;
    link_to_open(index, at)
}

/// Resolves the openable link under `char_index_pos` along with its local
/// character range inside the displayed buffer (`global` narrows to a segment).
fn hovered_link_span(
    text: &str,
    links: &[markdown::Link],
    global: Option<&Range<usize>>,
    char_index_pos: usize,
) -> Option<(markdown::Link, Range<usize>)> {
    let (slice, offset) = match global {
        Some(range) => (text.get(range.clone())?, range.start),
        None => (text, 0),
    };
    let slice_end = offset + slice.len();
    let link = link_to_open(char_index_pos, |index| {
        markdown::link_at_in(links, offset + byte_at(slice, index))
    })?;
    let local_start_byte = link.text.start.max(offset) - offset;
    let local_end_byte = link.text.end.min(slice_end) - offset;
    let start = char_index(slice, local_start_byte);
    let end = start + slice.get(local_start_byte..local_end_byte)?.chars().count();
    Some((link, start..end))
}

/// Opens the link under a Ctrl/Cmd+click on a `TextEdit` output, on read-only
/// pages too. Plain clicks are left to the widget's caret and selection.
/// Hovering a link draws a subtle underline beneath its rendered characters.
fn open_clicked_link(
    ui: &Ui,
    response: &egui::Response,
    galley: &Galley,
    galley_pos: Pos2,
    resolve: impl Fn(usize) -> Option<(markdown::Link, Range<usize>)>,
) {
    if let Some(pointer) = ui.ctx().pointer_hover_pos()
        && galley
            .rect
            .translate(galley_pos.to_vec2())
            .contains(pointer)
        && let Some((link, range)) =
            resolve(galley.cursor_from_pos(pointer - galley_pos).ccursor.index)
    {
        let color = ui.visuals().hyperlink_color;
        let stroke = Stroke::new(1.0_f32, color);
        let total = galley.text().chars().count();
        let start = range.start.min(total);
        let end = range.end.min(total);
        let painter = ui.painter();
        let mut row_start = 0usize;
        for row in &galley.rows {
            let row_glyph_end = row_start + row.glyphs.len();
            let ov_start = start.max(row_start);
            let ov_end = end.min(row_glyph_end);
            if ov_start < ov_end {
                let first = &row.glyphs[ov_start - row_start];
                let last = &row.glyphs[ov_end - row_start - 1];
                let x0 = galley_pos.x + first.pos.x;
                let x1 = galley_pos.x + last.pos.x + last.advance_width;
                let y = galley_pos.y + row.rect.bottom() - 2.0;
                painter.hline(x0..=x1, y, stroke);
            }
            row_start = row_glyph_end + usize::from(row.ends_with_newline);
            if row_start >= end {
                break;
            }
        }
        show_link_tooltip(ui, response.id.with("link-url"), &link.target);
        if ui.input(|input| input.modifiers.command) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    if response.clicked()
        && ui.input(|input| input.modifiers.command)
        && let Some(pointer) = ui.ctx().pointer_interact_pos()
        && galley
            .rect
            .translate(galley_pos.to_vec2())
            .contains(pointer)
        && let Some((link, _)) = resolve(galley.cursor_from_pos(pointer - galley_pos).ccursor.index)
    {
        ui.ctx().open_url(egui::OpenUrl::same_tab(link.target));
    }
}

pub(super) fn show_link_tooltip(ui: &Ui, id: egui::Id, target: &str) {
    let display = if target.chars().count() > 96 {
        format!("{}…", target.chars().take(95).collect::<String>())
    } else {
        target.to_owned()
    };
    egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), id, |ui| {
        ui.label(egui::RichText::new(display).small());
    });
}

/// The link covering a character boundary of one displayed segment.
///
/// `global` is the segment's byte range in the whole `text`. Its widget uses
/// character indices, so the boundary is converted to a byte offset within
/// the segment and then shifted into the document.
#[cfg(test)]
fn segment_link(text: &str, global: &Range<usize>, char_index: usize) -> Option<markdown::Link> {
    let segment = text.get(global.clone())?;
    markdown::link_at(text, global.start + byte_at(segment, char_index))
}

/// Converts the page's jump request into character offsets in the current page
/// buffer.
fn page_jump_target(text: &str, jump: Option<&Jump>) -> Option<(usize, usize)> {
    jump.map(|jump| match jump {
        Jump::Line(line) => {
            let start = line_start(text, *line);
            (start, start)
        }
        Jump::Range(range) => (char_index(text, range.start), char_index(text, range.end)),
    })
}

/// Restores or initializes the page `TextEdit` cursor and returns the range
/// whose Markdown source stays revealed for the caret's line.
fn init_page_cursor(
    ctx: &egui::Context,
    id: egui::Id,
    text: &str,
    target: Option<(usize, usize)>,
) -> Range<usize> {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    if let Some((start, end)) = target {
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(start),
            CCursor::new(end),
        )));
    } else if state.cursor.char_range().is_none() {
        // A page no one has edited yet starts at its first line; egui would
        // otherwise leave the caret at the end of the text.
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(0))));
    }
    // The caret's line keeps its Markdown source visible.
    let reveal = state
        .cursor
        .char_range()
        .map_or(text.len()..text.len(), |range| {
            line_at(text, range.primary.index)
        });
    state.store(ctx, id);
    reveal
}

/// Applies a Tab press while the block editor is segmented, returning the
/// reloaded grid state.
fn consume_segmented_tab(ui: &Ui, tab: &mut Tab, id: egui::Id) -> EditorState {
    let before_text = tab.text.clone();
    let grid = table_grid::load_state(ui.ctx(), id);
    let before_selection = grid.selection.clone().unwrap_or(0..0);
    if let Some((changed, _)) = table_grid::consume_tab(ui.ctx(), id, &mut tab.text)
        && changed
    {
        let after_selection = table_grid::load_state(ui.ctx(), id)
            .selection
            .unwrap_or_else(|| before_selection.clone());
        tab.edited();
        feed_undo(
            ui.ctx(),
            id,
            &before_text,
            before_selection,
            &tab.text,
            after_selection,
        );
    }
    table_grid::load_state(ui.ctx(), id)
}

/// Prepares the block editor for its first segmented frame: carries the page
/// selection/focus onto the segment or cell widget that takes over.
fn initialize_segmented(ui: &Ui, id: egui::Id, grid: &mut EditorState) {
    if !grid.segmented {
        // A selection requested before the first segmented frame, or the
        // whole-text caret, moves onto the segment or cell widget that takes
        // over; a freshly opened table document has no other way to get a
        // focused widget.
        let (range, focus) = match grid.pending.take() {
            Some(pending) => (pending.range, pending.focus),
            None => (
                char_selection(ui.ctx(), id),
                ui.memory(|memory| memory.has_focus(id)),
            ),
        };
        table_grid::invalidate(ui.ctx(), id, Some(range));
        *grid = table_grid::load_state(ui.ctx(), id);
        if let Some(pending) = grid.pending.as_mut() {
            pending.focus = focus;
        }
    }
    grid.segmented = true;
    table_grid::store_state(ui.ctx(), id, grid.clone());
}

/// Drops the segmented widget state when returning to the plain page buffer,
/// keeping the segmented caret.
fn leave_segmented(ui: &Ui, id: egui::Id, text: &str, grid: &mut EditorState) {
    if grid.segmented {
        // The page TextEdit is the only editor again: keep the segmented
        // caret, then drop the segmented widget state.
        if let Some(range) = grid.selection.clone() {
            let chars = text.chars().count();
            store_page_cursor(ui.ctx(), id, range.start.min(chars)..range.end.min(chars));
        }
        table_grid::invalidate(ui.ctx(), id, None);
        table_grid::clear_document_history(ui.ctx(), id);
        *grid = table_grid::load_state(ui.ctx(), id);
        // A pending pick from the segmented widgets must not outrank the
        // caret in the plain page after a source-mode round trip.
        grid.pending = None;
    }
    grid.segmented = false;
    table_grid::store_state(ui.ctx(), id, grid.clone());
}

/// Keeps the plain page's caret line centered in typewriter mode.
fn follow_page_typewriter(
    ui: &Ui,
    id: egui::Id,
    typewriter: bool,
    galley: &Galley,
    galley_pos: Pos2,
) {
    let seen = egui::Id::new(("typewriter", id));
    if typewriter {
        let caret = TextEditState::load(ui.ctx(), id)
            .and_then(|state| state.cursor.char_range())
            .map(|range| range.primary.index);
        let last: Option<usize> = ui.data(|data| data.get_temp(seen));
        if let Some(at) = caret
            && last != Some(at)
        {
            ui.data_mut(|data| data.insert_temp(seen, at));
            let rect = galley
                .pos_from_ccursor(CCursor::new(at))
                .translate(galley_pos.to_vec2());
            ui.scroll_to_rect(rect, Some(Align::Center));
        }
    } else {
        ui.data_mut(|data| data.remove::<usize>(seen));
    }
}

/// The document line range currently visible in the plain page's viewport.
fn visible_line_range(text: &str, galley: &Galley, galley_pos: Pos2, clip: Rect) -> Range<usize> {
    let top_char = galley
        .cursor_from_pos(egui::vec2(0.0, (clip.top() - galley_pos.y).max(0.0)))
        .ccursor
        .index;
    let bot_char = galley
        .cursor_from_pos(egui::vec2(0.0, (clip.bottom() - galley_pos.y).max(0.0)))
        .ccursor
        .index;
    let top_line = line_number_at_byte(text, byte_at(text, top_char));
    let bot_line = line_number_at_byte(text, byte_at(text, bot_char));
    top_line..bot_line + 1
}

/// Flips a task box clicked in the plain page, returning whether the text
/// changed.
#[allow(clippy::too_many_arguments)]
fn apply_page_task_box(
    ui: &Ui,
    tab: &mut Tab,
    id: egui::Id,
    page: &Page,
    clicked: bool,
    changed: bool,
    spans: &[markdown::Span],
    galley: &Galley,
    galley_pos: Pos2,
) -> bool {
    // A task item's box is chrome, not text: a click on it flips the source
    // instead of only placing the caret.
    if !clicked || page.readonly || changed {
        return false;
    }
    let Some(range) = clicked_task_box(ui, galley, galley_pos, spans, &tab.text) else {
        return false;
    };
    let before_text = tab.text.clone();
    let before_selection = char_selection(ui.ctx(), id);
    let checked = &tab.text[range.clone()] != "[ ]";
    tab.text
        .replace_range(range, if checked { "[ ]" } else { "[x]" });
    tab.edited();
    feed_undo(
        ui.ctx(),
        id,
        &before_text,
        before_selection.clone(),
        &tab.text,
        before_selection,
    );
    true
}

/// Shows the source-mode plain text editor and reports whether the edit
/// changed the text.
fn show_source_text_edit(
    ui: &mut Ui,
    tab: &mut Tab,
    id: egui::Id,
    tokens: &Tokens,
    font_size: f32,
    page: &Page,
    reveal: &Range<usize>,
) -> (eframe::egui::widgets::text_edit::TextEditOutput, bool) {
    let focus = page.focus;
    let mut layouter = |ui: &Ui, text: &str, width: f32| -> Arc<Galley> {
        let mut job = layout::job_revealing(text, &[], tokens, font_size, width, reveal);
        if focus {
            layout::dim_outside(&mut job, reveal, tokens);
        }
        ui.fonts(|fonts| fonts.layout_job(job))
    };
    let mut readonly_text = tab.text.as_str();
    let text: &mut dyn TextBuffer = if page.readonly {
        &mut readonly_text
    } else {
        &mut tab.text
    };
    // Reserve a paint slot behind the text so rounded selection bands sit
    // beneath glyphs without mutating the shared galley or lagging one frame.
    let sel_slot = ui.painter().add(egui::Shape::Noop);
    let saved_cursor = ui.visuals().text_cursor.clone();
    let saved_blink = saved_cursor.blink;
    let saved_sel = ui.visuals().selection.bg_fill;
    {
        let visuals = ui.visuals_mut();
        visuals.text_cursor.stroke = Stroke::NONE;
        visuals.text_cursor.blink = false;
        visuals.selection.bg_fill = Color32::TRANSPARENT;
    }
    let view = TextEdit::multiline(text)
        .id(id)
        .font(FontId::new(font_size, FontFamily::Proportional))
        .desired_width(f32::INFINITY)
        .frame(false)
        .margin(Margin::ZERO)
        // Tab indents instead of moving the focus to the next widget.
        .lock_focus(true)
        .layouter(&mut layouter)
        .show(ui);
    {
        let visuals = ui.visuals_mut();
        visuals.text_cursor = saved_cursor;
        visuals.selection.bg_fill = saved_sel;
    }
    if view.response.has_focus()
        && let Some(cr) = view.cursor_range
    {
        let range = cr.as_sorted_char_range();
        if !range.is_empty() {
            let (shapes, _) = selection_shapes(&view.galley, view.galley_pos, range, tokens);
            if !shapes.is_empty() {
                ui.painter().set(sel_slot, egui::Shape::Vec(shapes));
            }
        }
    }
    paint_document_caret(ui, &view, tokens, font_size, saved_blink, page.readonly);
    let changed = !page.readonly && view.response.changed();
    (view, changed)
}

/// Paints the source page's link, typewriter and find overlays after its text
/// edit has been shown.
fn paint_source_overlays(
    ui: &Ui,
    tab: &Tab,
    page: &Page,
    tokens: &Tokens,
    view: &eframe::egui::widgets::text_edit::TextEditOutput,
    spans: &CachedSpans,
    changed: bool,
) {
    // Ctrl/Cmd+click opens the link under the pointer, including on read-only
    // pages. Clicks without the command modifier keep placing the caret.
    open_clicked_link(ui, &view.response, &view.galley, view.galley_pos, |index| {
        hovered_link_span(&tab.text, &spans.links, None, index)
    });
    follow_page_typewriter(
        ui,
        edit_id(tab.id),
        page.typewriter,
        &view.galley,
        view.galley_pos,
    );
    if !changed && let Some(found) = &page.found {
        paint_matches(ui, view.galley_pos, &view.galley, found, tokens);
    }
}

/// Records the source page's caret and selection rectangles and visible line
/// range.
fn record_page_geometry(
    ui: &Ui,
    tab: &mut Tab,
    view: &eframe::egui::widgets::text_edit::TextEditOutput,
) {
    let clip = ui.clip_rect();
    let (caret, selection, _) = edit_cursor_rects(
        view.response.has_focus(),
        view.cursor_range,
        &view.galley,
        view.galley_pos,
        clip,
    );
    tab.caret_rect = caret;
    tab.selection_rect = selection;
    tab.visible_lines = Some(visible_line_range(
        &tab.text,
        &view.galley,
        view.galley_pos,
        clip,
    ));
}

/// Applies a task-box click on the source page, returning whether the text
/// changed.
fn apply_source_task_box(
    ui: &Ui,
    tab: &mut Tab,
    id: egui::Id,
    page: &Page,
    view: &eframe::egui::widgets::text_edit::TextEditOutput,
    spans: &[markdown::Span],
    changed: bool,
) -> bool {
    apply_page_task_box(
        ui,
        tab,
        id,
        page,
        view.response.clicked(),
        changed,
        spans,
        &view.galley,
        view.galley_pos,
    )
}

/// Scrolls the source page to the start of a pending jump target.
fn scroll_page_to_target(
    ui: &Ui,
    view: &eframe::egui::widgets::text_edit::TextEditOutput,
    target: Option<(usize, usize)>,
) {
    if let Some((start, _)) = target {
        // pos_from_ccursor is in galley space; scroll_to_rect wants screen space.
        let rect = view
            .galley
            .pos_from_ccursor(CCursor::new(start))
            .translate(view.galley_pos.to_vec2());
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
}

fn text_view(
    ui: &mut Ui,
    tab: &mut Tab,
    tokens: &Tokens,
    font_size: f32,
    page: &Page,
    images: &mut Images,
    tex: &mut TexService,
) {
    let id = edit_id(tab.id);
    let target = page_jump_target(&tab.text, page.jump.as_ref());
    let reveal = init_page_cursor(ui.ctx(), id, &tab.text, target);

    // Block chrome is painted behind the text, so it must be laid out before
    // the TextEdit draws. The TextEdit lays the same text out again (egui
    // caches the job), and its galley starts exactly at the current cursor.
    let width = ui.available_width();
    let mut grid = table_grid::load_state(ui.ctx(), id);
    if grid.segmented
        && !page.readonly
        && !page.source
        && ui.input(|input| input.key_pressed(eframe::egui::Key::Tab))
    {
        grid = consume_segmented_tab(ui, tab, id);
    }
    let scan = document_scan(ui.ctx(), id, tab);
    if !page.source {
        initialize_segmented(ui, id, &mut grid);
        segmented_view(
            ui, tab, tokens, font_size, page, images, tex, width, scan, grid,
        );
        return;
    }
    leave_segmented(ui, id, &tab.text, &mut grid);
    // Source mode is a plain text buffer: no spans, media or block chrome;
    // all styled WYSIWYG documents use the block editor above.
    let mut spans = document_spans(ui.ctx(), id, tab, &scan, true);
    let (view, changed) = show_source_text_edit(ui, tab, id, tokens, font_size, page, &reveal);
    if changed {
        tab.edited();
        spans = document_spans(ui.ctx(), id, tab, &scan, true);
    }
    paint_source_overlays(ui, tab, page, tokens, &view, &spans, changed);
    record_page_geometry(ui, tab, &view);
    apply_source_task_box(ui, tab, id, page, &view, &spans.spans, changed);
    scroll_page_to_target(ui, &view, target);
}

/// Non-table byte ranges in source order, including their original newlines.
pub(crate) fn segments(text: &str) -> Vec<Range<usize>> {
    block_segments(text, &table_model::tables(text))
}

/// Non-table text is split at top-level block boundaries so each block gets
/// its own editable widget and can be virtualized independently.
fn block_segments(text: &str, tables: &[table_model::TableBlock]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    for region in segments_without_tables(text.len(), tables) {
        let slice = &text[region.clone()];
        let local = super::blocks::blocks(slice);
        if local.is_empty() {
            if !region.is_empty() {
                out.push(region);
            }
        } else {
            for range in local {
                out.push(region.start + range.start..region.start + range.end);
            }
        }
    }
    out
}

fn segments_without_tables(
    text_len: usize,
    tables: &[table_model::TableBlock],
) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for table in tables {
        if at < table.range.start {
            out.push(at..table.range.start);
        }
        at = table.range.end;
    }
    if at < text_len {
        out.push(at..text_len);
    }
    out
}

/// Character ranges of every editable widget in a segmented document:
/// segments between tables and table cell contents, in document order.
///
/// Converting each block's byte range with a fresh `char_index` scan is
/// quadratic on block-level documents (31k blocks × 5 MB text took seconds
/// when `editor::focus` ran); walk the sorted byte ranges once instead.
fn widget_ranges(text: &str, tables: &[table_model::TableBlock]) -> Vec<Range<usize>> {
    let mut ranges = block_segments(text, tables);
    for table in tables {
        for (_, _, cell) in table.editable_cells() {
            ranges.push(cell.content.clone());
        }
    }
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut out = Vec::with_capacity(ranges.len());
    let mut byte_cursor = 0;
    let mut char_cursor = 0;
    for range in ranges {
        let start = range.start.clamp(byte_cursor, text.len());
        let end = range.end.clamp(start, text.len());
        char_cursor += text[byte_cursor..start].chars().count();
        let char_start = char_cursor;
        char_cursor += text[start..end].chars().count();
        out.push(char_start..char_cursor);
        byte_cursor = end;
    }
    out
}

/// The editable cell a table byte position belongs to, snapping positions on
/// pipes, the delimiter row or the table's final line ending.
fn table_cell_at_byte(
    text: &str,
    tables: &[table_model::TableBlock],
    byte: usize,
) -> Option<Range<usize>> {
    for table in tables {
        if byte < table.range.start || byte > table.range.end {
            continue;
        }
        let row = if table.header.range.contains(&byte) || table.delimiter.range.contains(&byte) {
            &table.header
        } else if let Some(row) = table.body.iter().find(|row| row.range.contains(&byte)) {
            row
        } else {
            table.body.last().unwrap_or(&table.header)
        };
        let at_end = byte >= row.range.end;
        let cell = if at_end {
            row.cells.last()
        } else {
            row.cells.first()
        };
        if let Some(cell) = cell {
            let at = char_index(text, cell.content.start);
            let end = char_index(text, cell.content.end);
            return Some(if at_end { end..end } else { at..at });
        }
    }
    None
}

/// Clamps a document-char range to one editable widget of a segmented view.
/// Positions outside every widget (table pipes, blank gaps, the document
/// edge) snap to the table cell or nearest widget a caret can live in.
fn snap_segmented_range(
    text: &str,
    tables: &[table_model::TableBlock],
    range: Range<usize>,
) -> Option<Range<usize>> {
    let widgets = widget_ranges(text, tables);
    if widgets.is_empty() {
        return None;
    }
    if widgets
        .iter()
        .any(|widget| widget.start <= range.start && range.end <= widget.end)
    {
        return Some(range);
    }
    let anchor = range.start.min(text.chars().count());
    if let Some(widget) = widgets
        .iter()
        .find(|widget| widget.start <= anchor && anchor <= widget.end)
    {
        let start = anchor.max(widget.start);
        let end = range.end.max(start).min(widget.end);
        return Some(start..end);
    }
    let byte = byte_at(text, anchor);
    if let Some(cell) = table_cell_at_byte(text, tables, byte) {
        return Some(cell.start..cell.start);
    }
    widgets
        .iter()
        .min_by_key(|widget| {
            if anchor < widget.start {
                widget.start - anchor
            } else {
                anchor - widget.end
            }
        })
        .map(|widget| {
            let at = anchor.clamp(widget.start, widget.end);
            at..at
        })
}

/// Adjusts a document-char range across a rewrite of `old_line` (chars) that
/// changes its character length from `old_chars` to `new_chars`.
fn adjust_range_for_rewrite(
    range: Range<usize>,
    old_line: Range<usize>,
    old_chars: usize,
    new_chars: usize,
) -> Range<usize> {
    let delta = new_chars as isize - old_chars as isize;
    let adjust = |index: usize| -> usize {
        if index < old_line.start {
            index
        } else if index >= old_line.end {
            (index as isize + delta).max(0) as usize
        } else {
            old_line.start + (index - old_line.start).min(new_chars)
        }
    };
    adjust(range.start)..adjust(range.end)
}

/// Tight vertical span around a galley row's visible glyphs so selections
/// and the caret hug the letters instead of filling leading whitespace.
fn row_text_y_bounds(row: &eframe::epaint::text::Row) -> (f32, f32) {
    let mut y_top = f32::INFINITY;
    let mut y_bot = f32::NEG_INFINITY;
    for glyph in &row.glyphs {
        if glyph.font_height > 0.0 {
            let top = glyph.pos.y - glyph.font_ascent;
            y_top = y_top.min(top);
            y_bot = y_bot.max(top + glyph.font_height);
        }
    }
    if y_top.is_finite() && y_bot.is_finite() {
        let top = (y_top - 2.0).max(row.rect.top());
        let bottom = (y_bot + 2.0).min(row.rect.bottom());
        if top < bottom {
            return (top, bottom);
        }
    }
    let pad = (row.rect.height() * 0.075).max(0.0);
    (row.rect.top() + pad, row.rect.bottom() - pad)
}

/// Builds rounded selection backdrop shapes for one segment galley.
/// Single-line selections hug the glyph box; multi-line selections join
/// cleanly across rows with outer rounded corners.
fn selection_shapes(
    galley: &Galley,
    galley_pos: Pos2,
    range: Range<usize>,
    tokens: &Tokens,
) -> (Vec<egui::Shape>, Option<Rect>) {
    if range.start >= range.end || galley.rows.is_empty() {
        return (Vec::new(), None);
    }
    let start = galley.pos_from_ccursor(CCursor::new(range.start));
    let end = galley.pos_from_ccursor(CCursor::new(range.end));
    let (start_x, end_x) = (start.left(), end.left());
    let row_at = |y: f32| {
        galley
            .rows
            .iter()
            .position(|row| y >= row.rect.top() && y < row.rect.bottom())
            .unwrap_or(galley.rows.len().saturating_sub(1))
    };
    let first = row_at(start.top());
    let last = row_at(end.top());
    let offset = galley_pos.to_vec2();
    let r = tokens.control.radius_xs * 0.5;
    let fill = style::color(tokens.colors.selection);
    let newline_extra = |row: &eframe::epaint::text::Row| {
        if row.ends_with_newline {
            (row.height() * 0.35).max(6.0)
        } else {
            0.0
        }
    };
    let mut shapes = Vec::new();
    let mut bounds: Option<Rect> = None;
    let mut push_rect = |rect: Rect, rounding: egui::Rounding| {
        let rect = rect.translate(offset);
        shapes.push(egui::Shape::rect_filled(rect, rounding, fill));
        bounds = Some(bounds.map_or(rect, |old| old.union(rect)));
    };
    if first == last {
        let row = &galley.rows[first];
        let left = start_x.min(end_x);
        let right = start_x.max(end_x);
        if right > left {
            let (top, bottom) = row_text_y_bounds(row);
            push_rect(
                Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom)),
                egui::Rounding::same(r),
            );
        }
    } else {
        if let Some(row) = galley.rows.get(first) {
            let right = row.rect.right() + newline_extra(row);
            if right > start_x {
                let (top, _) = row_text_y_bounds(row);
                push_rect(
                    Rect::from_min_max(
                        Pos2::new(start_x, top),
                        Pos2::new(right, row.rect.bottom()),
                    ),
                    egui::Rounding {
                        nw: r,
                        ne: r,
                        sw: 0.0,
                        se: 0.0,
                    },
                );
            }
        }
        for row in galley.rows.iter().take(last).skip(first + 1) {
            let right = row.rect.right() + newline_extra(row);
            let right = right.max(row.rect.left() + 6.0);
            push_rect(
                Rect::from_min_max(
                    Pos2::new(row.rect.left(), row.rect.top()),
                    Pos2::new(right, row.rect.bottom()),
                ),
                egui::Rounding::ZERO,
            );
        }
        if let Some(row) = galley.rows.get(last)
            && end_x > row.rect.left()
        {
            let (_, bottom) = row_text_y_bounds(row);
            push_rect(
                Rect::from_min_max(
                    Pos2::new(row.rect.left(), row.rect.top()),
                    Pos2::new(end_x, bottom),
                ),
                egui::Rounding {
                    nw: 0.0,
                    ne: 0.0,
                    sw: r,
                    se: r,
                },
            );
        }
    }
    (shapes, bounds)
}

/// Draws a rounded, accent-colored document caret sized to the row's glyphs.
/// Hides when text is selected, when read-only, or when the window lacks focus.
fn paint_document_caret(
    ui: &Ui,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    tokens: &Tokens,
    font_size: f32,
    blink_enabled: bool,
    readonly: bool,
) {
    if readonly || !output.response.has_focus() || !ui.ctx().input(|i| i.focused) {
        return;
    }
    let Some(cr) = output.cursor_range else {
        return;
    };
    if !cr.is_empty() {
        return;
    }
    let key = egui::Id::new("sodamd-doc-caret-blink");
    let now = ui.ctx().input(|i| i.time);
    let cursor_idx = cr.primary.ccursor.index;
    let last_active = ui.ctx().data_mut(|d| {
        let prev = d.get_temp::<(egui::Id, usize, f64)>(key);
        let reset = output.response.changed()
            || prev.is_none_or(|(id, idx, _)| id != output.response.id || idx != cursor_idx);
        let t = if reset { now } else { prev.unwrap().2 };
        d.insert_temp(key, (output.response.id, cursor_idx, t));
        t
    });
    if blink_enabled {
        let tc = &ui.visuals().text_cursor;
        let total = (tc.on_duration + tc.off_duration).max(0.1);
        let in_cycle = ((now - last_active).max(0.0) % total as f64) as f32;
        if in_cycle >= tc.on_duration {
            ui.ctx().request_repaint_after_secs(total - in_cycle);
            return;
        }
        ui.ctx()
            .request_repaint_after_secs(tc.on_duration - in_cycle);
    }
    let x = output.galley.pos_from_ccursor(cr.primary.ccursor).left() + output.galley_pos.x;
    let (top, bottom) = if let Some(row) = output.galley.rows.get(cr.primary.rcursor.row) {
        if row.glyphs.is_empty() {
            let h = (font_size * 1.25).min(row.rect.height().max(font_size));
            let cy = output.galley_pos.y + row.rect.center().y;
            (cy - h * 0.5, cy + h * 0.5)
        } else {
            let (t, b) = row_text_y_bounds(row);
            (output.galley_pos.y + t, output.galley_pos.y + b)
        }
    } else {
        (output.galley_pos.y, output.galley_pos.y + font_size * 1.25)
    };
    let w = tokens.control.caret_width;
    let rect = Rect::from_min_max(Pos2::new(x - w * 0.5, top), Pos2::new(x + w * 0.5, bottom));
    let color = style::color(tokens.colors.accent.readable_on(tokens.colors.bg, 3.0));
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(w * 0.5), color);
}

/// Caret and clipped selection rectangles of a focused `TextEdit`, and the
/// widget-local cursor index backing typewriter tracking.
pub(super) fn edit_cursor_rects(
    focused: bool,
    cursor_range: Option<eframe::egui::text_selection::CursorRange>,
    galley: &Galley,
    galley_pos: Pos2,
    clip: Rect,
) -> (Option<Rect>, Option<Rect>, Option<usize>) {
    if !focused {
        return (None, None, None);
    }
    let Some(cr) = cursor_range else {
        return (None, None, None);
    };
    let caret = galley
        .pos_from_ccursor(cr.primary.ccursor)
        .translate(galley_pos.to_vec2());
    let (lo, hi) = if cr.primary.ccursor.index <= cr.secondary.ccursor.index {
        (cr.primary, cr.secondary)
    } else {
        (cr.secondary, cr.primary)
    };
    let selection = if lo.ccursor.index < hi.ccursor.index {
        let mut rect = galley
            .pos_from_ccursor(lo.ccursor)
            .union(galley.pos_from_ccursor(hi.ccursor));
        if lo.rcursor.row != hi.rcursor.row {
            // A multi-row selection paints to the end of its first row and
            // from the start of its last row. When both cursors sit on a line
            // start (selecting whole lines), their rects alone have zero
            // width; the row extents give the selection a real bounding box.
            if let Some(row) = galley.rows.get(lo.rcursor.row) {
                rect.max.x = rect.max.x.max(row.rect.right());
            }
            if let Some(row) = galley.rows.get(hi.rcursor.row) {
                rect.min.x = rect.min.x.min(row.rect.left());
            }
        }
        let rect = rect.translate(galley_pos.to_vec2()).intersect(clip);
        rect.is_positive().then_some(rect)
    } else {
        None
    };
    (Some(caret), selection, Some(cr.primary.ccursor.index))
}

/// The `[ ]`/`[x]` byte range of a task box clicked in `galley`.
fn clicked_task_box(
    ui: &Ui,
    galley: &Galley,
    galley_pos: Pos2,
    spans: &[markdown::Span],
    text: &str,
) -> Option<Range<usize>> {
    let pointer = ui.ctx().pointer_interact_pos()?;
    let at = byte_at(
        text,
        galley.cursor_from_pos(pointer - galley_pos).ccursor.index,
    );
    let span = spans
        .iter()
        .find(|span| span.style.task.is_some() && span.range.contains(&at))?;
    let range = span.range.end.checked_sub(3)?..span.range.end;
    matches!(text.get(range.clone())?, "[ ]" | "[x]" | "[X]").then_some(range)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VirtualKind {
    Segment(usize),
    Table(usize),
}

struct VirtualItem {
    kind: VirtualKind,
    range: Range<usize>,
    char_start: usize,
    char_end: usize,
}

#[derive(Clone, Default)]
struct VirtualEntry {
    hash: u64,
    height: Option<f32>,
    estimate: f32,
}

#[derive(Clone, Default)]
struct VirtualCache {
    width: u32,
    font: u32,
    typography: u64,
    revision: u64,
    entries: Vec<VirtualEntry>,
    scroll: Option<VirtualScroll>,
}

impl VirtualCache {
    // These values are the view context for one frame; passing them through
    // avoids inventing a second state object duplicating `Page` and `Tokens`.
    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &mut self,
        text: &str,
        items: &[VirtualItem],
        tables: &[table_model::TableBlock],
        tokens: &Tokens,
        font_size: f32,
        width: f32,
        revision: u64,
    ) {
        let cache = self;
        let width_bits = width.to_bits();
        let font_bits = font_size.to_bits();
        let typography = typography_hash(tokens);
        let key_changed =
            cache.width != width_bits || cache.font != font_bits || cache.typography != typography;
        if key_changed || cache.revision != revision || cache.entries.len() != items.len() {
            let old = std::mem::take(&mut cache.entries);
            let reuse = !key_changed;
            cache.entries = items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let hash = virtual_hash(text, item);
                    if reuse
                        && let Some(previous) = old.get(index)
                        && previous.hash == hash
                    {
                        return previous.clone();
                    }
                    VirtualEntry {
                        hash,
                        height: None,
                        estimate: estimate_item_height(
                            text, item, tables, tokens, font_size, width,
                        ),
                    }
                })
                .collect();
        }
        cache.width = width_bits;
        cache.font = font_bits;
        cache.typography = typography;
        cache.revision = revision;
    }
}

/// Maximum correction frames before a virtual scroll jump gives up.
const MAX_VIRTUAL_SCROLL_FRAMES: u8 = 12;

/// A jump keeps correcting its offset while newly measured items above the
/// target change the virtual layout. It ends once the target has stayed
/// centered for a few frames, hits [`MAX_VIRTUAL_SCROLL_FRAMES`], or the user
/// takes over input.
#[derive(Clone)]
struct VirtualScroll {
    range: Range<usize>,
    last_y: Option<f32>,
    stable: u8,
    frames: u8,
    revision: u64,
    epoch: u64,
    pass: u64,
}

fn virtual_cache_id(id: egui::Id) -> egui::Id {
    id.with("editor-virtual-heights")
}

const FNV_OFFSET: u64 = 0xcbf29ce484222325;

fn fnv_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn typography_hash(tokens: &Tokens) -> u64 {
    let t = &tokens.typography;
    let mut hash = FNV_OFFSET;
    for value in [
        t.body,
        t.code,
        t.h1,
        t.h2,
        t.h3,
        t.h4,
        t.h5,
        t.h6,
        t.line_height_body,
        t.line_height_code,
        t.line_height_heading,
    ] {
        hash = fnv_bytes(hash, &value.to_bits().to_le_bytes());
    }
    for value in [
        tokens.control.space_xs,
        tokens.control.space_sm,
        tokens.control.space_md,
        tokens.control.space_lg,
    ] {
        hash = fnv_bytes(hash, &value.to_bits().to_le_bytes());
    }
    hash
}

fn virtual_items(
    text: &str,
    ranges: &[Range<usize>],
    tables: &[table_model::TableBlock],
) -> Vec<VirtualItem> {
    let mut items = Vec::with_capacity(ranges.len() + tables.len());
    let mut segment = 0;
    let mut table = 0;
    let mut chars = 0usize;
    if ranges.is_empty() && tables.is_empty() {
        items.push(VirtualItem {
            kind: VirtualKind::Segment(0),
            range: 0..0,
            char_start: 0,
            char_end: 0,
        });
    }
    loop {
        let next_segment = ranges.get(segment).map(|range| (range.start, 0u8));
        let next_table = tables.get(table).map(|table| (table.range.start, 1u8));
        let Some((_, kind)) = next_segment.into_iter().chain(next_table).min() else {
            break;
        };
        let (kind, range) = if kind == 0 {
            let range = ranges[segment].clone();
            segment += 1;
            (VirtualKind::Segment(segment - 1), range)
        } else {
            let range = tables[table].range.clone();
            table += 1;
            (VirtualKind::Table(table - 1), range)
        };
        let count = text[range.clone()].chars().count();
        let char_start = chars;
        chars += count;
        items.push(VirtualItem {
            kind,
            range,
            char_start,
            char_end: chars,
        });
    }
    items
}

fn virtual_hash(text: &str, item: &VirtualItem) -> u64 {
    let tag = match item.kind {
        VirtualKind::Segment(_) => 0u8,
        VirtualKind::Table(_) => 1u8,
    };
    let hash = fnv_bytes(FNV_OFFSET, &[tag]);
    fnv_bytes(hash, text[item.range.clone()].as_bytes())
}

fn estimated_line_width(line: &str, size: f32) -> f32 {
    let mut width = 0.0;
    for ch in line.chars() {
        width += match ch {
            '\t' => 2.0,
            ' ' => 0.33,
            c if c.is_ascii() => {
                if c.is_ascii_punctuation() {
                    0.38
                } else {
                    0.56
                }
            }
            c if (c as u32) >= 0x2e80 => 1.0,
            _ => 0.56,
        } * size;
    }
    width
}

fn estimate_segment_height(
    source: &str,
    font_size: f32,
    width: f32,
    tokens: &Tokens,
    tokens_typography: &sodamd_theme::Typography,
) -> f32 {
    let scale = font_size / tokens_typography.body;
    let usable = (width - 8.0).max(32.0);
    let mut height = 0.0;
    let mut in_code = false;
    for line in source.split('\n') {
        let trimmed = line.trim_start();
        let fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        if fence && !in_code {
            in_code = true;
            continue;
        }
        if fence && in_code {
            in_code = false;
            continue;
        }
        if in_code {
            let size = tokens_typography.code * scale;
            let rows = (estimated_line_width(line, size) / usable).ceil().max(1.0);
            height += rows * size * tokens_typography.line_height_code;
            continue;
        }
        if line.trim().is_empty() {
            height += tokens.control.space_lg;
            continue;
        }
        let heading = trimmed.chars().take_while(|ch| *ch == '#').count().min(6);
        let (size, line_height) = if heading > 0 && trimmed.chars().nth(heading) == Some(' ') {
            let size = match heading {
                1 => tokens_typography.h1,
                2 => tokens_typography.h2,
                3 => tokens_typography.h3,
                4 => tokens_typography.h4,
                5 => tokens_typography.h5,
                _ => tokens_typography.h6,
            } * scale;
            (size, tokens_typography.line_height_heading)
        } else {
            (font_size, tokens_typography.line_height_body)
        };
        let content = if heading > 0 && trimmed.chars().nth(heading) == Some(' ') {
            trimmed[heading + 1..].trim_end_matches('\r')
        } else {
            line.trim_end_matches('\r')
        };
        let rows = (estimated_line_width(content, size) / usable)
            .ceil()
            .max(1.0);
        height += rows * size * line_height;
        if trimmed.starts_with("![") && trimmed.contains("](") {
            height += 320.0;
        }
    }
    height
}

fn estimate_item_height(
    text: &str,
    item: &VirtualItem,
    tables: &[table_model::TableBlock],
    tokens: &Tokens,
    font_size: f32,
    width: f32,
) -> f32 {
    match item.kind {
        VirtualKind::Segment(_) => estimate_segment_height(
            &text[item.range.clone()],
            font_size,
            width,
            tokens,
            &tokens.typography,
        ),
        VirtualKind::Table(index) => {
            let block = &tables[index];
            let rows = 1 + block.body.len();
            let row_height = font_size * tokens.typography.line_height_body + 12.0;
            tokens.control.space_xs + tokens.control.space_sm + rows as f32 * row_height
        }
    }
}

fn item_has_pending(item: &VirtualItem, pending: &table_grid::PendingSelection) -> bool {
    if pending.range.is_empty() {
        item.char_start <= pending.range.start && pending.range.start <= item.char_end
    } else {
        item.char_start < pending.range.end && pending.range.start < item.char_end
    }
}

fn virtual_item_visible(
    top: f32,
    measured: Option<f32>,
    estimate: f32,
    clip: Rect,
    margin: f32,
) -> bool {
    let above = clip.top() - margin;
    let below = clip.bottom() + margin;
    if top > below {
        false
    } else if let Some(height) = measured {
        top + height >= above
    } else if top >= above {
        // Mount unmeasured items inside the margin (or just below it), not
        // every unmeasured block to the end of the document: block-level
        // documents have thousands of paragraphs and mounting them all on the
        // first frame defeats both startup and clean close.
        top <= below + estimate * 2.0 + 64.0
    } else {
        // For an unmeasured block above, leave twice its estimate as a safety
        // margin before trusting an estimate to skip it.
        top + estimate * 2.0 + 64.0 >= above
    }
}

/// Screen geometry of one visible text block, used to map a pointer drag
/// across block boundaries back to document characters.
struct DragGeom {
    global_chars: Range<usize>,
    galley: Arc<Galley>,
    galley_pos: Pos2,
    rect: Rect,
}

fn char_at_pointer(geoms: &[DragGeom], pos: Pos2) -> Option<usize> {
    for geom in geoms {
        if geom.rect.contains(pos) {
            let local = geom.galley.cursor_from_pos(pos - geom.galley_pos);
            let chars = geom.galley.text().chars().count();
            return Some(geom.global_chars.start + local.ccursor.index.min(chars));
        }
    }
    let nearest = geoms.iter().min_by(|a, b| {
        let da = if pos.y < a.rect.top() {
            a.rect.top() - pos.y
        } else if pos.y > a.rect.bottom() {
            pos.y - a.rect.bottom()
        } else {
            0.0
        };
        let db = if pos.y < b.rect.top() {
            b.rect.top() - pos.y
        } else if pos.y > b.rect.bottom() {
            pos.y - b.rect.bottom()
        } else {
            0.0
        };
        da.total_cmp(&db)
    })?;
    let local = if pos.y < nearest.rect.top() {
        0
    } else if pos.y > nearest.rect.bottom() {
        nearest
            .global_chars
            .end
            .saturating_sub(nearest.global_chars.start)
    } else {
        let local = nearest.galley.cursor_from_pos(pos - nearest.galley_pos);
        local.ccursor.index.min(
            nearest
                .global_chars
                .end
                .saturating_sub(nearest.global_chars.start),
        )
    };
    Some(nearest.global_chars.start + local)
}

fn handle_pointer_drag(
    ui: &Ui,
    grid: &mut EditorState,
    geoms: &[DragGeom],
    selection_rect: &mut Option<Rect>,
) {
    let (pressed, down, pos) = ui.input(|input| {
        (
            input.pointer.primary_pressed(),
            input.pointer.primary_down(),
            input.pointer.interact_pos(),
        )
    });
    if pressed {
        grid.cross_selection = false;
        grid.selection_anchor = None;
        grid.drag_anchor = pos.and_then(|pos| char_at_pointer(geoms, pos));
    }
    if !down {
        grid.drag_anchor = None;
        return;
    }
    let Some(anchor) = grid.drag_anchor else {
        return;
    };
    let Some(pos) = pos else {
        return;
    };
    let Some(current) = char_at_pointer(geoms, pos) else {
        return;
    };
    if current != anchor || grid.cross_selection {
        grid.selection = Some(anchor.min(current)..anchor.max(current));
        grid.cross_selection = true;
        grid.selection_anchor = Some(anchor);
        let _ = selection_rect;
    }
}

/// The layout state one segmented-view frame fills while walking the virtual
/// items: target scroll rect, table toolbar action, visible byte range, and
/// the per-frame selection/caret/drag outputs.
struct SegmentFrame {
    target_rect: Option<Rect>,
    table_action: Option<(usize, table_grid::TableToolbarAction)>,
    visible_range: Option<(usize, usize)>,
    selection_rect: Option<Rect>,
    caret_rect: Option<Rect>,
    caret_char: Option<usize>,
    drag_geoms: Vec<DragGeom>,
}

impl SegmentFrame {
    fn note_visible(&mut self, clip: Rect, top: f32, height: f32, range: &Range<usize>) {
        if top + height >= clip.top() && top <= clip.bottom() {
            self.visible_range = Some(match self.visible_range {
                None => (range.start, range.end),
                Some((start, _)) => (start, range.end),
            });
        }
    }
}

// The editor passes its current view context straight through; grouping these
// values into another struct would only duplicate the state owned by the page.
struct SegmentPass {
    spans: Arc<CachedSpans>,
    cache: VirtualCache,
    render_caches: SegmentRenderCaches,
    revision: u64,
    selection_before: Range<usize>,
}

#[allow(clippy::too_many_arguments)]
fn segmented_view(
    ui: &mut Ui,
    tab: &mut Tab,
    tokens: &Tokens,
    font_size: f32,
    page: &Page,
    images: &mut Images,
    tex: &mut TexService,
    width: f32,
    scan: Arc<DocumentScan>,
    mut grid: EditorState,
) {
    let id = edit_id(tab.id);
    let SegmentPass {
        spans,
        mut cache,
        mut render_caches,
        revision,
        selection_before,
    } = prepare_segment_pass(ui, tab, tokens, font_size, width, page, &scan, &mut grid);
    let tables = scan.tables.as_slice();
    let items = scan.items.as_slice();
    let mut replacements: Vec<(Range<usize>, String)> = Vec::new();
    let clip = ui.clip_rect();
    let margin = (clip.height() * 0.5).max(120.0);
    let mut frame = SegmentFrame {
        target_rect: None,
        table_action: None,
        visible_range: None,
        selection_rect: None,
        caret_rect: None,
        caret_char: None,
        drag_geoms: Vec::new(),
    };
    draw_segment_items(
        ui,
        tab,
        tokens,
        font_size,
        width,
        page,
        images,
        tex,
        &spans,
        tables,
        items,
        &mut grid,
        &mut replacements,
        &mut cache,
        &mut render_caches,
        clip,
        margin,
        &mut frame,
    );
    finish_segmented_pass(
        ui,
        tab,
        id,
        page,
        revision,
        selection_before,
        replacements,
        &mut cache,
        render_caches,
        &mut grid,
        frame,
    );
}

#[allow(clippy::too_many_arguments)]
fn prepare_segment_pass(
    ui: &mut Ui,
    tab: &mut Tab,
    tokens: &Tokens,
    font_size: f32,
    width: f32,
    page: &Page,
    scan: &DocumentScan,
    grid: &mut EditorState,
) -> SegmentPass {
    let id = edit_id(tab.id);
    let spans = document_spans(ui.ctx(), id, tab, scan, false);
    let tables = scan.tables.as_slice();
    let items = scan.items.as_slice();
    let revision = tab.revision;
    let pass = ui.ctx().cumulative_pass_nr();
    let mut cache = ui
        .data(|data| data.get_temp::<VirtualCache>(virtual_cache_id(id)))
        .unwrap_or_default();
    cache.prepare(&tab.text, items, tables, tokens, font_size, width, revision);
    apply_segmented_jump(ui, tab, page, tables, &mut cache, grid, revision, pass);
    let selection_before = grid.selection.clone().unwrap_or(0..0);
    let render_key = id.with("segment-render-caches");
    let mut render_caches = ui
        .data(|data| data.get_temp::<SegmentRenderCaches>(render_key))
        .unwrap_or_default();
    if render_caches.revision != revision {
        render_caches = SegmentRenderCaches {
            revision,
            ..SegmentRenderCaches::default()
        };
    }
    SegmentPass {
        spans,
        cache,
        render_caches,
        revision,
        selection_before,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_segment_items(
    ui: &mut Ui,
    tab: &Tab,
    tokens: &Tokens,
    font_size: f32,
    width: f32,
    page: &Page,
    images: &mut Images,
    tex: &mut TexService,
    spans: &CachedSpans,
    tables: &[table_model::TableBlock],
    items: &[VirtualItem],
    grid: &mut EditorState,
    replacements: &mut Vec<(Range<usize>, String)>,
    cache: &mut VirtualCache,
    render_caches: &mut SegmentRenderCaches,
    clip: Rect,
    margin: f32,
    frame: &mut SegmentFrame,
) {
    let id = edit_id(tab.id);
    for (index, item) in items.iter().enumerate() {
        let top = ui.cursor().top();
        let entry = &cache.entries[index];
        let estimate = entry.height.unwrap_or(entry.estimate);
        if !segment_item_active(ui, id, item, grid, page, clip, margin, top, entry) {
            ui.add_space(estimate.max(1.0));
            continue;
        }
        draw_virtual_item(
            ui,
            VirtualItemContext {
                tab,
                id,
                tokens,
                font_size,
                width,
                page,
                grid: &mut *grid,
                images: &mut *images,
                tex: &mut *tex,
                spans: spans.spans.as_slice(),
                links: spans.links.as_slice(),
                tables,
                replacements: &mut *replacements,
                render_caches: &mut *render_caches,
            },
            item,
            &mut *frame,
        );
        let measured = (ui.cursor().top() - top).max(1.0);
        cache.entries[index].height = Some(measured);
        frame.note_visible(clip, top, measured, &item.range);
    }
}

/// Whether an off-screen item must still be drawn: it owns focus, a pending
/// selection points into it, or it lies in the viewport.
#[allow(clippy::too_many_arguments)]
fn segment_item_active(
    ui: &Ui,
    id: egui::Id,
    item: &VirtualItem,
    grid: &EditorState,
    page: &Page,
    clip: Rect,
    margin: f32,
    top: f32,
    entry: &VirtualEntry,
) -> bool {
    let pending = grid
        .pending
        .as_ref()
        .is_some_and(|pending| item_has_pending(item, pending));
    if pending {
        return true;
    }
    // Only a widget that still owns focus may pin its off-screen item in the
    // layout; the last active index alone goes stale when focus leaves.
    if virtual_item_focused(ui, id, item.kind, grid) {
        return true;
    }
    item_visible(
        page.virtualize,
        top,
        entry.height,
        entry.estimate,
        clip,
        margin,
    )
}

/// All shared state needed while drawing one virtual item.
struct VirtualItemContext<'a> {
    tab: &'a Tab,
    id: egui::Id,
    tokens: &'a Tokens,
    font_size: f32,
    width: f32,
    page: &'a Page,
    grid: &'a mut EditorState,
    images: &'a mut Images,
    tex: &'a mut TexService,
    spans: &'a [markdown::Span],
    links: &'a [markdown::Link],
    tables: &'a [table_model::TableBlock],
    replacements: &'a mut Vec<(Range<usize>, String)>,
    render_caches: &'a mut SegmentRenderCaches,
}

fn draw_virtual_item(
    ui: &mut Ui,
    mut ctx: VirtualItemContext,
    item: &VirtualItem,
    frame: &mut SegmentFrame,
) {
    match item.kind {
        VirtualKind::Segment(segment_index) => {
            if let Some(rect) = segment_editor(ui, &mut ctx, &item.range, segment_index, frame) {
                frame.target_rect = Some(rect);
            }
        }
        VirtualKind::Table(table_index) => {
            let table = &ctx.tables[table_index];
            let output = show_virtual_table(
                ui,
                ctx.tab,
                ctx.id,
                table_index,
                table,
                ctx.tokens,
                ctx.font_size,
                ctx.width,
                ctx.grid,
                ctx.page,
                ctx.links,
                ctx.tex,
                ctx.replacements,
                &mut frame.selection_rect,
                &mut frame.caret_rect,
                &mut frame.caret_char,
            );
            if let Some(action) = output.action {
                frame.table_action = Some((table.range.start, action));
            }
            if output.handled {
                ctx.grid.pending = None;
                if let Some(rect) = output.scroll
                    && !ctx.page.restore_scroll
                {
                    ui.scroll_to_rect(rect, Some(Align::Center));
                    frame.target_rect = Some(rect);
                }
            }
        }
    }
}

/// Writes the frame's results back to the shell, caches and editor state.
#[allow(clippy::too_many_arguments)]
fn finish_segmented_pass(
    ui: &Ui,
    tab: &mut Tab,
    id: egui::Id,
    page: &Page,
    revision: u64,
    selection_before: Range<usize>,
    replacements: Vec<(Range<usize>, String)>,
    cache: &mut VirtualCache,
    render_caches: SegmentRenderCaches,
    grid: &mut EditorState,
    mut frame: SegmentFrame,
) {
    if !page.readonly && !page.source {
        handle_pointer_drag(ui, grid, &frame.drag_geoms, &mut frame.selection_rect);
    }
    apply_segment_replacements(tab, grid, replacements, &selection_before, revision);
    // A pending selection belongs to this frame's widgets; clear it before a
    // toolbar action may request a fresh one through `invalidate`.
    grid.pending = None;
    run_table_toolbar_action(ui, tab, id, frame.table_action.take(), grid);
    tab.visible_lines = frame.visible_range.map(|(start, end)| {
        let top_line = line_number_at_byte(&tab.text, start);
        let bot_line = line_number_at_byte(&tab.text, end);
        top_line..bot_line + 1
    });
    tab.selection_rect = frame.selection_rect;
    tab.caret_rect = frame.caret_rect;
    follow_typewriter(ui, id, page.typewriter, frame.caret_rect, frame.caret_char);
    step_virtual_scroll(ui, frame.target_rect, &mut cache.scroll);
    ui.data_mut(|data| data.insert_temp(virtual_cache_id(id), cache.clone()));
    ui.data_mut(|data| data.insert_temp(id.with("segment-render-caches"), render_caches));
    table_grid::store_state(ui.ctx(), id, grid.clone());
}

/// Builds a segment's layout job from pre-parsed spans and image/formula
/// reserve rows.
#[allow(clippy::too_many_arguments)]
fn segment_layout_job(
    ui: &Ui,
    text: &str,
    spans: &[markdown::Span],
    reveal: &Range<usize>,
    picture_rows: &[layout::Reserve],
    tokens: &Tokens,
    font_size: f32,
    width: f32,
    focus: bool,
    reserve_rows: bool,
) -> LayoutJob {
    let mut job = layout::job_revealing(text, spans, tokens, font_size, width, reveal);
    if reserve_rows {
        layout::image_rows(&mut job, picture_rows);
    }
    layout::align_markers(&mut job, spans, &|piece, format| measure(ui, piece, format));
    if focus {
        layout::dim_outside(&mut job, reveal, tokens);
    }
    job
}

#[allow(clippy::too_many_arguments)]
fn layout_segment_galley(
    ui: &Ui,
    text: &str,
    spans: &[markdown::Span],
    reveal: &Range<usize>,
    picture_rows: &[layout::Reserve],
    tokens: &Tokens,
    font_size: f32,
    width: f32,
    focus: bool,
) -> Arc<Galley> {
    layout::hang_fitted(width, spans, |wrap| {
        let job = segment_layout_job(
            ui,
            text,
            spans,
            reveal,
            picture_rows,
            tokens,
            font_size,
            wrap,
            focus,
            true,
        );
        ui.fonts(|fonts| fonts.layout_job(job))
    })
}

#[allow(clippy::too_many_arguments)]
fn layout_segment_edited(
    ui: &Ui,
    text: &str,
    original: &str,
    spans: &[markdown::Span],
    reveal: &Range<usize>,
    picture_rows: &[layout::Reserve],
    tokens: &Tokens,
    font_size: f32,
    width: f32,
    focus: bool,
) -> Arc<Galley> {
    let fallback;
    // A keystroke is applied to the segment inside TextEdit before it is
    // written back to the document. Spans and reserved rows measured from the
    // old slice no longer cover that buffer, so lay out this one frame from
    // the edited text alone; the next frame reparses the document.
    let (spans, reserve_rows) = if text == original {
        (spans, true)
    } else {
        fallback = parse_spans(text, false);
        (fallback.as_slice(), false)
    };
    layout::hang_fitted(width, spans, |wrap| {
        let job = segment_layout_job(
            ui,
            text,
            spans,
            reveal,
            picture_rows,
            tokens,
            font_size,
            wrap,
            focus,
            reserve_rows,
        );
        ui.fonts(|fonts| fonts.layout_job(job))
    })
}

/// Draws the segment's links, images and formulas over its laid-out text.
#[allow(clippy::too_many_arguments)]
fn segment_media(
    ui: &Ui,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    document: &str,
    global: &Range<usize>,
    all_links: &[markdown::Link],
    pictures: &[Picture],
    formulas: &[Formula],
    width: f32,
    tokens: &Tokens,
    font_size: f32,
    images: &mut Images,
) {
    open_clicked_link(
        ui,
        &output.response,
        &output.galley,
        output.galley_pos,
        |index| hovered_link_span(document, all_links, Some(global), index),
    );
    draw_pictures(
        ui,
        &output.galley,
        output.galley_pos,
        pictures,
        width,
        tokens,
        images,
    );
    draw_formulas(
        ui,
        &output.galley,
        output.galley_pos,
        formulas,
        width,
        tokens,
        font_size,
    );
}

/// Records and writes back the replacements collected during the segmented
/// pass, returning whether the document text changed.
fn apply_segment_replacements(
    tab: &mut Tab,
    grid: &mut EditorState,
    mut replacements: Vec<(Range<usize>, String)>,
    selection_before: &Range<usize>,
    revision: u64,
) -> bool {
    let edited = !replacements.is_empty();
    if edited {
        let after_selection = grid
            .selection
            .clone()
            .unwrap_or_else(|| selection_before.clone());
        table_grid::record_replacements(
            grid,
            &tab.text,
            &replacements,
            selection_before.clone(),
            after_selection,
        );
    }
    replacements.sort_by(|a, b| b.0.start.cmp(&a.0.start).then(b.0.end.cmp(&a.0.end)));
    for (range, text) in replacements {
        if tab.text.get(range.clone()).is_some() {
            tab.text.replace_range(range, &text);
        }
    }
    if tab.revision == revision && edited {
        tab.edited();
    }
    edited
}

/// Shows one virtual table and folds its output into the segmented frame.
#[allow(clippy::too_many_arguments)]
fn show_virtual_table(
    ui: &mut Ui,
    tab: &Tab,
    id: egui::Id,
    table_index: usize,
    table: &table_model::TableBlock,
    tokens: &Tokens,
    font_size: f32,
    width: f32,
    grid: &mut EditorState,
    page: &Page,
    links: &[markdown::Link],
    tex: &mut TexService,
    replacements: &mut Vec<(Range<usize>, String)>,
    selection_rect: &mut Option<Rect>,
    caret_rect: &mut Option<Rect>,
    caret_char: &mut Option<usize>,
) -> table_grid::TableOutput {
    let pending = grid.pending.clone();
    let output = table_grid::show_table(
        ui,
        id,
        &tab.text,
        table_index,
        table,
        tokens,
        font_size,
        width,
        grid,
        pending.as_ref(),
        page.readonly,
        page.lang,
        page.found.as_ref(),
        page.focus,
        links,
        tex,
    );
    *selection_rect = selection_rect.or(output.selection_rect);
    *caret_rect = caret_rect.or(output.caret_rect);
    *caret_char = caret_char.or(output.caret_char);
    for edit in &output.edits {
        replacements.push((edit.range.clone(), edit.encoded.clone()));
    }
    output
}

/// Whether a virtual item is visible in the viewport, respecting the page's
/// virtualization choice.
fn item_visible(
    virtualize: bool,
    top: f32,
    height: Option<f32>,
    estimate: f32,
    clip: Rect,
    margin: f32,
) -> bool {
    !virtualize || virtual_item_visible(top, height, estimate, clip, margin)
}

/// Whether an off-screen virtual item must still be laid out because it owns
/// keyboard focus.
fn virtual_item_focused(ui: &Ui, id: egui::Id, kind: VirtualKind, grid: &EditorState) -> bool {
    match kind {
        VirtualKind::Segment(segment) => {
            grid.active_segment == Some(segment)
                && grid.active_cell.is_none()
                && ui.memory(|memory| {
                    memory.has_focus(table_grid::segment_id(id, grid.epoch, segment))
                })
        }
        VirtualKind::Table(table) => grid
            .active_cell
            .filter(|cell| cell.table == table)
            .is_some_and(|cell| {
                ui.memory(|memory| memory.has_focus(table_grid::cell_id(id, grid.epoch, cell)))
            }),
    }
}

/// Resolves the page's jump request against the segmented document and, when
/// there is no new jump, re-issues the pending selection of an in-flight
/// virtual scroll until the user takes over.
#[allow(clippy::too_many_arguments)]
fn apply_segmented_jump(
    ui: &Ui,
    tab: &Tab,
    page: &Page,
    tables: &[table_model::TableBlock],
    cache: &mut VirtualCache,
    grid: &mut EditorState,
    revision: u64,
    pass: u64,
) {
    let jump = page.jump.as_ref().and_then(|jump| {
        let range = match jump {
            Jump::Line(line) => {
                let start = line_start(&tab.text, *line);
                start..start
            }
            Jump::Range(range) => {
                char_index(&tab.text, range.start)..char_index(&tab.text, range.end)
            }
        };
        let range = snap_segmented_range(&tab.text, tables, range)?;
        Some(table_grid::PendingSelection {
            range,
            focus: page.found.is_none(),
        })
    });
    if let Some(jump) = jump {
        cache.scroll = Some(VirtualScroll {
            range: jump.range.clone(),
            last_y: None,
            stable: 0,
            frames: 0,
            revision,
            epoch: grid.epoch,
            pass,
        });
        grid.pending = Some(jump);
    } else if let Some(scroll) = cache.scroll.clone() {
        // A command's pending selection outranks the correction pass, and a
        // correction only belongs to the document state that started it.
        let stale = grid.pending.is_some()
            || !page.virtualize
            || scroll.revision != revision
            || scroll.epoch != grid.epoch
            || pass.saturating_sub(scroll.pass) > 1;
        // A held key or button may be what triggered this jump (Enter in the
        // find bar, a click in the outline). Only new input takes over; key
        // repeats belong to the key that is already down.
        let manual = ui.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Text(_)
                        | egui::Event::Key {
                            pressed: true,
                            repeat: false,
                            ..
                        }
                        | egui::Event::PointerButton { pressed: true, .. }
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Ime(_)
                        | egui::Event::Touch { .. }
                )
            })
        });
        if stale || manual {
            cache.scroll = None;
        } else {
            grid.pending = Some(table_grid::PendingSelection {
                range: scroll.range,
                focus: false,
            });
        }
    }
}

/// Applies a table toolbar button clicked during the segmented pass after the
/// frame's in-place replacements have been written back to the document.
fn run_table_toolbar_action(
    ui: &Ui,
    tab: &mut Tab,
    id: egui::Id,
    action: Option<(usize, table_grid::TableToolbarAction)>,
    grid: &mut EditorState,
) {
    let Some((table_start, action)) = action else {
        return;
    };
    table_grid::store_state(ui.ctx(), id, grid.clone());
    let fallback = char_index(&tab.text, table_start);
    let selection = grid.selection.clone().unwrap_or(fallback..fallback);
    let outcome = match action {
        table_grid::TableToolbarAction::AddRow => crate::commands::table_edit(
            &tab.text,
            selection.clone(),
            crate::commands::TableEdit::RowBelow,
        ),
        table_grid::TableToolbarAction::DeleteRow => crate::commands::table_edit(
            &tab.text,
            selection.clone(),
            crate::commands::TableEdit::DeleteRow,
        ),
        table_grid::TableToolbarAction::AddColumn => crate::commands::table_edit(
            &tab.text,
            selection.clone(),
            crate::commands::TableEdit::ColumnAfter,
        ),
        table_grid::TableToolbarAction::DeleteColumn => crate::commands::table_edit(
            &tab.text,
            selection.clone(),
            crate::commands::TableEdit::DeleteColumn,
        ),
        table_grid::TableToolbarAction::Align(align) => {
            crate::commands::align_column(&tab.text, selection.clone(), align)
        }
    };
    if let Some(outcome) = outcome {
        let before_text = tab.text.clone();
        tab.text = outcome.text;
        tab.edited();
        table_grid::invalidate(ui.ctx(), id, Some(outcome.selection.clone()));
        feed_undo(
            ui.ctx(),
            id,
            &before_text,
            selection,
            &tab.text,
            outcome.selection,
        );
        *grid = table_grid::load_state(ui.ctx(), id);
    }
}

/// Keeps the caret's line centered while typewriter mode is on, and clears
/// the remembered position when it is switched off.
fn follow_typewriter(
    ui: &Ui,
    id: egui::Id,
    typewriter: bool,
    caret_rect: Option<Rect>,
    caret_char: Option<usize>,
) {
    let seen = egui::Id::new(("typewriter", id));
    if typewriter {
        if let (Some(rect), Some(at)) = (caret_rect, caret_char) {
            let last: Option<usize> = ui.data(|data| data.get_temp(seen));
            if last != Some(at) {
                ui.data_mut(|data| data.insert_temp(seen, at));
                ui.scroll_to_rect(rect, Some(Align::Center));
            }
        }
    } else {
        ui.data_mut(|data| data.remove::<usize>(seen));
    }
}

/// Advances a virtual scroll correction pass; returns whether another frame
/// is needed to keep the target centered.
fn step_virtual_scroll(ui: &Ui, target: Option<Rect>, scroll: &mut Option<VirtualScroll>) {
    let mut keep_scrolling = false;
    if let Some(rect) = target
        && let Some(scroll) = scroll.as_mut()
    {
        scroll.frames = scroll.frames.saturating_add(1);
        let y = rect.center().y;
        if scroll
            .last_y
            .is_some_and(|last_y| (last_y - y).abs() <= 0.5)
        {
            scroll.stable += 1;
        } else {
            scroll.stable = 0;
            scroll.last_y = Some(y);
        }
        keep_scrolling = scroll.stable < 2 && scroll.frames < MAX_VIRTUAL_SCROLL_FRAMES;
    }
    if keep_scrolling {
        if let Some(scroll) = scroll.as_mut() {
            scroll.pass = ui.ctx().cumulative_pass_nr();
        }
        ui.ctx().request_repaint();
    } else {
        *scroll = None;
    }
}

/// Everything a segment needs to lay out and draw itself for one frame.
struct SegmentSetup<'a> {
    original: &'a str,
    global_start: usize,
    widget_id: egui::Id,
    local: String,
    target: Option<Range<usize>>,
    local_spans: Vec<markdown::Span>,
    reveal: Range<usize>,
    pictures: Pictures,
    formulas: Formulas,
    picture_rows: Vec<layout::Reserve>,
}

/// Collects the segment's slice, pending selection, spans, caches and media
/// before the layout pass.
fn prepare_segment<'a>(
    ui: &mut Ui,
    ctx: &mut VirtualItemContext<'a>,
    global: &Range<usize>,
    index: usize,
) -> SegmentSetup<'a> {
    let tab = ctx.tab;
    let original = &tab.text[global.clone()];
    let global_start = char_index(&tab.text, global.start);
    let widget_id = table_grid::segment_id(ctx.id, ctx.grid.epoch, index);
    let mut state = TextEditState::load(ui.ctx(), widget_id).unwrap_or_default();
    let target = segment_pending_target(original, global_start, ctx.grid.pending.as_ref());
    apply_segment_target(
        ui,
        ctx.grid,
        &mut state,
        widget_id,
        index,
        global_start,
        target.as_ref(),
    );

    let local_spans = segment_spans(ctx.spans, global);
    // Only the segment holding the caret may reveal its Markdown source. A
    // segment's stored cursor survives blur, so reading it unconditionally
    // would keep media on that old line in source mode.
    let pending_focus = target.is_some()
        && ctx
            .grid
            .pending
            .as_ref()
            .is_some_and(|pending| pending.focus);
    let focused = pending_focus || ui.memory(|memory| memory.has_focus(widget_id));
    let reveal = segment_reveal(original, &state, focused);
    let segment_key = (global.start, global.end);
    let (image_cache_entry, formula_cache_entry) = segment_cache_entries(
        ui,
        original,
        &local_spans,
        segment_key,
        ctx.tokens,
        ctx.font_size,
        ctx.tex,
        ctx.render_caches,
    );
    let pictures = pictures_cached(
        ui.ctx(),
        original,
        tab.path.as_deref(),
        &image_cache_entry,
        ctx.width,
        ctx.tokens,
        ctx.images,
        &reveal,
    );
    let formulas = formulas_cached(&formula_cache_entry, &reveal);
    let mut picture_rows = pictures.rows.clone();
    picture_rows.extend(formulas.rows.iter().cloned());
    SegmentSetup {
        original,
        global_start,
        widget_id,
        local: original.to_owned(),
        target,
        local_spans,
        reveal,
        pictures,
        formulas,
        picture_rows,
    }
}

/// Lays out the segment and paints its block chrome, returning the galley
/// that the `TextEdit` below will reuse.
fn paint_segment_layout(
    ui: &mut Ui,
    setup: &SegmentSetup,
    tokens: &Tokens,
    font_size: f32,
    width: f32,
    focus: bool,
) -> Arc<Galley> {
    // Block chrome is painted behind the text, so lay the segment out before
    // the TextEdit draws; egui's job cache serves the TextEdit the same galley.
    let origin = ui.cursor().min;
    // Build outside the font lock: `align_markers` measures through
    // `ui.fonts`, and re-entering the lock from inside it deadlocks.
    let galley = layout_segment_galley(
        ui,
        &setup.local,
        &setup.local_spans,
        &setup.reveal,
        &setup.picture_rows,
        tokens,
        font_size,
        width,
        focus,
    );
    let focus_line = focus.then(|| {
        let from =
            galley.pos_from_ccursor(CCursor::new(char_index(setup.original, setup.reveal.start)));
        let to =
            galley.pos_from_ccursor(CCursor::new(char_index(setup.original, setup.reveal.end)));
        from.union(to)
    });
    decorations::paint(
        ui,
        origin,
        &decorations::bands(&galley, &setup.local_spans, width, tokens),
        tokens,
        focus_line,
    );
    galley
}

/// Shows the segment's `TextEdit` with the cached layout, respecting
/// read-only mode.
fn show_segment_text_edit(
    ui: &mut Ui,
    setup: &mut SegmentSetup,
    tokens: &Tokens,
    font_size: f32,
    grid: &mut EditorState,
    page: &Page,
) -> (
    eframe::egui::widgets::text_edit::TextEditOutput,
    eframe::egui::layers::ShapeIdx,
    bool,
) {
    let original = setup.original;
    let local_spans = setup.local_spans.as_slice();
    let reveal = &setup.reveal;
    let picture_rows = setup.picture_rows.as_slice();
    let widget_id = setup.widget_id;
    let focus = page.focus;
    let mut layouter = |ui: &Ui, text: &str, width: f32| {
        layout_segment_edited(
            ui,
            text,
            original,
            local_spans,
            reveal,
            picture_rows,
            tokens,
            font_size,
            width,
            focus,
        )
    };
    let local = &mut setup.local;
    // Same read-only buffer as the plain page: selectable but uneditable.
    let mut readonly_text = local.as_str();
    let text: &mut dyn TextBuffer = if page.readonly {
        &mut readonly_text
    } else {
        local
    };
    table_grid::track_widget(grid, widget_id);
    let sel_slot = ui.painter().add(egui::Shape::Noop);
    let saved_cursor = ui.visuals().text_cursor.clone();
    let saved_blink = saved_cursor.blink;
    let saved_sel = ui.visuals().selection.bg_fill;
    {
        let visuals = ui.visuals_mut();
        visuals.text_cursor.stroke = Stroke::NONE;
        visuals.text_cursor.blink = false;
        visuals.selection.bg_fill = Color32::TRANSPARENT;
    }
    let output = TextEdit::multiline(text)
        .id(widget_id)
        .font(FontId::new(font_size, FontFamily::Proportional))
        .desired_width(f32::INFINITY)
        .desired_rows(1)
        .frame(false)
        .margin(Margin::ZERO)
        .lock_focus(true)
        .layouter(&mut layouter)
        .show(ui);
    {
        let visuals = ui.visuals_mut();
        visuals.text_cursor = saved_cursor;
        visuals.selection.bg_fill = saved_sel;
    }
    (output, sel_slot, saved_blink)
}

/// The scroll target and its screen-space rect for a jump into this segment.
fn segment_scroll_target(
    ui: &Ui,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    target: Option<&Range<usize>>,
) -> Option<Rect> {
    let caret = target?.start;
    let rect = output
        .galley
        .pos_from_ccursor(CCursor::new(caret))
        .translate(output.galley_pos.to_vec2());
    ui.scroll_to_rect(rect, Some(Align::Center));
    Some(rect)
}

// The editor passes its current view context straight through, as the
// segmented loop does; grouping these values again would duplicate it.
fn segment_editor(
    ui: &mut Ui,
    ctx: &mut VirtualItemContext<'_>,
    global: &Range<usize>,
    index: usize,
    frame: &mut SegmentFrame,
) -> Option<Rect> {
    let mut setup = prepare_segment(ui, ctx, global, index);
    let focus = ctx.page.focus;
    paint_segment_layout(ui, &setup, ctx.tokens, ctx.font_size, ctx.width, focus);
    let (output, sel_slot, blink_enabled) = show_segment_text_edit(
        ui,
        &mut setup,
        ctx.tokens,
        ctx.font_size,
        ctx.grid,
        ctx.page,
    );
    let edited = segment_edited(ctx.grid, &output, ctx.page.readonly);
    // A segment widget counts characters in its own text: map the clicked
    // character back into the document before resolving the link there.
    if !edited {
        segment_media(
            ui,
            &output,
            &ctx.tab.text,
            global,
            ctx.links,
            &setup.pictures.drawn,
            &setup.formulas.drawn,
            ctx.width,
            ctx.tokens,
            ctx.font_size,
            ctx.images,
        );
    }
    let picked_lang = segment_code_controls(
        ui,
        &output,
        &setup.local_spans,
        setup.widget_id,
        ctx.width,
        ctx.tokens,
        ctx.page,
        edited,
    );
    let task_box = segment_task_box(
        ui,
        &output,
        &setup.local_spans,
        setup.original,
        edited,
        ctx.page,
    );
    let (changed_now, rewrote_fence) = collect_segment_edit(
        ui,
        ctx.grid,
        ctx.replacements,
        global,
        setup.original,
        &setup.local,
        setup.global_start,
        setup.widget_id,
        edited,
        task_box,
        picked_lang,
        output.cursor_range,
    );
    segment_cursor_updates(
        ui,
        ctx.grid,
        &output,
        sel_slot,
        blink_enabled,
        ctx.font_size,
        ctx.page.readonly,
        setup.global_start,
        &setup.local,
        ctx.tokens,
        setup.widget_id,
        index,
        rewrote_fence,
        &mut frame.caret_rect,
        &mut frame.selection_rect,
        &mut frame.caret_char,
    );
    if !changed_now {
        segment_find_matches(ui, &output, global, ctx.page.found.as_ref(), ctx.tokens);
    }
    finish_segment(
        ui,
        &output,
        &setup,
        &mut frame.drag_geoms,
        !ctx.page.restore_scroll,
    )
}

/// Whether the segment's text changed this frame; an edit or click also
/// clears any cross-segment selection.
fn segment_edited(
    grid: &mut EditorState,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    readonly: bool,
) -> bool {
    let edited = !readonly && output.response.changed();
    if grid.cross_selection
        && (edited || output.response.clicked() || output.response.double_clicked())
    {
        grid.cross_selection = false;
        grid.selection_anchor = None;
        grid.drag_anchor = None;
    }
    edited
}

/// Records this segment's drag geometry and scrolls to a jump target inside
/// it, returning that target's screen-space rect.
fn finish_segment(
    ui: &Ui,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    setup: &SegmentSetup,
    drag_geoms: &mut Vec<DragGeom>,
    scroll: bool,
) -> Option<Rect> {
    let local_chars = setup.local.chars().count();
    drag_geoms.push(DragGeom {
        global_chars: setup.global_start..setup.global_start + local_chars,
        galley: output.galley.clone(),
        galley_pos: output.galley_pos,
        rect: output.response.rect,
    });
    if scroll {
        segment_scroll_target(ui, output, setup.target.as_ref())
    } else {
        None
    }
}

/// Trims a pending whole-document selection to this segment's local character
/// range, or `None` when it does not belong to the segment at all.
fn segment_pending_target(
    original: &str,
    global_start: usize,
    pending: Option<&table_grid::PendingSelection>,
) -> Option<Range<usize>> {
    pending.and_then(|pending| {
        let start = pending.range.start.checked_sub(global_start)?;
        let end = pending.range.end.checked_sub(global_start)?;
        let local_chars = original.chars().count();
        (start <= local_chars && end <= local_chars && pending.range.start >= global_start)
            .then_some(start..end)
    })
}

/// Stores a pending selection in the segment's `TextEditState` and moves the
/// grid's active segment and selection to match it.
fn apply_segment_target(
    ui: &mut Ui,
    grid: &mut EditorState,
    state: &mut TextEditState,
    widget_id: egui::Id,
    index: usize,
    global_start: usize,
    target: Option<&Range<usize>>,
) {
    if let Some(range) = target {
        let range = if range.is_empty() {
            CCursorRange::one(CCursor::new(range.start))
        } else {
            CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end))
        };
        state.cursor.set_char_range(Some(range));
        state.clone().store(ui.ctx(), widget_id);
        if grid.pending.as_ref().is_some_and(|pending| pending.focus) {
            ui.memory_mut(|memory| memory.request_focus(widget_id));
        }
        grid.active_segment = Some(index);
        grid.active_cell = None;
        if !grid.cross_selection {
            grid.selection =
                Some((global_start + range.primary.index)..(global_start + range.primary.index));
        }
    } else if state.cursor.char_range().is_none() {
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(0))));
        state.clone().store(ui.ctx(), widget_id);
    }
}

/// Re-bases the document spans overlapping `global` onto the segment slice.
fn segment_spans(all_spans: &[markdown::Span], global: &Range<usize>) -> Vec<markdown::Span> {
    let span_start = all_spans.partition_point(|span| span.range.end <= global.start);
    all_spans[span_start..]
        .iter()
        .take_while(|span| span.range.start < global.end)
        .filter(|span| global.start < span.range.end)
        .filter_map(|span| {
            Some(markdown::Span {
                range: span.range.start.saturating_sub(global.start)
                    ..span.range.end.min(global.end).checked_sub(global.start)?,
                style: span.style,
            })
        })
        .collect()
}

/// The line range the focused segment reveals as Markdown source; an
/// unfocused segment reveals nothing.
fn segment_reveal(original: &str, state: &TextEditState, focused: bool) -> Range<usize> {
    if focused {
        state
            .cursor
            .char_range()
            .map_or(original.len()..original.len(), |range| {
                line_at(original, range.primary.index)
            })
    } else {
        original.len()..original.len()
    }
}

/// Looks up or builds this segment's image and formula caches.
#[allow(clippy::too_many_arguments)]
fn segment_cache_entries(
    ui: &Ui,
    original: &str,
    local_spans: &[markdown::Span],
    segment_key: (usize, usize),
    tokens: &Tokens,
    font_size: f32,
    tex: &mut TexService,
    render_caches: &mut SegmentRenderCaches,
) -> (Arc<ImageCache>, Arc<FormulaCache>) {
    let image_cache_entry = render_caches
        .images
        .entry(segment_key)
        .or_insert_with(|| Arc::new(build_image_cache(original, local_spans)))
        .clone();
    let tokens_hash = render_token_hash(tokens);
    let tex_epoch = tex.epoch();
    let formula_cache_entry = match render_caches.formulas.get(&segment_key) {
        Some(cached)
            if cached.font_size == font_size.to_bits()
                && cached.tokens_hash == tokens_hash
                && cached.tex_epoch == tex_epoch =>
        {
            cached.clone()
        }
        _ => {
            let built = Arc::new(build_formula_cache(
                ui,
                original,
                local_spans,
                tokens,
                font_size,
                tex,
            ));
            render_caches.formulas.insert(segment_key, built.clone());
            built
        }
    };
    (image_cache_entry, formula_cache_entry)
}

/// Draws a code block's hover controls and returns the chosen fence language.
#[allow(clippy::too_many_arguments)]
fn segment_code_controls(
    ui: &mut Ui,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    local_spans: &[markdown::Span],
    widget_id: egui::Id,
    width: f32,
    tokens: &Tokens,
    page: &Page,
    edited: bool,
) -> Option<(usize, String)> {
    if edited {
        return None;
    }
    let s = crate::strings(page.lang);
    decorations::code_block_controls(
        ui,
        widget_id,
        output.galley_pos,
        &output.galley,
        local_spans,
        width,
        tokens,
        s.copy_code,
        s.copied_code,
        s.code_language_plain,
        s.code_language_hint,
        page.readonly,
    )
}

/// Returns the task box range clicked inside this segment, if any.
fn segment_task_box(
    ui: &Ui,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    local_spans: &[markdown::Span],
    original: &str,
    edited: bool,
    page: &Page,
) -> Option<Range<usize>> {
    (!edited && !page.readonly && output.response.clicked())
        .then(|| clicked_task_box(ui, &output.galley, output.galley_pos, local_spans, original))
        .flatten()
}

/// Records text, task-box, or code-fence edits from one segment into
/// `replacements`, and returns whether text changed and whether the fence
/// language rewrite already updated the active range.
#[allow(clippy::too_many_arguments)]
fn collect_segment_edit(
    ui: &Ui,
    grid: &mut EditorState,
    replacements: &mut Vec<(Range<usize>, String)>,
    global: &Range<usize>,
    original: &str,
    local: &str,
    global_start: usize,
    widget_id: egui::Id,
    edited: bool,
    task_box: Option<Range<usize>>,
    picked_lang: Option<(usize, String)>,
    cursor_range: Option<eframe::egui::text_selection::CursorRange>,
) -> (bool, bool) {
    let mut changed_now = edited || task_box.is_some();
    let mut rewrote_fence = false;
    if edited {
        replacements.push((global.clone(), local.to_owned()));
    } else if let Some(range) = task_box {
        let checked = &original[range.clone()] != "[ ]";
        let mut updated = original.to_owned();
        updated.replace_range(range, if checked { "[ ]" } else { "[x]" });
        replacements.push((global.clone(), updated));
    } else if let Some((local_start, new_lang)) = picked_lang
        && let Some(rewrite) = decorations::rewrite_fence_language(original, local_start, &new_lang)
    {
        changed_now = true;
        rewrote_fence = true;
        let old_line =
            char_index(original, rewrite.line.start)..char_index(original, rewrite.line.end);
        if let Some(selection) = cursor_range.map(|cursor| cursor.as_sorted_char_range()) {
            let adjusted =
                adjust_range_for_rewrite(selection, old_line, rewrite.old_chars, rewrite.new_chars);
            table_grid::store_cursor(ui.ctx(), widget_id, adjusted.clone());
            grid.selection = Some(global_start + adjusted.start..global_start + adjusted.end);
        }
        let end_char = global_start + rewrite.text.chars().count();
        grid.active_range = Some(global_start..end_char);
        grid.history = Some(table_grid::HistoryAnchor {
            widget: widget_id,
            range: global_start..end_char,
            text: rewrite.text.clone(),
        });
        replacements.push((global.clone(), rewrite.text));
    }
    (changed_now, rewrote_fence)
}

/// Updates the frame's caret/selection rectangles and the grid's active
/// range/history from a segment's `TextEdit` output.
#[allow(clippy::too_many_arguments)]
fn segment_cursor_updates(
    ui: &Ui,
    grid: &mut EditorState,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    sel_slot: eframe::egui::layers::ShapeIdx,
    blink_enabled: bool,
    font_size: f32,
    readonly: bool,
    global_start: usize,
    local: &str,
    tokens: &Tokens,
    widget_id: egui::Id,
    index: usize,
    rewrote_fence: bool,
    caret_rect: &mut Option<Rect>,
    selection_rect: &mut Option<Rect>,
    caret_char: &mut Option<usize>,
) {
    let (caret, selection, cursor_index) = edit_cursor_rects(
        output.response.has_focus(),
        output.cursor_range,
        &output.galley,
        output.galley_pos,
        ui.clip_rect(),
    );
    if let Some(caret) = caret {
        *caret_rect = Some(caret);
    }
    if let Some(selection) = selection
        && !grid.cross_selection
    {
        *selection_rect = Some(selection);
    }
    if let Some(local_cursor) = cursor_index {
        *caret_char = Some(global_start + local_cursor);
    }
    if grid.cross_selection {
        if let Some(selected) = grid.selection.clone() {
            let local_len = local.chars().count();
            let start = selected.start.saturating_sub(global_start).min(local_len);
            let end = selected.end.saturating_sub(global_start).min(local_len);
            if start < end
                && selected.end > global_start
                && selected.start < global_start + local_len
            {
                let (shapes, bounds) =
                    selection_shapes(&output.galley, output.galley_pos, start..end, tokens);
                if !shapes.is_empty() {
                    ui.painter().set(sel_slot, egui::Shape::Vec(shapes));
                }
                if let Some(rect) = bounds {
                    *selection_rect = Some(selection_rect.map_or(rect, |old| old.union(rect)));
                }
            }
        }
    } else {
        if output.response.has_focus()
            && let Some(cr) = output.cursor_range
        {
            let range = cr.as_sorted_char_range();
            if !range.is_empty() {
                let (shapes, _) =
                    selection_shapes(&output.galley, output.galley_pos, range, tokens);
                if !shapes.is_empty() {
                    ui.painter().set(sel_slot, egui::Shape::Vec(shapes));
                }
            }
        }
        paint_document_caret(ui, output, tokens, font_size, blink_enabled, readonly);
    }
    if output.response.has_focus() {
        grid.active_segment = Some(index);
        grid.active_cell = None;
        if !rewrote_fence {
            let end_char = global_start + local.chars().count();
            grid.active_range = Some(global_start..end_char);
            grid.history = Some(table_grid::HistoryAnchor {
                widget: widget_id,
                range: global_start..end_char,
                text: local.to_owned(),
            });
            if !grid.cross_selection
                && let Some(range) = output
                    .cursor_range
                    .map(|cursor| cursor.as_sorted_char_range())
            {
                grid.selection = Some(global_start + range.start..global_start + range.end);
            }
        }
    }
}

/// Paints the find bar's matches that fall inside this segment.
fn segment_find_matches(
    ui: &Ui,
    output: &eframe::egui::widgets::text_edit::TextEditOutput,
    global: &Range<usize>,
    found: Option<&Found>,
    tokens: &Tokens,
) {
    let Some(found) = found else {
        return;
    };
    let mut matches = Vec::new();
    let mut current = None;
    // Matches are sorted by byte range; skip everything before this
    // segment instead of walking the whole document for each segment.
    let first = found
        .matches
        .partition_point(|range| range.end <= global.start);
    for (index, range) in found.matches.iter().enumerate().skip(first) {
        if range.start >= global.end {
            break;
        }
        if range.start < global.start || range.end > global.end {
            continue;
        }
        if Some(index) == found.current {
            current = Some(matches.len());
        }
        matches.push((range.start - global.start)..(range.end - global.start));
    }
    let local_found = Found { matches, current };
    paint_matches(ui, output.galley_pos, &output.galley, &local_found, tokens);
}

/// Returns `true` when `byte` falls inside document-leading YAML front matter
/// or a fenced code block, where block slash triggers should stay inactive.
pub fn byte_in_code_or_front_matter(text: &str, byte: usize) -> bool {
    if markdown::front_matter(text).is_some_and(|range| byte < range.end) {
        return true;
    }
    let mut open_fence: Option<(char, usize)> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let start = offset;
        let end = offset + line.len();
        offset = end;
        let trimmed = line.trim_start();
        let fence = trimmed
            .chars()
            .next()
            .filter(|ch| *ch == '`' || *ch == '~')
            .map(|ch| {
                let len = trimmed.chars().take_while(|c| *c == ch).count();
                (ch, len)
            })
            .filter(|&(_, len)| len >= 3);
        let in_this_line = match open_fence {
            Some((ch, len)) => {
                if let Some((fch, flen)) = fence
                    && fch == ch
                    && flen >= len
                    && trimmed[flen..].chars().all(char::is_whitespace)
                {
                    open_fence = None;
                }
                true
            }
            None => {
                if let Some(f) = fence {
                    open_fence = Some(f);
                    true
                } else {
                    false
                }
            }
        };
        if byte >= start && byte < end {
            return in_this_line;
        }
    }
    open_fence.is_some()
}

/// Current selection in whole-document character offsets.
pub fn selection(ctx: &egui::Context, id: egui::Id) -> Range<usize> {
    let state = table_grid::load_state(ctx, id);
    if state.segmented {
        return state.selection.unwrap_or(0..0);
    }
    char_selection(ctx, id)
}

/// Requests a whole-document character selection in the grid or a segment.
pub fn select_chars(ctx: &egui::Context, id: egui::Id, range: Range<usize>, focus: bool) {
    if table_grid::load_state(ctx, id).segmented {
        table_grid::request_selection(ctx, id, range, focus);
    } else {
        store_char_selection(ctx, id, range);
    }
}

/// Stores a saved caret position without moving keyboard focus. Call before
/// the page's first frame so segmented editors pick it up while initializing.
pub fn restore_cursor(ctx: &egui::Context, id: egui::Id, cursor: usize) {
    if table_grid::load_state(ctx, id).segmented {
        table_grid::request_selection(ctx, id, cursor..cursor, false);
    } else {
        store_page_cursor(ctx, id, cursor..cursor);
    }
}

/// Inline formats that cover a selection, for the floating toolbar's active
/// states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectionFormats {
    pub strong: bool,
    pub emphasis: bool,
    pub strikethrough: bool,
    pub inline_code: bool,
    pub inline_math: bool,
    pub link: bool,
}

/// The inline formats covering every non-whitespace character of `selection`.
/// Huge selections return none so the toolbar never walks a whole document on
/// every frame.
pub fn selection_formats(
    ctx: &egui::Context,
    tab: &Tab,
    selection: Range<usize>,
) -> SelectionFormats {
    let text = &tab.text;
    let chars = text.chars().count();
    let start = selection.start.min(chars);
    let end = selection.end.min(chars);
    if start >= end || end - start > 4096 {
        return SelectionFormats::default();
    }
    let byte_start = byte_at(text, start);
    let byte_end = byte_at(text, end);
    let scan = document_scan(ctx, edit_id(tab.id), tab);
    let cached = document_spans(ctx, edit_id(tab.id), tab, &scan, false);
    let spans = &cached.spans;
    let mut span_at = spans.partition_point(|span| span.range.end <= byte_start);
    let (mut strong, mut emphasis, mut strikethrough) = (true, true, true);
    let (mut inline_code, mut inline_math, mut link) = (true, true, true);
    let mut seen = false;
    for (offset, ch) in text[byte_start..byte_end].char_indices() {
        if ch.is_whitespace() {
            continue;
        }
        let at = byte_start + offset;
        while span_at < spans.len() && spans[span_at].range.end <= at {
            span_at += 1;
        }
        let style = spans
            .get(span_at)
            .filter(|span| span.range.start <= at)
            .map(|span| span.style);
        seen = true;
        strong &= style.is_some_and(|style| style.strong);
        emphasis &= style.is_some_and(|style| style.emphasis);
        strikethrough &= style.is_some_and(|style| style.strikethrough);
        inline_code &= style.is_some_and(|style| style.inline_code);
        inline_math &= style.is_some_and(|style| style.math);
        link &= style.is_some_and(|style| style.link);
    }
    if !seen {
        return SelectionFormats::default();
    }
    SelectionFormats {
        strong,
        emphasis,
        strikethrough,
        inline_code,
        inline_math,
        link,
    }
}

/// Re-requests keyboard focus for the widget that owned it in this tab,
/// without moving its selection. A click on a floating control blurs the
/// editor; this hands focus straight back.
pub fn refocus(ctx: &egui::Context, tab: &Tab) {
    let id = edit_id(tab.id);
    let state = table_grid::load_state(ctx, id);
    let target = if state.segmented {
        state
            .active_cell
            .map(|cell| table_grid::cell_id(id, state.epoch, cell))
            .or_else(|| {
                state
                    .active_segment
                    .map(|index| table_grid::segment_id(id, state.epoch, index))
            })
    } else {
        Some(id)
    };
    if let Some(target) = target {
        ctx.memory_mut(|memory| memory.request_focus(target));
    }
}

/// Focuses the active cell/segment rather than the hidden whole-text widget.
pub fn focus(ctx: &egui::Context, tab: &Tab) {
    let id = edit_id(tab.id);
    let state = table_grid::load_state(ctx, id);
    if !state.segmented {
        ctx.memory_mut(|memory| memory.request_focus(id));
        return;
    }
    let tables = table_model::tables(&tab.text);
    let widgets = widget_ranges(&tab.text, &tables);
    let target = state
        .selection
        .clone()
        .filter(|range| {
            widgets
                .iter()
                .any(|widget| widget.start <= range.start && range.end <= widget.end)
        })
        .or_else(|| {
            let anchor = state
                .active_range
                .as_ref()
                .map(|range| range.start)
                .unwrap_or(0);
            let widget = widgets
                .iter()
                .find(|widget| widget.start <= anchor && anchor <= widget.end)
                .or_else(|| widgets.first())?;
            let at = anchor.clamp(widget.start, widget.end);
            Some(at..at)
        });
    if let Some(range) = target {
        table_grid::request_selection(ctx, id, range, true);
    }
}

/// Whether the segmented editor currently holds a selection spanning blocks.
pub fn cross_selection(ctx: &egui::Context, id: egui::Id) -> Option<Range<usize>> {
    let state = table_grid::load_state(ctx, id);
    (state.cross_selection && state.segmented).then(|| state.selection.clone().unwrap_or(0..0))
}

fn set_cross_selection(
    ctx: &egui::Context,
    id: egui::Id,
    text: &str,
    anchor: usize,
    caret: usize,
    focus_range: Option<Range<usize>>,
) {
    let chars = text.chars().count();
    let anchor = anchor.min(chars);
    let caret = caret.min(chars);
    let range = anchor.min(caret)..anchor.max(caret);
    let tables = table_model::tables(text);
    let widgets = widget_ranges(text, &tables);
    let mut state = table_grid::load_state(ctx, id);
    state.segmented = true;
    state.selection = Some(range);
    state.cross_selection = true;
    state.selection_anchor = Some(anchor);
    let target = focus_range
        .and_then(|range| widgets.iter().find(|widget| **widget == range))
        .or_else(|| {
            widgets
                .iter()
                .find(|widget| widget.start <= caret && caret <= widget.end)
        })
        .or_else(|| widgets.last());
    state.pending = target.map(|widget| table_grid::PendingSelection {
        range: caret.clamp(widget.start, widget.end)..caret.clamp(widget.start, widget.end),
        focus: true,
    });
    table_grid::store_state(ctx, id, state);
}

/// Selects the whole document in segmented mode and marks the selection as
/// spanning widgets, focusing the block holding the final caret.
pub fn select_all(ctx: &egui::Context, tab: &Tab) {
    let id = edit_id(tab.id);
    let state = table_grid::load_state(ctx, id);
    if state.segmented {
        let chars = tab.text.chars().count();
        if chars == 0 {
            return;
        }
        set_cross_selection(ctx, id, &tab.text, 0, chars, None);
        return;
    }
    let chars = tab.text.chars().count();
    select_chars(ctx, id, 0..chars, true);
}

/// Handles arrow keys that cross an editable block boundary in segmented
/// mode, extending a document-level selection for Shift+arrows. Returns true
/// when the key was consumed; arrows inside one block stay with `TextEdit`.
/// The first non-modifier arrow press in this frame, with its Shift state.
fn navigation_arrow(ctx: &egui::Context) -> Option<(egui::Key, bool)> {
    ctx.input(|input| {
        input.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if matches!(
                key,
                egui::Key::ArrowLeft
                    | egui::Key::ArrowRight
                    | egui::Key::ArrowUp
                    | egui::Key::ArrowDown
            ) && !modifiers.ctrl
                && !modifiers.alt =>
            {
                Some((*key, modifiers.shift))
            }
            _ => None,
        })
    })
}

/// Whether the caret at `caret_local` sits at the edge crossed by `key`.
fn arrow_crosses_segment_edge(
    key: egui::Key,
    caret_local: usize,
    local_len: usize,
    local: &str,
) -> bool {
    let line_of = |index: usize| local.chars().take(index).filter(|c| *c == '\n').count();
    let last_line = local.chars().filter(|c| *c == '\n').count();
    match key {
        egui::Key::ArrowLeft => caret_local == 0,
        egui::Key::ArrowRight => caret_local == local_len,
        egui::Key::ArrowUp => line_of(caret_local) == 0,
        egui::Key::ArrowDown => line_of(caret_local) == last_line,
        _ => false,
    }
}

fn handle_arrow_without_shift(
    ctx: &egui::Context,
    id: egui::Id,
    state: &EditorState,
    key: egui::Key,
    caret: usize,
) -> bool {
    let target = if matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowUp) {
        state.selection.as_ref().map_or(caret, |range| range.start)
    } else {
        state.selection.as_ref().map_or(caret, |range| range.end)
    };
    let consumed = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    if consumed {
        table_grid::request_selection(ctx, id, target..target, true);
    }
    consumed
}

fn navigation_target(
    text: &str,
    key: egui::Key,
    crossing: bool,
    caret: usize,
    prev: Option<usize>,
    next: Option<usize>,
) -> Option<usize> {
    match key {
        egui::Key::ArrowLeft | egui::Key::ArrowUp => {
            if crossing {
                prev
            } else {
                Some(caret.saturating_sub(1))
            }
        }
        egui::Key::ArrowRight | egui::Key::ArrowDown => {
            if crossing {
                next
            } else {
                Some((caret + 1).min(text.chars().count()))
            }
        }
        _ => None,
    }
}

fn cross_selection_focus_range(
    text: &str,
    ranges: &[Range<usize>],
    index: usize,
    key: egui::Key,
    crossing: bool,
) -> Option<Range<usize>> {
    if !crossing {
        return None;
    }
    let focus_index = match key {
        egui::Key::ArrowLeft | egui::Key::ArrowUp => index.checked_sub(1),
        egui::Key::ArrowRight | egui::Key::ArrowDown => {
            Some(index + 1).filter(|index| *index < ranges.len())
        }
        _ => None,
    };
    focus_index
        .and_then(|index| ranges.get(index))
        .map(|range| char_index(text, range.start)..char_index(text, range.end))
}

pub fn handle_block_navigation(ctx: &egui::Context, text: &str, id: egui::Id) -> bool {
    let state = table_grid::load_state(ctx, id);
    if !state.segmented || state.active_cell.is_some() {
        return false;
    }
    let Some(index) = state.active_segment else {
        return false;
    };
    let ranges = segments(text);
    let Some(byte_range) = ranges.get(index).cloned() else {
        return false;
    };
    let widget_start = char_index(text, byte_range.start);
    let widget_id = table_grid::segment_id(id, state.epoch, index);
    if !ctx.memory(|memory| memory.has_focus(widget_id)) {
        return false;
    }
    let Some(cursor) =
        TextEditState::load(ctx, widget_id).and_then(|state| state.cursor.char_range())
    else {
        return false;
    };
    let local = text.get(byte_range.clone()).unwrap_or_default();
    let local_len = local.chars().count();
    let caret_local = cursor.primary.index.min(local_len);
    let anchor_local = cursor.secondary.index.min(local_len);
    let caret = widget_start + caret_local;
    let anchor = widget_start + anchor_local;
    let prev = index
        .checked_sub(1)
        .and_then(|index| ranges.get(index))
        .map(|range| char_index(text, range.end));
    let next = ranges
        .get(index + 1)
        .map(|range| char_index(text, range.start));

    let Some((key, shift)) = navigation_arrow(ctx) else {
        return false;
    };
    let crossing = arrow_crosses_segment_edge(key, caret_local, local_len, local);
    let cross_active = state.cross_selection;
    if !cross_active && (!shift || !crossing) {
        return false;
    }
    if !shift {
        return handle_arrow_without_shift(ctx, id, &state, key, caret);
    }
    let Some(target) = navigation_target(text, key, crossing, caret, prev, next) else {
        return false;
    };
    if !ctx.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, key)) {
        return false;
    }
    let fixed = if cross_active {
        state.selection_anchor.unwrap_or_else(|| {
            state.selection.as_ref().map_or(anchor, |range| {
                if caret == range.start {
                    range.end
                } else {
                    range.start
                }
            })
        })
    } else {
        anchor
    };
    let focus_range = cross_selection_focus_range(text, &ranges, index, key, crossing);
    set_cross_selection(ctx, id, text, fixed, target, focus_range);
    true
}

/// Invalidates per-cell cursor state after a whole-text replacement.
pub fn text_replaced(ctx: &egui::Context, id: egui::Id, selection: Option<Range<usize>>) {
    if table_grid::load_state(ctx, id).segmented {
        table_grid::invalidate(ctx, id, selection);
    }
}

/// Applies a selection after an edit: inside one widget it becomes the widget
/// cursor, while a range spanning blocks becomes a cross-block selection with
/// its caret on the final block.
fn select_document_range(
    ctx: &egui::Context,
    id: egui::Id,
    text: &str,
    range: Range<usize>,
    focus: bool,
) {
    if !table_grid::load_state(ctx, id).segmented {
        select_chars(ctx, id, range, focus);
        return;
    }
    let widgets = widget_ranges(text, &table_model::tables(text));
    if widgets
        .iter()
        .any(|widget| widget.start <= range.start && range.end <= widget.end)
    {
        table_grid::request_selection(ctx, id, range, focus);
    } else {
        set_cross_selection(ctx, id, text, range.start, range.end, None);
        if !focus {
            let mut state = table_grid::load_state(ctx, id);
            if let Some(pending) = state.pending.as_mut() {
                pending.focus = false;
            }
            table_grid::store_state(ctx, id, state);
        }
    }
}

/// Applies a whole-document rewrite made outside egui's `TextEdit` and keeps
/// the caret/selection, segmented widget state, revision and undo history in
/// sync. Callers that change only part of the buffer still pass the new whole
/// document; the helper replaces the old one without an extra clone.
pub fn commit_external_edit(
    ctx: &egui::Context,
    tab: &mut Tab,
    next_text: String,
    after_selection: Range<usize>,
) {
    let id = edit_id(tab.id);
    let before_selection = selection(ctx, id);
    let before_text = std::mem::replace(&mut tab.text, next_text);
    if before_text == tab.text {
        select_document_range(ctx, id, &tab.text, after_selection, true);
        return;
    }
    tab.edited();
    text_replaced(ctx, id, None);
    select_document_range(ctx, id, &tab.text, after_selection.clone(), true);
    feed_undo(
        ctx,
        id,
        &before_text,
        before_selection,
        &tab.text,
        after_selection,
    );
}

pub fn reset_state(ctx: &egui::Context, id: egui::Id) {
    table_grid::reset(ctx, id);
}

/// Removes every egui memory entry associated with a closed tab so its undo
/// snapshots, cached spans, virtual heights, and segment/cell widgets are freed.
pub fn clear_state(ctx: &egui::Context, id: egui::Id) {
    table_grid::clear(ctx, id);
    ctx.data_mut(|data| {
        data.remove::<TextEditState>(id);
        data.remove::<Arc<CachedSpans>>(id.with("markdown-spans"));
        data.remove::<Arc<DocumentScan>>(id.with("document-scan"));
        data.remove::<Arc<ImageCache>>(id.with("image-cache"));
        data.remove::<Arc<FormulaCache>>(id.with("formula-cache"));
        data.remove::<SegmentRenderCaches>(id.with("segment-render-caches"));
        data.remove::<VirtualCache>(virtual_cache_id(id));
        data.remove::<usize>(egui::Id::new(("typewriter", id)));
    });
}

pub fn is_segmented(ctx: &egui::Context, id: egui::Id) -> bool {
    table_grid::load_state(ctx, id).segmented
}

pub fn has_editor_focus(ctx: &egui::Context, id: egui::Id) -> bool {
    let state = table_grid::load_state(ctx, id);
    if let Some(cell) = state.active_cell {
        return ctx.memory(|memory| memory.has_focus(table_grid::cell_id(id, state.epoch, cell)));
    }
    state.active_segment.is_some_and(|index| {
        ctx.memory(|memory| memory.has_focus(table_grid::segment_id(id, state.epoch, index)))
    })
}

/// Whether the body text editor, rather than a table cell or some other
/// widget, currently owns keyboard focus.
pub fn has_text_focus(ctx: &egui::Context, id: egui::Id) -> bool {
    let state = table_grid::load_state(ctx, id);
    if !state.segmented {
        return ctx.memory(|memory| memory.has_focus(id));
    }
    state.active_cell.is_none() && has_editor_focus(ctx, id)
}

pub fn navigate_table(
    ctx: &egui::Context,
    id: egui::Id,
    text: &mut String,
    backward: bool,
) -> Option<bool> {
    table_grid::navigate(ctx, id, text, backward)
}

fn char_selection(ctx: &egui::Context, id: egui::Id) -> Range<usize> {
    TextEditState::load(ctx, id)
        .and_then(|state| state.cursor.char_range())
        .map_or(0..0, |range| {
            let (a, b) = (range.primary.index, range.secondary.index);
            a.min(b)..a.max(b)
        })
}

fn store_char_selection(ctx: &egui::Context, id: egui::Id, selection: Range<usize>) {
    store_page_cursor(ctx, id, selection);
    ctx.memory_mut(|memory| memory.request_focus(id));
}

/// Stores a whole-document character selection in the page TextEdit state
/// without asking for focus.
fn store_page_cursor(ctx: &egui::Context, id: egui::Id, selection: Range<usize>) {
    let range = if selection.is_empty() {
        CCursorRange::one(CCursor::new(selection.start))
    } else {
        CCursorRange::two(CCursor::new(selection.start), CCursor::new(selection.end))
    };
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
}

/// Records an edit made outside the TextEdit in its undo history, so undoing
/// it steps back over the changed text instead of a stale state.
///
/// Whole-page documents keep egui's undoer on the page widget; segmented
/// documents record a document-level delta because their widget states are
/// rebuilt whenever the epoch advances.
pub fn feed_undo(
    ctx: &egui::Context,
    id: egui::Id,
    before_text: &str,
    before_selection: Range<usize>,
    after_text: &str,
    after_selection: Range<usize>,
) {
    let mut grid = table_grid::load_state(ctx, id);
    if grid.segmented {
        table_grid::record_text_change(
            &mut grid,
            before_text,
            before_selection,
            after_text,
            after_selection,
        );
        table_grid::store_state(ctx, id, grid);
        return;
    }
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
    let mut undoer = state.undoer();
    undoer.feed_state(
        ctx.input(|input| input.time),
        &(range, after_text.to_owned()),
    );
    state.set_undoer(undoer);
    state.store(ctx, id);
}

/// The widget whose undo history stands for the page right now.
struct HistoryEdit {
    widget: egui::Id,
    text: String,
    scope: HistoryScope,
}

enum HistoryScope {
    Page,
    Segment { global: Range<usize> },
    Cell { location: table_model::CellLocation },
}

/// Binds the focused segmented widget to the document text it was drawn from.
/// Any mismatch (stale layout, an external edit, structural changes) means
/// its local history cannot be mapped back safely.
fn history_edit(ctx: &egui::Context, id: egui::Id, text: &str) -> Option<HistoryEdit> {
    let grid = table_grid::load_state(ctx, id);
    if !grid.segmented {
        return Some(HistoryEdit {
            widget: id,
            text: text.to_owned(),
            scope: HistoryScope::Page,
        });
    }
    let anchor = grid.history.clone()?;
    let (widget, local, range, scope) = if let Some(location) = grid.active_cell {
        let (widget, raw, range) = table_grid::cell_history(id, grid.epoch, text, location)?;
        (widget, raw, range, HistoryScope::Cell { location })
    } else {
        let index = grid.active_segment?;
        let global = segments(text).get(index)?.clone();
        let local = text.get(global.clone())?.to_owned();
        let range = char_index(text, global.start)..char_index(text, global.end);
        (
            table_grid::segment_id(id, grid.epoch, index),
            local,
            range,
            HistoryScope::Segment { global },
        )
    };
    if anchor.widget != widget || anchor.range != range || anchor.text != local {
        return None;
    }
    Some(HistoryEdit {
        widget,
        text: local,
        scope,
    })
}

fn history_current(state: &TextEditState, text: &str) -> (CCursorRange, String) {
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
    (range, text.to_owned())
}

fn clamp_cursor(range: &CCursorRange, text: &str) -> CCursorRange {
    let max = text.chars().count();
    CCursorRange {
        primary: CCursor::new(range.primary.index.min(max)),
        secondary: CCursor::new(range.secondary.index.min(max)),
    }
}

/// Lightweight key identifying the active editor widget whose undo/redo
/// availability [`history_available`] reports, without cloning its undoer.
pub fn history_key(ctx: &egui::Context, id: egui::Id) -> u64 {
    table_grid::history_key(ctx, id)
}

/// Whether the page's undo and redo histories are non-empty right now.
pub fn history_available(ctx: &egui::Context, id: egui::Id, text: &str) -> (bool, bool) {
    let grid = table_grid::load_state(ctx, id);
    if grid.segmented {
        let document = table_grid::document_history_available(ctx, id);
        if document.0 || document.1 {
            return document;
        }
    }
    let Some(edit) = history_edit(ctx, id, text) else {
        return (false, false);
    };
    let state = TextEditState::load(ctx, edit.widget).unwrap_or_default();
    let current = history_current(&state, &edit.text);
    let undoer = state.undoer();
    (undoer.has_undo(&current), undoer.has_redo(&current))
}

/// Steps the page's focused widget (or the segmented document) through its
/// undo or redo history and writes the restored text back into `text`.
/// Returns whether text changed.
pub fn history_step(ctx: &egui::Context, id: egui::Id, text: &mut String, redo: bool) -> bool {
    let grid = table_grid::load_state(ctx, id);
    if grid.segmented {
        let (undo, redo_available) = grid.document_history.available();
        let available = if redo { redo_available } else { undo };
        if available {
            let Some(selection) = table_grid::step_document_history(ctx, id, text, redo) else {
                return false;
            };
            table_grid::invalidate(ctx, id, Some(selection));
            return true;
        }
    }
    let Some(edit) = history_edit(ctx, id, text) else {
        return false;
    };
    let mut state = TextEditState::load(ctx, edit.widget).unwrap_or_default();
    let current = history_current(&state, &edit.text);
    let mut undoer = state.undoer();
    let next = if redo {
        undoer.redo(&current)
    } else {
        undoer.undo(&current)
    };
    let Some((recorded, restored)) = next.cloned() else {
        return false;
    };
    let cursor = clamp_cursor(&recorded, &restored);
    match edit.scope {
        HistoryScope::Page => {
            *text = restored;
            state.cursor.set_char_range(Some(cursor));
            state.set_undoer(undoer);
            state.store(ctx, edit.widget);
        }
        HistoryScope::Segment { global } => {
            if text.get(global.clone()).is_none() {
                return false;
            }
            let start = char_index(text, global.start);
            text.replace_range(global, &restored);
            let mut grid = table_grid::load_state(ctx, id);
            let end = start + restored.chars().count();
            grid.selection = Some(
                start + cursor.primary.index.min(cursor.secondary.index)
                    ..start + cursor.primary.index.max(cursor.secondary.index),
            );
            grid.history = Some(table_grid::HistoryAnchor {
                widget: edit.widget,
                range: start..end,
                text: restored,
            });
            state.cursor.set_char_range(Some(cursor));
            state.set_undoer(undoer);
            state.store(ctx, edit.widget);
            table_grid::store_state(ctx, id, grid);
        }
        HistoryScope::Cell { location } => {
            let mut grid = table_grid::load_state(ctx, id);
            let local = cursor.primary.index.min(cursor.secondary.index)
                ..cursor.primary.index.max(cursor.secondary.index);
            let Some((widget, selection, anchor)) =
                table_grid::restore_cell(id, grid.epoch, text, location, &restored, local)
            else {
                return false;
            };
            grid.selection = Some(selection);
            grid.history = Some(anchor);
            state.cursor.set_char_range(Some(cursor));
            state.set_undoer(undoer);
            state.store(ctx, widget);
            table_grid::store_state(ctx, id, grid);
        }
    }
    true
}

/// The byte offset of a char index, or the text's length past its end.
pub(super) fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(at, _)| at)
}

/// The width `text` takes when drawn with `format`.
fn measure(ui: &Ui, text: &str, format: &eframe::egui::TextFormat) -> f32 {
    ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), format.font_id.clone(), format.color)
            .size()
            .x
    })
}

/// Character offset (what `CCursor` counts) where the 0-based `line` starts.
fn line_start(text: &str, line: usize) -> usize {
    text.split_inclusive('\n')
        .take(line)
        .map(|piece| piece.chars().count())
        .sum()
}

/// Byte range of the line holding the character at `index`.
fn line_at(text: &str, index: usize) -> Range<usize> {
    let byte = text
        .char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte);
    let start = text[..byte].rfind('\n').map_or(0, |line| line + 1);
    let end = text[byte..]
        .find('\n')
        .map_or(text.len(), |line| byte + line);
    start..end
}

/// Zero-based line index containing `byte`.
fn line_number_at_byte(text: &str, byte: usize) -> usize {
    let clamped = byte.min(text.len());
    text.as_bytes()[..clamped]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
}

/// Character offset (what `CCursor` counts) of a byte offset.
pub(super) fn char_index(text: &str, byte: usize) -> usize {
    text.get(..byte).map_or(0, |before| before.chars().count())
}

/// Paints the find bar's matches behind the text: a soft band for every
/// match, a stronger band with a ring for the current one.
pub(super) fn paint_matches(
    ui: &Ui,
    origin: Pos2,
    galley: &Galley,
    found: &Found,
    tokens: &Tokens,
) {
    let (control, colors) = (&tokens.control, &tokens.colors);
    let painter = ui.painter();
    let shift = origin.to_vec2();
    let text = galley.text();
    let mut cursor = (0usize, 0usize);
    for (index, range) in found.matches.iter().enumerate() {
        let start_char = char_at_byte(text, range.start, &mut cursor);
        let end_char = char_at_byte(text, range.end, &mut cursor);
        let start = galley.pos_from_ccursor(CCursor::new(start_char));
        let end = galley.pos_from_ccursor(CCursor::new(end_char));
        let mut band = Rect::from_min_max(start.min, egui::pos2(end.min.x, start.max.y));
        if end.min.y != start.min.y {
            // The match wraps: its band ends at the right edge of the row.
            band.max.x = galley.rect.right();
        }
        let band = band.translate(shift).expand2(egui::vec2(1.0, 0.0));
        let current = found.current == Some(index);
        let fill = if current {
            colors.accent_soft_hover
        } else {
            colors.accent_soft
        };
        painter.rect_filled(band, control.radius_small, style::color(fill));
        if current {
            painter.rect_stroke(
                band,
                control.radius_small,
                Stroke::new(control.border_width, style::color(colors.accent)),
            );
        }
    }
}

/// Byte offset to char offset with a cursor that only walks forward through
/// sorted ranges, so a frame with many matches scans the text once.
fn char_at_byte(text: &str, byte: usize, cursor: &mut (usize, usize)) -> usize {
    let byte = byte.min(text.len());
    if byte >= cursor.0 && text.is_char_boundary(byte) {
        cursor.1 += text[cursor.0..byte].chars().count();
        cursor.0 = byte;
    } else {
        cursor.0 = byte;
        cursor.1 = text[..byte].chars().count();
    }
    cursor.1
}

/// Per-segment image/formula caches for a segmented document, reset whenever
/// the tab revision changes.
#[derive(Clone, Default)]
struct SegmentRenderCaches {
    revision: u64,
    images: std::collections::HashMap<(usize, usize), Arc<ImageCache>>,
    formulas: std::collections::HashMap<(usize, usize), Arc<FormulaCache>>,
}

/// The tallest an image is drawn; taller pictures scroll with the page.
const IMAGE_MAX_HEIGHT: f32 = 480.0;

/// An image, ready to draw.
struct Picture {
    /// The file the image comes from.
    path: PathBuf,
    /// The range of the image's source in the text.
    source: Range<usize>,
    /// The size it is drawn at.
    size: Vec2,
    /// Centered in the column (an image alone on its line) or in place.
    centered: bool,
}

/// What the page does with the images of a document.
#[derive(Default)]
struct Pictures {
    /// Source ranges and the space each takes, for the text layout.
    rows: Vec<layout::Reserve>,
    /// The images to paint over their hidden source.
    drawn: Vec<Picture>,
}

/// One image position parsed from the document; cached by revision so the
/// Markdown parser only runs when the text changes.
#[derive(Clone)]
struct CachedImage {
    source: Range<usize>,
    target: Range<usize>,
    line: Range<usize>,
    centered: bool,
}

struct ImageCache {
    images: Vec<CachedImage>,
}

fn build_image_cache(text: &str, spans: &[markdown::Span]) -> ImageCache {
    let mut images = Vec::new();
    for image in markdown::images(text) {
        let line = line_at(text, char_index(text, image.source.start));
        // A line of a code block or front matter is raw text, even when it looks like an image.
        if spans.iter().any(|span| {
            (span.style.code_block || span.style.front_matter)
                && span.range.start < line.end
                && line.start < span.range.end
        }) {
            continue;
        }
        let centered = text[line.clone()].trim() == text[image.source.clone()].trim();
        images.push(CachedImage {
            source: image.source,
            target: image.target,
            line,
            centered,
        });
    }
    ImageCache { images }
}

/// Draws the cached images that are not on the caret line. A file that cannot
/// be read keeps its text; the destination stays hidden.
#[allow(clippy::too_many_arguments)]
fn pictures_cached(
    ctx: &egui::Context,
    text: &str,
    document_path: Option<&Path>,
    cache: &ImageCache,
    width: f32,
    tokens: &Tokens,
    images: &mut Images,
    reveal: &Range<usize>,
) -> Pictures {
    let mut pictures = Pictures::default();
    let base = document_path
        .and_then(|path| path.parent())
        .map(Path::to_path_buf);
    let margin = tokens.control.space_md;
    for image in &cache.images {
        if image.line.start <= reveal.end && reveal.start < image.line.end {
            continue;
        }
        let Some(path) = resolve(base.as_deref(), &text[image.target.clone()]) else {
            continue;
        };
        let Some(natural) = images.size(ctx, &path) else {
            continue;
        };
        let size = fitted(natural, Vec2::new(width, IMAGE_MAX_HEIGHT));
        let source = if image.centered {
            pictures.rows.push(layout::Reserve {
                source: image.line.clone(),
                size: Vec2::new(0.0, size.y + 2.0 * margin),
            });
            image.line.clone()
        } else {
            pictures.rows.push(layout::Reserve {
                source: image.source.clone(),
                size,
            });
            image.source.clone()
        };
        pictures.drawn.push(Picture {
            path,
            source,
            size,
            centered: image.centered,
        });
    }
    pictures
}

/// The file an image destination names. Remote, UNC, and URI paths are not
/// treated as local files to avoid unintended network/NTLM requests.
fn resolve(base: Option<&Path>, destination: &str) -> Option<PathBuf> {
    let destination = destination.trim_matches(['<', '>']);
    let lower = destination.to_ascii_lowercase();
    if destination.contains("://")
        || destination.starts_with("//")
        || destination.starts_with(r"\\")
        || lower.starts_with(r"\\?\unc\")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
    {
        return None;
    }
    let path = Path::new(destination);
    match base {
        Some(base) => Some(base.join(path)),
        None if path.is_absolute() => Some(path.to_path_buf()),
        None => None,
    }
}

/// The size an image is drawn at: at most `max`, keeping its aspect ratio.
fn fitted(size: Vec2, max: Vec2) -> Vec2 {
    if size.x <= 0.0 || size.y <= 0.0 {
        return Vec2::ZERO;
    }
    let scale = (max.x / size.x).min(max.y / size.y).min(1.0);
    size * scale
}

/// Paints each image over its hidden source: centered in `width` when it is
/// alone on its line, in place otherwise.
fn draw_pictures(
    ui: &Ui,
    galley: &Galley,
    galley_pos: Pos2,
    pictures: &[Picture],
    width: f32,
    tokens: &Tokens,
    images: &Images,
) {
    let painter = ui.painter();
    for picture in pictures {
        let Some(texture) = images.texture(&picture.path) else {
            continue;
        };
        let Some(before) = galley.text().get(..picture.source.start) else {
            continue;
        };
        let cursor = CCursor::new(before.chars().count());
        let at = galley.pos_from_ccursor(cursor);
        let (left, top) = if picture.centered {
            (
                galley_pos.x + (width - picture.size.x) / 2.0,
                at.top() + galley_pos.y + tokens.control.space_md,
            )
        } else {
            (at.left() + galley_pos.x, at.top() + galley_pos.y)
        };
        painter.image(
            texture.id(),
            Rect::from_min_size(egui::pos2(left, top), picture.size),
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

/// A formula drawn over its hidden source.
#[derive(Clone)]
struct Formula {
    source: Range<usize>,
    layout: math::MathLayout,
    centered: bool,
}

/// What the page does with the formulas of a document.
#[derive(Default)]
struct Formulas {
    /// Source ranges and the space each formula takes, for the text layout.
    rows: Vec<layout::Reserve>,
    /// The formulas to paint over their hidden source.
    drawn: Vec<Formula>,
}

/// One measured formula ready to be shown or hidden by `reveal`.
#[derive(Clone)]
struct PreparedFormula {
    source: Range<usize>,
    rows: Vec<layout::Reserve>,
    drawn: Formula,
}

struct FormulaCache {
    font_size: u32,
    tokens_hash: u64,
    tex_epoch: u64,
    formulas: Vec<PreparedFormula>,
}

fn render_token_hash(tokens: &Tokens) -> u64 {
    let mut hash = typography_hash(tokens);
    let c = tokens.colors.text;
    for byte in [c.r, c.g, c.b, c.a] {
        hash = fnv_bytes(hash, &[byte]);
    }
    hash = fnv_bytes(hash, &tokens.control.space_md.to_bits().to_le_bytes());
    hash
}

/// Where a math span sits in the text and how the page lays it out.
struct FormulaGeometry {
    /// The line holding the first TeX byte.
    first: Range<usize>,
    /// The line holding the closing delimiter.
    last: Range<usize>,
    multiline: bool,
    centered: bool,
    /// The source range a centered formula hides; single-line math uses its
    /// whole first line for reveal checks.
    source: Range<usize>,
}

/// Computes the line range, centering and reveal range of a math span.
/// Returns `None` for multi-line math that is not a centered display block.
fn formula_geometry(
    text: &str,
    span: &markdown::Span,
    tex_source: &str,
) -> Option<FormulaGeometry> {
    let first = line_at(text, char_index(text, span.range.start));
    // The end is the first byte of the closing `$$`, which may be on a
    // later line than the last TeX byte.
    let multiline = tex_source.contains('\n');
    // Multi-line math ends before the line break ahead of its closing `$$`.
    let closing = if text[span.range.end..].starts_with("\r\n") {
        span.range.end + 2
    } else if text[span.range.end..].starts_with('\n') {
        span.range.end + 1
    } else {
        span.range.end
    };
    let last = line_at(text, char_index(text, closing));
    // Display math alone on its line is centered like an image; otherwise
    // it sits where its source is. Multi-line display math is only
    // rendered when its delimiters own the first and last line.
    let centered = span.style.math_display
        && if multiline {
            text[first.clone()].trim() == "$$" && text[last.clone()].trim() == "$$"
        } else {
            let trimmed = text[first.clone()].trim();
            trimmed.starts_with("$$") && trimmed.ends_with("$$")
        };
    if multiline && !centered {
        return None;
    }
    // A centered display formula owns its whole block, so the caret on any
    // line of it reveals all of its source; single-line math only reveals
    // the line holding the TeX start.
    let source = if multiline {
        first.start..last.end
    } else {
        first.clone()
    };
    Some(FormulaGeometry {
        first,
        last,
        multiline,
        centered,
        source,
    })
}

/// Whether `range` overlaps raw code or front matter text.
fn overlaps_code_or_front_matter(spans: &[markdown::Span], range: &Range<usize>) -> bool {
    spans.iter().any(|other| {
        (other.style.code_block || other.style.front_matter)
            && other.range.start < range.end
            && range.start < other.range.end
    })
}

/// The font size a formula is drawn at; formulas in a heading grow with it.
fn formula_font_size(span: &markdown::Span, tokens: &Tokens, font_size: f32) -> f32 {
    match span.style.heading {
        Some(level) => layout::heading_size(tokens, font_size, level),
        None => font_size,
    }
}

/// The reserve rows of a centered formula: the first line takes the formula's
/// height, and a multi-line block collapses its other lines to zero height so
/// the formula takes only one line's space.
fn centered_formula_rows(
    text: &str,
    geometry: &FormulaGeometry,
    height: f32,
    margin: f32,
) -> Vec<layout::Reserve> {
    let mut rows = Vec::new();
    rows.push(layout::Reserve {
        source: geometry.first.clone(),
        size: Vec2::new(0.0, height + 2.0 * margin),
    });
    if geometry.multiline {
        let mut at = geometry.first.end + 1;
        while at <= geometry.last.end {
            let line = line_at(text, char_index(text, at));
            rows.push(layout::Reserve {
                source: line.clone(),
                size: Vec2::ZERO,
            });
            at = line.end + 1;
        }
    }
    rows
}

/// The reserve row of an inline formula.
///
/// image_rows spreads `target - chars` over the gaps of the hidden source,
/// whose glyphs keep their natural advance at 1pt. Asking for
/// `formula + chars - natural` makes the source end up exactly one formula
/// wide.
fn inline_formula_row(
    ui: &Ui,
    tex_source: &str,
    span: &markdown::Span,
    size: Vec2,
) -> layout::Reserve {
    let natural = ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(
                tex_source.to_owned(),
                FontId::new(1.0, FontFamily::Proportional),
                Color32::WHITE,
            )
            .size()
            .x
    });
    let chars = tex_source.chars().count() as f32;
    layout::Reserve {
        source: span.range.clone(),
        size: Vec2::new(size.x + chars - natural, size.y),
    }
}

/// Measures every math span of `text` (without applying the caret reveal).
/// Parsing TeX and laying formulas out is expensive, so the result is cached
/// per revision, font size and text color.
fn build_formula_cache(
    ui: &Ui,
    text: &str,
    spans: &[markdown::Span],
    tokens: &Tokens,
    font_size: f32,
    tex: &mut TexService,
) -> FormulaCache {
    let margin = tokens.control.space_md;
    let color = style::color(tokens.colors.text);
    let mut formulas = Vec::new();
    for span in spans
        .iter()
        .filter(|span| span.style.math && !span.style.marker)
    {
        let Some(tex_source) = text.get(span.range.clone()) else {
            continue;
        };
        let Some(geometry) = formula_geometry(text, span, tex_source) else {
            continue;
        };
        // A line of a code block or front matter is raw text, even when it looks like math.
        if overlaps_code_or_front_matter(spans, &geometry.source) {
            continue;
        }
        let size = formula_font_size(span, tokens, font_size);
        let Some(layout) =
            math::layout_preferring_tex(ui, tex, tex_source, span.style.math_display, size, color)
        else {
            continue;
        };
        let rows = if geometry.centered {
            centered_formula_rows(text, &geometry, layout.size.y, margin)
        } else {
            vec![inline_formula_row(ui, tex_source, span, layout.size)]
        };
        let drawn_source = if geometry.centered {
            geometry.source.clone()
        } else {
            span.range.clone()
        };
        formulas.push(PreparedFormula {
            source: geometry.source.clone(),
            rows,
            drawn: Formula {
                source: drawn_source,
                layout,
                centered: geometry.centered,
            },
        });
    }
    FormulaCache {
        font_size: font_size.to_bits(),
        tokens_hash: render_token_hash(tokens),
        tex_epoch: tex.epoch(),
        formulas,
    }
}

/// Applies the caret line's reveal rule to cached formulas.
fn formulas_cached(cache: &FormulaCache, reveal: &Range<usize>) -> Formulas {
    let mut formulas = Formulas::default();
    for entry in &cache.formulas {
        if entry.source.start <= reveal.end && reveal.start < entry.source.end {
            continue;
        }
        formulas.rows.extend(entry.rows.iter().cloned());
        formulas.drawn.push(entry.drawn.clone());
    }
    formulas
}

/// Test helper: the formulas of `text` with `reveal` applied.
#[cfg(test)]
fn formulas(
    ui: &Ui,
    text: &str,
    spans: &[markdown::Span],
    tokens: &Tokens,
    font_size: f32,
    reveal: &Range<usize>,
) -> Formulas {
    let mut tex = TexService::default();
    let cache = build_formula_cache(ui, text, spans, tokens, font_size, &mut tex);
    formulas_cached(&cache, reveal)
}

/// Paints each formula over its hidden source: centered in `width` for display
/// math, in place otherwise.
fn draw_formulas(
    ui: &Ui,
    galley: &Galley,
    galley_pos: Pos2,
    formulas: &[Formula],
    width: f32,
    tokens: &Tokens,
    font_size: f32,
) {
    let painter = ui.painter();
    let color = style::color(tokens.colors.text);
    for formula in formulas {
        let Some(before) = galley.text().get(..formula.source.start) else {
            continue;
        };
        let at = galley.pos_from_ccursor(CCursor::new(before.chars().count()));
        let origin = if formula.centered {
            egui::pos2(
                galley_pos.x + (width - formula.layout.size.x) / 2.0,
                at.top() + galley_pos.y + tokens.control.space_md,
            )
        } else {
            let y = row_baseline(galley, at, font_size).map_or_else(
                // No text on the row: center the formula in it.
                || at.top() + (at.height() - formula.layout.size.y) / 2.0,
                |baseline| baseline - formula.layout.baseline,
            );
            egui::pos2(at.left() + galley_pos.x, y + galley_pos.y)
        };
        math::paint(painter, origin, &formula.layout, color);
    }
}

/// The text baseline of the row holding the cursor rect `at`, in galley space.
///
/// Every glyph records its baseline in `pos.y`, but the 1pt glyphs that hide
/// markers and image sources are pushed around by the row's height; the
/// tallest glyph belongs to the real text.
fn row_baseline(galley: &Galley, at: Rect, font_size: f32) -> Option<f32> {
    let row = galley
        .rows
        .iter()
        .find(|row| (row.rect.top() - at.top()).abs() < 0.5)?;
    row.glyphs
        .iter()
        .filter(|glyph| glyph.font_impl_ascent > font_size * 0.5)
        .max_by(|a, b| a.font_impl_ascent.total_cmp(&b.font_impl_ascent))
        .map(|glyph| glyph.pos.y)
}

#[cfg(test)]
mod tests {
    use eframe::egui;
    use eframe::egui::Rect;
    use eframe::egui::text::CCursor;
    use eframe::egui::text_selection::CCursorRange;
    use eframe::egui::widgets::text_edit::TextEditState;

    use super::table_grid;
    use super::{
        Images, Jump, Page, VirtualCache, VirtualScroll, char_index, edit_id, fitted,
        history_available, history_step, line_at, link_to_open, link_under_pointer, page_padding,
        resolve, segment_link, segments, virtual_cache_id, virtual_item_visible, virtual_items,
    };
    use crate::commands::table_model;
    use eframe::egui::Vec2;
    use sodamd_theme::Tokens;
    use std::path::{Path, PathBuf};

    fn formulas_in(text: &str, reveal: &std::ops::Range<usize>) -> super::Formulas {
        let spans = super::markdown::spans(text);
        let tokens = Tokens::light();
        let mut result = None;
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                result = Some(super::formulas(ui, text, &spans, &tokens, 16.0, reveal));
            });
        });
        result.expect("formulas should run")
    }

    fn formulas_with_service(
        text: &str,
        reveal: &std::ops::Range<usize>,
        service: &mut crate::tex::service::TexService,
    ) -> super::Formulas {
        let spans = super::markdown::spans(text);
        let tokens = Tokens::light();
        let mut result = None;
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let cache = super::build_formula_cache(ui, text, &spans, &tokens, 16.0, service);
                result = Some(super::formulas_cached(&cache, reveal));
            });
        });
        result.expect("formulas should run")
    }

    #[test]
    fn tex_live_asset_replaces_formula_layout_and_respects_display_flag() {
        let metrics = crate::tex::formula::FormulaMetrics {
            width_em: 2.0,
            height_em: 1.5,
            depth_em: 0.5,
        };
        let mut service = crate::tex::service::TexService::test_ready("");
        let ctx = egui::Context::default();
        service.install_ready_for_test(&ctx, "x^2", false, egui::Color32::WHITE, metrics);
        let text = "before $x^2$ after";
        let formulas = formulas_with_service(text, &(text.len()..text.len()), &mut service);
        assert_eq!(formulas.drawn.len(), 1);
        let layout = &formulas.drawn[0].layout;
        assert_eq!(layout.size, Vec2::new(32.0, 24.0));
        assert!((layout.baseline - 16.0).abs() < 0.01);
        assert!(matches!(
            layout.items.first(),
            Some(crate::editor::math::MathItem::Image { .. })
        ));

        // The inline asset must not satisfy a display-style request for the same TeX.
        let display = "before
$$x^2$$
after";
        let formulas =
            formulas_with_service(display, &(display.len()..display.len()), &mut service);
        assert_eq!(formulas.drawn.len(), 1);
        assert!(!matches!(
            formulas.drawn[0].layout.items.first(),
            Some(crate::editor::math::MathItem::Image { .. })
        ));
    }

    #[test]
    fn tex_epoch_participates_in_formula_cache_identity() {
        let tokens = Tokens::light();
        let text = "$x^2$";
        let spans = super::markdown::spans(text);
        let mut service = crate::tex::service::TexService::test_ready("");
        let mut epoch_before = 0;
        let mut cache_epoch = 0;
        let mut cache_tokens = 0;
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let cache =
                    super::build_formula_cache(ui, text, &spans, &tokens, 16.0, &mut service);
                epoch_before = service.epoch();
                cache_epoch = cache.tex_epoch;
                cache_tokens = cache.tokens_hash;
            });
        });
        assert_eq!(cache_epoch, epoch_before);
        let changed = crate::tex::service::TexConfig {
            preamble: "changed".to_owned(),
            ..service.config().clone()
        };
        service.apply_config(changed);
        assert_ne!(service.epoch(), cache_epoch);
        assert_eq!(cache_tokens, super::render_token_hash(&tokens));
    }

    #[test]
    fn multiline_display_math_is_one_centered_formula() {
        let text = "before\n$$\na=b\n$$\nafter";
        let formulas = formulas_in(text, &(text.len()..text.len()));
        assert_eq!(formulas.rows.len(), 3, "one reserved row per source line");
        assert_eq!(formulas.rows[0].source, 7..9);
        assert_eq!(formulas.rows[1].source, 10..13);
        assert_eq!(formulas.rows[2].source, 14..16);
        assert!(formulas.rows[0].size.y > 0.0);
        assert_eq!(formulas.rows[1].size, Vec2::ZERO);
        assert_eq!(formulas.rows[2].size, Vec2::ZERO);
        assert_eq!(formulas.drawn.len(), 1);
        assert!(formulas.drawn[0].centered);
        assert_eq!(formulas.drawn[0].source, 7..16);
    }

    #[test]
    fn a_caret_on_any_line_of_multiline_display_math_shows_its_source() {
        let text = "before\n$$\na=b\n$$\nafter";
        for reveal in [7..9, 10..13, 14..16] {
            let formulas = formulas_in(text, &reveal);
            assert!(formulas.rows.is_empty(), "{reveal:?}");
            assert!(formulas.drawn.is_empty(), "{reveal:?}");
        }
        // Lines around the block do not reveal it.
        for reveal in [0..6, 17..22] {
            let formulas = formulas_in(text, &reveal);
            assert_eq!(formulas.drawn.len(), 1, "{reveal:?}");
        }
    }

    #[test]
    fn multiline_math_not_fenced_by_own_lines_keeps_its_source() {
        let text = "before\n$$a\nb$$\nafter";
        let formulas = formulas_in(text, &(text.len()..text.len()));
        assert!(formulas.rows.is_empty());
        assert!(formulas.drawn.is_empty());

        let text = "before $a\nb$ after";
        let formulas = formulas_in(text, &(text.len()..text.len()));
        assert!(formulas.rows.is_empty());
        assert!(formulas.drawn.is_empty());
    }

    #[test]
    fn multiline_display_math_with_row_break_is_one_centered_formula() {
        let text = "before\n$$\na=b \\\\ c=d\n$$\nafter";
        let formulas = formulas_in(text, &(text.len()..text.len()));
        assert_eq!(formulas.rows.len(), 3);
        assert_eq!(formulas.rows[0].source, 7..9);
        assert_eq!(formulas.rows[1].source, 10..20);
        assert_eq!(formulas.rows[2].source, 21..23);
        assert!(formulas.rows[0].size.y > 0.0);
        assert_eq!(formulas.rows[1].size, Vec2::ZERO);
        assert_eq!(formulas.rows[2].size, Vec2::ZERO);
        assert_eq!(formulas.drawn.len(), 1);
        assert!(formulas.drawn[0].centered);
        assert_eq!(formulas.drawn[0].source, 7..23);
    }

    #[test]
    fn multiline_display_math_with_matrix_is_one_centered_formula() {
        let text = "before\n$$\n\\begin{pmatrix}\na & b \\\\\nc & d\n\\end{pmatrix}\n$$\nafter";
        let formulas = formulas_in(text, &(text.len()..text.len()));
        assert_eq!(formulas.rows.len(), 6);
        assert_eq!(formulas.drawn.len(), 1);
        assert!(formulas.drawn[0].centered);
        assert!(formulas.rows[0].size.y > 0.0);
        for row in &formulas.rows[1..] {
            assert_eq!(row.size, Vec2::ZERO);
        }
        let plain_text = "before\n$$\na=b\n$$\nafter";
        let plain = formulas_in(plain_text, &(plain_text.len()..plain_text.len()));
        assert!(formulas.rows[0].size.y > plain.rows[0].size.y);
    }

    #[test]
    fn single_line_display_math_still_centers_like_before() {
        let text = "before\n$$a=b$$\nafter";
        let formulas = formulas_in(text, &(text.len()..text.len()));
        assert_eq!(formulas.rows.len(), 1);
        assert_eq!(formulas.rows[0].source, 7..14);
        assert!(formulas.rows[0].size.y > 0.0);
        assert_eq!(formulas.drawn.len(), 1);
        assert!(formulas.drawn[0].centered);
        assert_eq!(formulas.drawn[0].source, 7..14);
    }

    #[test]
    fn multiline_display_math_accepts_crlf_line_endings() {
        let text = "before\r\n$$\r\na=b\r\n$$\r\nafter";
        let formulas = formulas_in(text, &(text.len()..text.len()));
        assert_eq!(formulas.rows.len(), 3);
        assert_eq!(formulas.rows[0].source, 8..11);
        assert_eq!(formulas.rows[1].source, 12..16);
        assert_eq!(formulas.rows[2].source, 17..20);
        assert_eq!(formulas.drawn.len(), 1);
        assert!(formulas.drawn[0].centered);
        assert_eq!(formulas.drawn[0].source, 8..20);
    }

    #[test]
    fn page_padding_breathes_out_and_gives_narrow_sheets_the_room() {
        let tokens = Tokens::light();
        let layout = &tokens.layout;
        let wide = page_padding(Vec2::new(layout.content_max_width, 900.0), &tokens);
        assert_eq!(wide.left, layout.content_pad_x);
        assert_eq!(wide.right, layout.content_pad_x);
        assert_eq!(wide.top, layout.content_pad_top);
        assert_eq!(wide.bottom, layout.content_pad_bottom);

        // The shortest window with the sidebar open.
        let narrow = page_padding(Vec2::new(356.0, 264.0), &tokens);
        assert_eq!(narrow.left, narrow.right);
        assert_eq!(narrow.left, tokens.control.space_xl);
        assert_eq!(narrow.top, tokens.control.space_xl);
        assert_eq!(narrow.bottom, tokens.control.space_xl * 2.0);

        // The side padding only rises as the sheet widens, and never past
        // the token.
        let mut last = 0.0;
        for width in [356.0, 480.0, 608.0, 700.0, 820.0] {
            let padding = page_padding(Vec2::new(width, 704.0), &tokens);
            assert_eq!(padding.left, padding.right);
            assert!(padding.left >= last, "{width}");
            assert!(padding.left <= layout.content_pad_x, "{width}");
            last = padding.left;
        }
        // 608 is a 640-wide window without the sidebar: the text is wider
        // than the fixed 2 * content_pad_x it used to get.
        let window = page_padding(Vec2::new(608.0, 704.0), &tokens);
        assert!(608.0 - window.left - window.right > 608.0 - 2.0 * layout.content_pad_x);
        // A short window trims the top and bottom rest, down to space_xl.
        let short = page_padding(Vec2::new(608.0, 264.0), &tokens);
        assert!(short.top >= tokens.control.space_xl && short.top < layout.content_pad_top);
        assert!(
            short.bottom >= tokens.control.space_xl * 2.0
                && short.bottom < layout.content_pad_bottom
        );
        // A page narrower than its own padding never gets negative content:
        // the side padding yields instead.
        for width in [0.0, 8.0, 24.0, 64.0] {
            let tiny = page_padding(Vec2::new(width, 100.0), &tokens);
            assert!(tiny.left + tiny.right <= width.max(0.0) + 0.01, "{width}");
        }
    }

    #[test]
    fn line_at_holds_the_whole_line_of_a_character() {
        let text = "ab\ncde\n中f";
        assert_eq!(line_at(text, 0), 0..2);
        assert_eq!(line_at(text, 2), 0..2);
        assert_eq!(line_at(text, 4), 3..6);
        // Character offsets, not bytes: 中 starts at byte 7.
        assert_eq!(line_at(text, 7), 7..11);
        assert_eq!(line_at(text, 9), 7..11);
    }

    #[test]
    fn relative_image_destinations_join_the_document_folder() {
        assert_eq!(
            resolve(Some(Path::new("C:/docs")), "a.png"),
            Some(PathBuf::from("C:/docs/a.png"))
        );
        assert_eq!(
            resolve(Some(Path::new("C:/docs")), "<b c.png>"),
            Some(PathBuf::from("C:/docs/b c.png"))
        );
        assert_eq!(resolve(None, "a.png"), None);
        // What counts as absolute is the platform's call: a drive letter is
        // absolute on Windows only, so the test asks its own platform.
        let absolute = if cfg!(windows) {
            "C:/pictures/a.png"
        } else {
            "/pictures/a.png"
        };
        assert_eq!(resolve(None, absolute), Some(PathBuf::from(absolute)));
        assert_eq!(resolve(Some(Path::new("C:/docs")), "https://x/a.png"), None);
    }

    #[test]
    fn images_shrink_to_fit_but_never_grow() {
        let max = Vec2::new(820.0, 480.0);
        assert_eq!(
            fitted(Vec2::new(1200.0, 600.0), max),
            Vec2::new(820.0, 410.0)
        );
        assert_eq!(fitted(Vec2::new(100.0, 50.0), max), Vec2::new(100.0, 50.0));
        // Tall images are bounded by the height, not the width.
        assert_eq!(
            fitted(Vec2::new(480.0, 960.0), max),
            Vec2::new(240.0, 480.0)
        );
        assert_eq!(fitted(Vec2::ZERO, max), Vec2::ZERO);
    }

    #[test]
    fn undo_history_steps_both_ways_and_clears_redo_on_edit() {
        use eframe::egui::util::undoer::Undoer;

        let mut undoer: Undoer<(CCursorRange, String)> = Undoer::default();
        let at =
            |index: usize, text: &str| (CCursorRange::one(CCursor::new(index)), text.to_owned());
        let a = at(1, "ab");
        let b = at(2, "abc");
        undoer.add_undo(&a);
        undoer.add_undo(&b);
        assert!(undoer.has_undo(&b));
        assert!(!undoer.has_redo(&b));
        let back = undoer.undo(&b).cloned().unwrap();
        assert_eq!(back, a);
        assert!(undoer.has_redo(&back));
        let forward = undoer.redo(&back).cloned().unwrap();
        assert_eq!(forward, b);
        let back = undoer.undo(&b).cloned().unwrap();
        assert_eq!(back, a);
        // An edit after undo starts a new branch and drops the redo states.
        let c = at(3, "abcd");
        undoer.feed_state(1.0, &c);
        assert!(!undoer.has_redo(&c));
        undoer.feed_state(2.5, &c);
        assert_eq!(undoer.undo(&c).cloned().unwrap(), a);
    }

    #[test]
    fn default_undoer_keeps_the_newest_hundred_full_text_points() {
        use eframe::egui::util::undoer::Undoer;

        let mut undoer: Undoer<(CCursorRange, String)> = Undoer::default();
        let at =
            |index: usize, text: &str| (CCursorRange::one(CCursor::new(index)), text.to_owned());
        for i in 0..150 {
            undoer.add_undo(&at(i, &format!("text {i}")));
        }

        let mut current = at(149, "text 149");
        let mut steps = 0;
        let mut oldest = current.clone();
        while let Some(previous) = undoer.undo(&current).cloned() {
            current = previous;
            oldest = current.clone();
            steps += 1;
        }
        // egui's default keeps 100 states, so the newest one has 99 steps back.
        assert_eq!(steps, 99);
        assert_eq!(oldest.1, "text 50");
        assert_eq!(undoer.redo(&current).cloned().expect("redo").1, "text 51");
    }

    #[test]
    fn page_history_restores_text_and_cursor() {
        let ctx = egui::Context::default();
        let id = edit_id(1);
        let mut text = "hello world".to_owned();
        let mut state = TextEditState::default();
        let mut undoer = state.undoer();
        undoer.add_undo(&(CCursorRange::one(CCursor::new(0)), String::new()));
        undoer.add_undo(&(CCursorRange::one(CCursor::new(5)), "hello".to_owned()));
        undoer.add_undo(&(CCursorRange::one(CCursor::new(11)), text.clone()));
        state.set_undoer(undoer);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(11))));
        state.store(&ctx, id);

        assert_eq!(history_available(&ctx, id, &text), (true, false));
        assert!(history_step(&ctx, id, &mut text, false));
        assert_eq!(text, "hello");
        let state = TextEditState::load(&ctx, id).unwrap();
        assert_eq!(state.cursor.char_range().unwrap().primary.index, 5);
        assert_eq!(history_available(&ctx, id, &text), (true, true));

        assert!(history_step(&ctx, id, &mut text, false));
        assert_eq!(text, "");
        assert_eq!(history_available(&ctx, id, &text), (false, true));
        assert!(!history_step(&ctx, id, &mut text, false));

        assert!(history_step(&ctx, id, &mut text, true));
        assert_eq!(text, "hello");
        assert!(history_step(&ctx, id, &mut text, true));
        assert_eq!(text, "hello world");
        assert_eq!(history_available(&ctx, id, &text), (true, false));
    }

    #[test]
    fn cell_history_writes_only_the_cell_content() {
        let ctx = egui::Context::default();
        let id = edit_id(2);
        let mut text = "intro\n\n| A | B |\n| - | - |\n| ab | cd |\n\noutro".to_owned();
        let before = text.clone();
        let blocks = table_model::tables(&text);
        let table = &blocks[0];
        let location = table_model::CellLocation {
            table: 0,
            row: 2,
            col: 0,
        };
        let content = table.row(2).unwrap().cells[0].content.clone();
        let base = char_index(&text, content.start);
        let widget = table_grid::cell_id(id, 7, location);
        let mut grid = table_grid::load_state(&ctx, id);
        grid.segmented = true;
        grid.epoch = 7;
        grid.active_cell = Some(location);
        grid.history = Some(table_grid::HistoryAnchor {
            widget,
            range: base..base + 2,
            text: "ab".to_owned(),
        });
        table_grid::store_state(&ctx, id, grid);

        let mut state = TextEditState::default();
        let mut undoer = state.undoer();
        undoer.add_undo(&(CCursorRange::one(CCursor::new(1)), "a".to_owned()));
        undoer.add_undo(&(CCursorRange::one(CCursor::new(2)), "ab".to_owned()));
        state.set_undoer(undoer);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(2))));
        state.store(&ctx, widget);

        assert_eq!(history_available(&ctx, id, &text), (true, false));
        assert!(history_step(&ctx, id, &mut text, false));
        assert_eq!(text, before.replacen("| ab | cd |", "| a | cd |", 1));
        assert_eq!(history_available(&ctx, id, &text), (false, true));
        let state = TextEditState::load(&ctx, widget).unwrap();
        assert_eq!(state.cursor.char_range().unwrap().primary.index, 1);

        assert!(history_step(&ctx, id, &mut text, true));
        assert_eq!(text, before);
    }

    #[test]
    fn segment_history_maps_local_cursor_back_to_the_document() {
        let ctx = egui::Context::default();
        let id = edit_id(3);
        let text0 = "alpha\n\n| A |\n| - |\n| x |\n\nbeta gamma\n";
        let mut text = text0.to_owned();
        let ranges = segments(&text);
        assert_eq!(ranges.len(), 2);
        let index = 1;
        let global = ranges[index].clone();
        let local = text[global.clone()].to_owned();
        let start = char_index(&text, global.start);
        let widget = table_grid::segment_id(id, 4, index);
        let grid = table_grid::EditorState {
            segmented: true,
            epoch: 4,
            active_segment: Some(index),
            history: Some(table_grid::HistoryAnchor {
                widget,
                range: start..start + local.chars().count(),
                text: local.clone(),
            }),
            ..Default::default()
        };
        table_grid::store_state(&ctx, id, grid);

        let mut state = TextEditState::default();
        let mut undoer = state.undoer();
        undoer.add_undo(&(
            CCursorRange::one(CCursor::new(1)),
            "\nbeta gamma".to_owned(),
        ));
        undoer.add_undo(&(
            CCursorRange::one(CCursor::new(local.chars().count())),
            local.clone(),
        ));
        state.set_undoer(undoer);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(local.chars().count()))));
        state.store(&ctx, widget);

        assert_eq!(history_available(&ctx, id, &text), (true, false));
        assert!(history_step(&ctx, id, &mut text, false));
        assert_eq!(text, format!("{}\nbeta gamma", &text0[..global.start]));
        assert_eq!(super::selection(&ctx, id), start + 1..start + 1);
        // Two states only: this undo reached the oldest one.
        assert_eq!(history_available(&ctx, id, &text), (false, true));
        assert!(history_step(&ctx, id, &mut text, true));
        assert_eq!(text, text0);
    }

    #[test]
    fn stale_cell_history_is_refused_without_touching_text() {
        let ctx = egui::Context::default();
        let id = edit_id(4);
        let mut text = "| A |\n| - |\n| new |\n| ab |\n".to_owned();
        let location = table_model::CellLocation {
            table: 0,
            row: 2,
            col: 0,
        };
        let widget = table_grid::cell_id(id, 1, location);
        let grid = table_grid::EditorState {
            segmented: true,
            epoch: 1,
            active_cell: Some(location),
            history: Some(table_grid::HistoryAnchor {
                widget,
                range: 14..16,
                text: "ab".to_owned(),
            }),
            ..Default::default()
        };
        table_grid::store_state(&ctx, id, grid);
        let mut state = TextEditState::default();
        let mut undoer = state.undoer();
        undoer.add_undo(&(CCursorRange::one(CCursor::new(1)), "a".to_owned()));
        undoer.add_undo(&(CCursorRange::one(CCursor::new(2)), "ab".to_owned()));
        state.set_undoer(undoer);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(2))));
        state.store(&ctx, widget);

        // A row was inserted without the editor being told: the anchor's span
        // and text no longer match, so the old local history must not apply.
        let before = text.clone();
        assert_eq!(history_available(&ctx, id, &text), (false, false));
        assert!(!history_step(&ctx, id, &mut text, false));
        assert_eq!(text, before);
        assert!(!history_step(&ctx, id, &mut text, true));
        assert_eq!(text, before);
    }

    #[test]
    fn click_maps_to_openable_link_text_only() {
        let text = concat!(
            "[inline](https://example.com) <https://auto.example> https://bare.example\n",
            "[ref][r] [shortcut] [mail](mailto:hi@example.com)\n",
            "[rel](./local.md) [anchor](#part) [js](javascript:alert(1))\n",
            "![alt](https://img.example) `[code](https://code.example)` $[math](https://math.example)$\n",
            "\n",
            "[r]: https://ref.example\n",
            "[shortcut]: https://shortcut.example\n",
        );
        let links = super::markdown::links(text);
        let mut targets: Vec<&str> = links.iter().map(|link| link.target.as_str()).collect();
        targets.sort_unstable();
        assert_eq!(
            targets,
            [
                "#part",
                "./local.md",
                "https://auto.example",
                "https://bare.example",
                "https://example.com",
                "https://ref.example",
                "https://shortcut.example",
                "javascript:alert(1)",
                "mailto:hi@example.com",
            ]
        );
        let at = |index| super::markdown::link_at_char(text, index);
        for link in &links {
            let first = char_index(text, link.text.start);
            let last = char_index(text, link.text.end) - 1;
            let edge = char_index(text, link.text.end);
            let openable =
                link.target.starts_with("https://") || link.target.starts_with("mailto:");
            for index in [first, last, edge] {
                assert_eq!(
                    link_to_open(index, at).map(|found| found.target),
                    openable.then(|| link.target.clone()),
                    "target {:?} at char {index}",
                    link.target
                );
            }
        }
        // Only the reference's visible label opens it, not the `[r]` suffix.
        let suffix = char_index(text, text.find("[ref][r]").unwrap() + "[ref]".len());
        for index in [suffix, suffix + 1, suffix + 3] {
            assert!(
                link_to_open(index, at).is_none(),
                "reference suffix {index}"
            );
        }
        let len = text.chars().count();
        for index in [0, len] {
            assert!(link_to_open(index, at).is_none(), "char {index}");
        }
        for needle in [
            "![alt]",
            "https://img.example",
            "[code]",
            "https://code.example",
            "[math]",
            "https://math.example",
            "[r]:",
            "https://ref.example",
            "[shortcut]:",
            "https://shortcut.example",
            "https://example.com)",
        ] {
            let index = char_index(text, text.find(needle).unwrap());
            assert!(
                link_to_open(index, at).is_none(),
                "{needle:?} must not open at char {index}"
            );
        }
    }

    #[test]
    fn relative_link_does_not_fall_back_to_a_previous_openable_link() {
        let link = |start: usize, end: usize, target: &str| super::markdown::Link {
            source: start..end,
            text: start..end,
            target: target.to_owned(),
        };
        let open = link(0, 1, "https://a.example");
        let relative = link(1, 2, "./b.md");
        let at = |index| match index {
            0 => Some(open.clone()),
            1 => Some(relative.clone()),
            _ => None,
        };
        assert_eq!(
            link_to_open(0, at).map(|found| found.target),
            Some("https://a.example".to_owned())
        );
        assert!(link_to_open(1, at).is_none());
        // Boundary retry is one character only, and a relative link there must
        // not let the openable link before it take over.
        assert!(link_to_open(2, at).is_none());
    }

    #[test]
    fn selection_shapes_hug_single_row_and_join_multiline_rows() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        super::style::install(&ctx);
        let tokens = Tokens::light();
        let mut single_shapes = Vec::new();
        let mut single_bounds = None;
        let mut multi_shapes = Vec::new();
        let mut multi_row_rect = Rect::NOTHING;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let galley = ctx.fonts(|fonts| {
                fonts.layout_no_wrap(
                    "hello world".to_owned(),
                    egui::FontId::proportional(16.0),
                    egui::Color32::BLACK,
                )
            });
            let (shapes, bounds) =
                super::selection_shapes(&galley, egui::Pos2::ZERO, 2..7, &tokens);
            single_shapes = shapes;
            single_bounds = bounds;
            if let Some(row) = galley.rows.first() {
                multi_row_rect = row.rect;
            }
            let multi = ctx.fonts(|fonts| {
                fonts.layout(
                    "first line\n\nthird line".to_owned(),
                    egui::FontId::proportional(16.0),
                    egui::Color32::BLACK,
                    400.0,
                )
            });
            let (shapes, _) = super::selection_shapes(&multi, egui::Pos2::ZERO, 3..18, &tokens);
            multi_shapes = shapes;
        });
        assert_eq!(single_shapes.len(), 1);
        let bounds = single_bounds.expect("single-line selection bounds");
        assert!(bounds.top() >= multi_row_rect.top());
        assert!(bounds.bottom() <= multi_row_rect.bottom());
        assert_eq!(multi_shapes.len(), 3);
        let egui::Shape::Rect(first) = &multi_shapes[0] else {
            panic!("expected rect shape");
        };
        let egui::Shape::Rect(mid) = &multi_shapes[1] else {
            panic!("expected rect shape");
        };
        let egui::Shape::Rect(last) = &multi_shapes[2] else {
            panic!("expected rect shape");
        };
        assert!(first.rounding.nw > 0.0 && first.rounding.sw == 0.0);
        assert_eq!(mid.rounding, egui::Rounding::ZERO);
        assert!(last.rounding.nw == 0.0 && last.rounding.sw > 0.0);
    }

    #[test]
    fn segment_click_maps_characters_back_to_document_bytes() {
        let text = concat!(
            "before [top](https://top.example)\n\n",
            "| A | B |\n| - | - |\n| 1 | 2 |\n\n",
            "中文 [段内](https://segment.example) tail\n",
        );
        let ranges = segments(text);
        assert_eq!(ranges.len(), 2);
        let links = super::markdown::links(text);
        for (range, target) in [
            (&ranges[0], "https://top.example"),
            (&ranges[1], "https://segment.example"),
        ] {
            let link = links.iter().find(|link| link.target == target).unwrap();
            let base = char_index(text, range.start);
            let first = char_index(text, link.text.start) - base;
            let last = char_index(text, link.text.end) - base - 1;
            let edge = char_index(text, link.text.end) - base;
            for index in [first, last, edge] {
                assert_eq!(
                    link_to_open(index, |i| segment_link(text, range, i)).map(|found| found.target),
                    Some(target.to_owned()),
                    "target {target:?} at local char {index}"
                );
            }
            let local_len = text[range.clone()].chars().count();
            assert!(link_to_open(0, |i| segment_link(text, range, i)).is_none());
            assert!(link_to_open(local_len, |i| segment_link(text, range, i)).is_none());
        }
        // The second segment's local index must not resolve against the first
        // segment, nor the other way around.
        let second = &ranges[1];
        let second_link = links
            .iter()
            .find(|link| link.target == "https://segment.example")
            .unwrap();
        let local = char_index(text, second_link.text.start) - char_index(text, second.start);
        assert!(link_to_open(local, |i| segment_link(text, &ranges[0], i)).is_none());
    }

    #[test]
    fn pointer_inside_a_link_label_opens_even_on_its_trailing_edge() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let text = "[链接 label](https://example.com) after";
        let target = "https://example.com";
        let galley = ctx.fonts(|fonts| {
            fonts.layout_no_wrap(
                text.to_owned(),
                egui::FontId::proportional(16.0),
                egui::Color32::BLACK,
            )
        });
        let origin = egui::pos2(10.0, 20.0);
        let at = |index| super::markdown::link_at_char(text, index);
        let links = super::markdown::links(text);
        let link = links.iter().find(|link| link.target == target).unwrap();
        let first = char_index(text, link.text.start);
        let edge = char_index(text, link.text.end);
        let y = galley.pos_from_ccursor(CCursor::new(first)).center().y;
        let glyph = |index: usize| {
            let left = galley.pos_from_ccursor(CCursor::new(index)).left();
            let right = galley.pos_from_ccursor(CCursor::new(index + 1)).left();
            (left, right)
        };
        let click = |local_x: f32, local_y: f32| {
            link_under_pointer(
                egui::pos2(origin.x + local_x, origin.y + local_y),
                &galley,
                origin,
                at,
            )
            .map(|found| found.target)
        };

        let middle = first + 4;
        let (left, right) = glyph(middle);
        assert_eq!(
            click((left + right) / 2.0, y),
            Some(target.to_owned()),
            "a click inside the label opens the link"
        );

        let (left, right) = glyph(edge - 1);
        let trailing_x = left + (right - left) * 0.75;
        assert_eq!(
            galley
                .cursor_from_pos(egui::vec2(trailing_x, y))
                .ccursor
                .index,
            edge,
            "the trailing half of the last glyph maps past the label"
        );
        assert_eq!(
            click(trailing_x, y),
            Some(target.to_owned()),
            "the label's trailing boundary still opens it"
        );

        let after = char_index(text, text.find("after").unwrap());
        let (left, right) = glyph(after);
        assert_eq!(click((left + right) / 2.0, y), None);
        let destination = char_index(text, text.find("https://").unwrap() + 2);
        let (left, right) = glyph(destination);
        assert_eq!(click((left + right) / 2.0, y), None);

        // A galley ending in the link: egui clamps clicks right of it or below
        // it to the end of the text, where the boundary fallback would find the
        // label unless the hit test first requires the pointer inside the galley.
        let tight_text = "[链接 label](https://example.com)";
        let tight = ctx.fonts(|fonts| {
            fonts.layout_no_wrap(
                tight_text.to_owned(),
                egui::FontId::proportional(16.0),
                egui::Color32::BLACK,
            )
        });
        let tight_at = |index| super::markdown::link_at_char(tight_text, index);
        let tight_y = tight.pos_from_ccursor(CCursor::new(2)).center().y;
        let inside_x = (tight.pos_from_ccursor(CCursor::new(2)).left()
            + tight.pos_from_ccursor(CCursor::new(3)).left())
            / 2.0;
        let tight_click = |local_x: f32, local_y: f32| {
            link_under_pointer(
                egui::pos2(origin.x + local_x, origin.y + local_y),
                &tight,
                origin,
                tight_at,
            )
            .map(|found| found.target)
        };
        assert_eq!(tight_click(inside_x, tight_y), Some(target.to_owned()));
        assert_eq!(tight_click(tight.rect.right() + 5.0, tight_y), None);
        assert_eq!(tight_click(inside_x, tight.rect.bottom() + 5.0), None);
        assert_eq!(tight_click(-5.0, tight_y), None);
    }

    #[test]
    fn typing_in_a_segment_with_tables_lays_out_the_edited_text() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut tab = crate::tabs::Tab::new(77);
        tab.text = concat!(
            "第一段**中文**文字，继续写一些内容让它换行排版。\n\n",
            "| 列 | 值 |\n| --- | --- |\n| 甲 | 乙 |\n\n",
            "尾段中文。"
        )
        .to_owned();
        let tokens = Tokens::light();
        let mut images = Images::default();
        let page = Page {
            jump: Some(Jump::Range(0..0)),
            ..Page::default()
        };
        let input = |events: Vec<egui::Event>| egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            ..Default::default()
        };
        let frame = |tab: &mut crate::tabs::Tab, images: &mut Images, events: Vec<egui::Event>| {
            let _ = ctx.run(input(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::show(
                        ui,
                        tab,
                        &tokens,
                        16.0,
                        &page,
                        images,
                        &mut crate::tex::service::TexService::default(),
                    );
                });
            });
        };

        // The first frame places the caret in the paragraph before the table,
        // which is drawn by its own segment widget.
        frame(&mut tab, &mut images, Vec::new());
        // The widget edits its local buffer before writing it back. Laying the
        // result out with spans from the longer pre-edit text used to slice
        // inside a multi-byte character.
        frame(&mut tab, &mut images, vec![egui::Event::Text("x".into())]);
        frame(&mut tab, &mut images, Vec::new());
        assert_eq!(tab.text.matches('x').count(), 1, "{}", tab.text);
        assert!(tab.text.starts_with("x第一段**中文**文字"), "{}", tab.text);
        assert!(tab.text.contains("| 列 | 值 |"), "{}", tab.text);
    }

    #[test]
    fn outline_and_range_jumps_scroll_the_target_segment_into_view() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let heading = "### 阶段 1：检测盘点（不改代码）";
        let filler = "填充中文段落，把下面的标题推到首屏之外，确保跳转会滚动正文。\n\n";
        let tail = "目标行之后的正文。\n\n".repeat(8);
        let text = format!(
            "开头中文。\n\n| 列 | 值 |\n| --- | --- |\n| 甲 | 乙 |\n\n{}{heading}\n\n{tail}",
            filler.repeat(20)
        );
        let line = text.lines().position(|line| line == heading).unwrap();
        let heading_byte = text.find(heading).unwrap();
        let phrase = "检测盘点";
        let phrase_at = heading_byte + heading.find(phrase).unwrap();
        let phrase_bytes = phrase_at..phrase_at + phrase.len();
        let phrase_chars =
            char_index(&text, phrase_bytes.start)..char_index(&text, phrase_bytes.end);
        let expected_char = char_index(&text, heading_byte);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let run = |jump: Option<Jump>, tab: &mut crate::tabs::Tab, at: f64, images: &mut Images| {
            let page = Page {
                jump,
                ..Page::default()
            };
            let input = egui::RawInput {
                time: Some(at),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 800.0),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let scroll_id = ("editor scroll", tab.id);
                    egui::ScrollArea::vertical()
                        .id_salt(scroll_id)
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            super::show(
                                ui,
                                tab,
                                &tokens,
                                16.0,
                                &page,
                                images,
                                &mut crate::tex::service::TexService::default(),
                            );
                        });
                });
            });
            fn heading_pos(shape: &egui::Shape, heading: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Text(t) => {
                        let at = t.galley.text().find(heading)?;
                        let chars = t.galley.text()[..at].chars().count();
                        Some(
                            t.galley
                                .pos_from_ccursor(CCursor::new(chars))
                                .translate(t.pos.to_vec2())
                                .left_top(),
                        )
                    }
                    egui::Shape::Vec(shapes) => {
                        shapes.iter().find_map(|shape| heading_pos(shape, heading))
                    }
                    _ => None,
                }
            }
            output
                .shapes
                .iter()
                .find_map(|clipped| heading_pos(&clipped.shape, heading))
        };

        let mut tab = crate::tabs::Tab::new(79);
        tab.text = text.clone();
        // With block-level virtualization the target heading is its own
        // off-screen item, so it is not painted before the jump.
        let _ = run(None, &mut tab, 0.0, &mut images);
        let _ = run(Some(Jump::Line(line)), &mut tab, 0.02, &mut images);
        assert_eq!(
            super::selection(&ctx, edit_id(tab.id)),
            expected_char..expected_char
        );
        let mut at = 0.04;
        let mut seen = None;
        for _ in 0..40 {
            at += 0.02;
            if let Some(pos) = run(None, &mut tab, at, &mut images) {
                seen = Some(pos);
            }
        }
        let pos = seen.expect("the heading scrolls into view");
        assert!(
            (350.0..450.0).contains(&pos.y),
            "the target is centered in the viewport: {pos:?}"
        );

        let mut range_tab = crate::tabs::Tab::new(81);
        range_tab.text = text;
        let _ = run(
            Some(Jump::Range(phrase_bytes)),
            &mut range_tab,
            1.0,
            &mut images,
        );
        assert_eq!(super::selection(&ctx, edit_id(range_tab.id)), phrase_chars);
    }

    /// Paints `text` on a `width` wide page and returns the galleys the page
    /// drew, as the widget handed them to the painter.
    fn painted_galleys(text: &str, width: f32) -> Vec<std::sync::Arc<egui::Galley>> {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let mut tab = crate::tabs::Tab::new(78);
        tab.text = text.to_owned();
        let tokens = Tokens::light();
        let mut images = Images::default();
        let page = Page::default();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 800.0),
            )),
            ..Default::default()
        };
        let mut painted = Vec::new();
        for _ in 0..3 {
            let output = ctx.run(input(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::show(
                        ui,
                        &mut tab,
                        &tokens,
                        16.0,
                        &page,
                        &mut images,
                        &mut crate::tex::service::TexService::default(),
                    );
                });
            });
            painted.clear();
            for clipped in output.shapes {
                if let egui::Shape::Text(text) = clipped.shape {
                    painted.push(text.galley);
                }
            }
        }
        painted
    }

    /// Every row the widget painted stays inside the width it wrapped at.
    fn assert_painted_fits(galley: &egui::Galley, what: &str) {
        let wrap = galley.job.wrap.max_width;
        assert!(wrap > 0.0 && wrap.is_finite(), "{what}: wrap {wrap}");
        for (index, row) in galley.rows.iter().enumerate() {
            let line: String = row.glyphs.iter().map(|glyph| glyph.chr).collect();
            assert!(
                row.rect.max.x <= wrap + 0.01,
                "{what}: row {index} ends at {} past its {wrap} wrap: {line:?}",
                row.rect.max.x
            );
            assert!(
                row.visuals.mesh_bounds.max.x <= wrap + 0.01,
                "{what}: row {index} mesh ends at {} past {wrap}",
                row.visuals.mesh_bounds.max.x
            );
        }
        assert!(
            galley.rect.max.x <= wrap + 0.01,
            "{what}: the galley ends at {} past {wrap}",
            galley.rect.max.x
        );
    }

    /// The item's first row keeps its marker and text column, every row after
    /// it starts at that column, and at least one row continues it.
    fn assert_painted_hangs(galley: &egui::Galley, what: &str) -> f32 {
        let start = galley
            .rows
            .iter()
            .position(|row| !row.glyphs.is_empty())
            .expect("the item has rows");
        let first = &galley.rows[start];
        let content = first
            .glyphs
            .iter()
            .position(|glyph| !glyph.chr.is_whitespace() && glyph.chr != '-')
            .expect("the item has content");
        let column = first.glyphs[content].pos.x;
        assert!(column > 4.0, "{what}: the text column is {column}");
        let mut continued = 0;
        for (index, row) in galley.rows.iter().enumerate().skip(start + 1) {
            if row.glyphs.is_empty() || galley.rows[index - 1].ends_with_newline {
                continue;
            }
            assert_eq!(
                row.rect.min.x, column,
                "{what}: row {index} hangs from its content"
            );
            continued += 1;
        }
        assert!(continued >= 1, "{what}: the item wraps");
        column
    }

    #[test]
    fn a_narrow_page_wraps_a_long_list_item_inside_its_width() {
        let text = "- alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon\n";
        let galleys = painted_galleys(text, 320.0);
        let galley = galleys
            .iter()
            .find(|galley| galley.text() == text)
            .expect("the page paints the paragraph");
        assert!(
            galley.job.wrap.max_width < 320.0,
            "the page column is narrower than the window"
        );
        assert_painted_fits(galley, "list");
        assert_painted_hangs(galley, "list");
    }

    #[test]
    fn a_narrow_page_wraps_a_long_list_item_after_a_table_inside_its_width() {
        let text = concat!(
            "| 列 | 值 |\n| --- | --- |\n| 甲 | 乙 |\n\n",
            "- alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon\n"
        );
        let galleys = painted_galleys(text, 320.0);
        let galley = galleys
            .iter()
            .find(|galley| galley.text().contains("alpha beta") && galley.text().len() < text.len())
            .expect("the segment paints its paragraph");
        assert_painted_fits(galley, "segment");
        assert_painted_hangs(galley, "segment");
    }

    fn virtual_run(
        ctx: &egui::Context,
        tab: &mut crate::tabs::Tab,
        tokens: &Tokens,
        images: &mut Images,
        page: &Page,
        at: f64,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            time: Some(at),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("editor scroll", tab.id))
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        super::show(
                            ui,
                            tab,
                            tokens,
                            16.0,
                            page,
                            images,
                            &mut crate::tex::service::TexService::default(),
                        );
                    });
            });
        })
    }

    fn virtual_marker_pos(shape: &egui::Shape, marker: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) => {
                let at = text.galley.text().find(marker)?;
                let chars = text.galley.text()[..at].chars().count();
                Some(
                    text.galley
                        .pos_from_ccursor(CCursor::new(chars))
                        .translate(text.pos.to_vec2())
                        .left_top(),
                )
            }
            egui::Shape::Vec(shapes) => shapes
                .iter()
                .find_map(|shape| virtual_marker_pos(shape, marker)),
            _ => None,
        }
    }

    fn virtual_marker(output: &egui::FullOutput, marker: &str) -> Option<egui::Pos2> {
        output
            .shapes
            .iter()
            .find_map(|clipped| virtual_marker_pos(&clipped.shape, marker))
    }

    fn virtualization_text() -> String {
        let mut text = String::from("TOP_MARKER\n\n| k | v |\n| --- | --- |\n| a | b |\n\n");
        for index in 0..40 {
            text.push_str(&format!(
                "filler paragraph {index} with enough words to take one full line in the editor.\n\n| k | v |\n| --- | --- |\n| a | b |\n\n"
            ));
        }
        text.push_str("FAR_TARGET_HEADING\n\nAfter the far target.\n");
        for index in 0..20 {
            text.push_str(&format!(
                "trailing paragraph {index} leaves room below the target for a centered jump.\n\n"
            ));
        }
        text
    }

    #[test]
    fn virtualization_skips_far_segments_and_jumps_to_them() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let target_byte = text.find("FAR_TARGET_HEADING").unwrap();
        let target_char = char_index(&text, target_byte);
        let mut tab = crate::tabs::Tab::new(91);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let first = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.0, vec![]);
        assert!(virtual_marker(&first, "TOP_MARKER").is_some());
        assert!(
            virtual_marker(&first, "FAR_TARGET_HEADING").is_none(),
            "the first frame must not lay out far-away segments"
        );

        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let mut at = 0.02;
        let mut frame = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, at, vec![]);
        let mut seen = None;
        for _ in 0..60 {
            if let Some(pos) = virtual_marker(&frame, "FAR_TARGET_HEADING") {
                seen = Some(pos);
            }
            at += 0.02;
            frame = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, at, vec![]);
            if let Some(pos) = virtual_marker(&frame, "FAR_TARGET_HEADING") {
                seen = Some(pos);
            }
        }
        let pos = seen.expect("the target segment is mounted after the jump");
        assert!(
            (300.0..500.0).contains(&pos.y),
            "the target rests inside the viewport: {pos:?}"
        );
        assert_eq!(
            super::selection(&ctx, edit_id(tab.id)),
            target_char..target_char
        );
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));
    }

    #[test]
    fn virtualization_keeps_an_off_screen_focus_alive_while_scrolling() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let target_byte = text.find("FAR_TARGET_HEADING").unwrap();
        let target_char = char_index(&text, target_byte);
        let mut tab = crate::tabs::Tab::new(92);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let mut at = 0.02;
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, at, vec![]);
        for _ in 0..30 {
            at += 0.02;
            let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, at, vec![]);
        }
        assert_eq!(
            super::selection(&ctx, edit_id(tab.id)),
            target_char..target_char
        );
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));

        let mut frame = None;
        for _ in 0..20 {
            at += 0.02;
            let events = vec![
                egui::Event::PointerMoved(egui::pos2(500.0, 400.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 2000.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            frame = Some(virtual_run(
                &ctx,
                &mut tab,
                &tokens,
                &mut images,
                &initial,
                at,
                events,
            ));
        }
        let frame = frame.unwrap();
        let top = virtual_marker(&frame, "TOP_MARKER").expect("scrolled back to the top");
        assert!(
            top.y >= 0.0 && top.y < 800.0,
            "top marker is visible: {top:?}"
        );
        assert_eq!(
            super::selection(&ctx, edit_id(tab.id)),
            target_char..target_char
        );
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));
        at += 0.02;
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &initial,
            at,
            vec![egui::Event::Text("Z".to_owned())],
        );
        assert!(
            tab.text.contains("ZFAR_TARGET_HEADING"),
            "typing still reaches the focused off-screen segment"
        );
        assert_eq!(
            super::selection(&ctx, edit_id(tab.id)),
            (target_char + 1)..(target_char + 1)
        );
    }

    #[test]
    fn virtualization_finds_and_focuses_a_far_table_cell() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut text = String::new();
        for index in 0..30 {
            text.push_str(&format!(
                "paragraph {index} before the target table.\n\n| k | v |\n| --- | --- |\n| a | b |\n\n"
            ));
        }
        text.push_str(
            "target table:\n\n| name | note |\n| --- | --- |\n| CELL_TARGET_anchor | value |\n\n",
        );
        for index in 0..20 {
            text.push_str(&format!(
                "trailing paragraph {index} leaves room below the target table.\n\n"
            ));
        }
        let target_byte = text.find("CELL_TARGET").unwrap();
        let target_end = target_byte + "CELL_TARGET".len();
        let target_char = char_index(&text, target_byte);
        let target_end_char = char_index(&text, target_end);
        let mut tab = crate::tabs::Tab::new(93);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Range(target_byte..target_end)),
            virtualize: true,
            ..Page::default()
        };
        let mut at = 0.02;
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, at, vec![]);
        for _ in 0..60 {
            at += 0.02;
            let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, at, vec![]);
        }
        assert_eq!(
            super::selection(&ctx, edit_id(tab.id)),
            target_char..target_end_char
        );
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));

        for _ in 0..20 {
            at += 0.02;
            let events = vec![
                egui::Event::PointerMoved(egui::pos2(500.0, 400.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 2000.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, at, events);
        }
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));
        at += 0.02;
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &initial,
            at,
            vec![egui::Event::Text("Z".to_owned())],
        );
        assert!(
            tab.text.contains("Z_anchor"),
            "typing replaces the selected text in the off-screen cell"
        );
        assert_eq!(
            super::selection(&ctx, edit_id(tab.id)),
            (target_char + 1)..(target_char + 1)
        );
    }

    #[test]
    fn virtual_cache_reuses_heights_until_key_or_content_changes() {
        let tokens = Tokens::light();
        let mut text = String::from(
            "first paragraph.\n\n| k | v |\n| --- | --- |\n| a | b |\n\nlast paragraph.\n",
        );
        let tables = table_model::tables(&text);
        let ranges = segments(&text);
        let items = virtual_items(&text, &ranges, &tables);
        let mut cache = VirtualCache::default();
        cache.prepare(&text, &items, &tables, &tokens, 16.0, 500.0, 1);
        assert_eq!(cache.entries[0].height, None);
        cache.entries[0].height = Some(123.0);
        cache.prepare(&text, &items, &tables, &tokens, 16.0, 500.0, 2);
        assert_eq!(cache.entries[0].height, Some(123.0));

        text = text.replace("first", "other");
        let tables = table_model::tables(&text);
        let ranges = segments(&text);
        let items = virtual_items(&text, &ranges, &tables);
        cache.prepare(&text, &items, &tables, &tokens, 16.0, 500.0, 3);
        assert_eq!(cache.entries[0].height, None);
        cache.entries[0].height = Some(456.0);
        cache.prepare(&text, &items, &tables, &tokens, 16.0, 600.0, 3);
        assert_eq!(cache.entries[0].height, None);
    }

    fn virtual_scroll(ctx: &egui::Context, id: egui::Id) -> Option<VirtualScroll> {
        ctx.data(|data| data.get_temp::<VirtualCache>(virtual_cache_id(id)))
            .and_then(|cache| cache.scroll)
    }

    #[test]
    fn explicit_selection_outranks_virtual_scroll_correction() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(94);
        tab.text = text.clone();
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.0, vec![]);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_some());

        let marker = "TOP_MARKER";
        let start = char_index(&text, text.find(marker).unwrap());
        let range = start..start + marker.chars().count();
        table_grid::request_selection(&ctx, edit_id(tab.id), range.clone(), true);
        let frame = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.04, vec![]);
        assert_eq!(super::selection(&ctx, edit_id(tab.id)), range);
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));
        assert!(virtual_marker(&frame, marker).is_some());
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_none());
    }

    #[test]
    fn virtual_scroll_stops_at_max_frames_cap() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(96);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.0, vec![]);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        let id = edit_id(tab.id);
        ctx.data_mut(|data| {
            let cache = data.get_temp_mut_or_default::<VirtualCache>(virtual_cache_id(id));
            let scroll = cache.scroll.as_mut().expect("scroll active");
            scroll.stable = 0;
            scroll.last_y = Some(-10_000.0);
            scroll.frames = super::MAX_VIRTUAL_SCROLL_FRAMES - 1;
        });
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.04, vec![]);
        assert!(virtual_scroll(&ctx, id).is_none());
    }

    #[test]
    fn document_edit_cancels_virtual_scroll_correction() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(95);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.0, vec![]);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_some());

        tab.text.push_str("\nchanged while the jump settles");
        tab.edited();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.04, vec![]);
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_none());
    }

    #[test]
    fn leaving_the_editor_stops_pinning_the_focused_segment() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let mut tab = crate::tabs::Tab::new(96);
        tab.text = text.clone();
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let range = 0.."TOP_MARKER".chars().count();
        table_grid::request_selection(&ctx, edit_id(tab.id), range.clone(), true);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.0, vec![]);
        assert_eq!(super::selection(&ctx, edit_id(tab.id)), range);
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));

        let mut at = 0.02;
        for _ in 0..12 {
            let events = vec![
                egui::Event::PointerMoved(egui::pos2(500.0, 400.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -2000.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, at, events);
            at += 0.02;
        }
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("another-widget")));
        let frame = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, at, vec![]);
        assert!(
            virtual_marker(&frame, "TOP_MARKER").is_none(),
            "focus elsewhere must stop the stale active segment from being mounted"
        );
    }

    #[test]
    fn held_jump_key_does_not_cancel_virtual_scroll_correction() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(101);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        // The find bar takes Enter before the jump is dispatched to the page.
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &initial,
            0.0,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_some());
        // The find bar's Enter is still held on the frames after the jump.
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.04, vec![]);
        assert!(
            virtual_scroll(&ctx, edit_id(tab.id)).is_some(),
            "a held jump key must not cancel the correction"
        );
    }

    #[test]
    fn new_key_press_cancels_virtual_scroll_correction() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(102);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &initial,
            0.0,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &initial,
            0.04,
            vec![egui::Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            virtual_scroll(&ctx, edit_id(tab.id)).is_none(),
            "a fresh navigation key takes over from the jump"
        );
    }

    #[test]
    fn key_repeat_does_not_cancel_virtual_scroll_correction() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(103);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &initial,
            0.0,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        // A read-only page keeps the held Enter from editing while we check
        // that its auto-repeat is not treated as a fresh manual takeover.
        let readonly = Page {
            virtualize: true,
            readonly: true,
            ..Page::default()
        };
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &readonly,
            0.04,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(ctx.input(|input| input.keys_down.contains(&egui::Key::Enter)));
        assert!(
            virtual_scroll(&ctx, edit_id(tab.id)).is_some(),
            "a repeat from the held jump key is not a new manual takeover"
        );
    }

    #[test]
    fn ime_input_cancels_the_virtual_scroll_correction() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(97);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.0, vec![]);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_some());
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &initial,
            0.04,
            vec![egui::Event::Ime(egui::ImeEvent::Enabled)],
        );
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_none());
    }

    #[test]
    fn a_missing_editor_pass_invalidates_the_virtual_scroll_correction() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let text = virtualization_text();
        let target_line = text
            .lines()
            .position(|line| line == "FAR_TARGET_HEADING")
            .unwrap();
        let mut tab = crate::tabs::Tab::new(98);
        tab.text = text;
        let initial = Page {
            virtualize: true,
            ..Page::default()
        };
        let jump = Page {
            jump: Some(Jump::Line(target_line)),
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.0, vec![]);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jump, 0.02, vec![]);
        let source = Page {
            source: true,
            virtualize: true,
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &source, 0.04, vec![]);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &initial, 0.06, vec![]);
        assert!(virtual_scroll(&ctx, edit_id(tab.id)).is_none());
    }

    fn for_each_painted_shape(output: &egui::FullOutput, mut visit: impl FnMut(&egui::Shape)) {
        fn walk(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
            visit(shape);
            if let egui::Shape::Vec(shapes) = shape {
                for shape in shapes {
                    walk(shape, visit);
                }
            }
        }
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut visit);
        }
    }

    fn painted_text(output: &egui::FullOutput, text: &str) -> bool {
        let mut found = false;
        for_each_painted_shape(output, |shape| {
            if let egui::Shape::Text(it) = shape {
                found |= it.galley.text() == text;
            }
        });
        found
    }

    fn painted_texture(output: &egui::FullOutput, texture: egui::TextureId) -> bool {
        let mut found = false;
        for_each_painted_shape(output, |shape| {
            if let egui::Shape::Mesh(mesh) = shape {
                found |= mesh.texture_id == texture;
            }
        });
        found
    }

    fn source_is_hidden(output: &egui::FullOutput, source: &str) -> bool {
        let mut found = false;
        let mut hidden = true;
        for_each_painted_shape(output, |shape| {
            let egui::Shape::Text(text) = shape else {
                return;
            };
            let Some(at) = text.galley.text().find(source) else {
                return;
            };
            let end = at + source.len();
            for section in &text.galley.job.sections {
                if section.byte_range.end <= at || end <= section.byte_range.start {
                    continue;
                }
                found = true;
                hidden &= section.format.font_id.size <= 1.0
                    && section.format.color == egui::Color32::TRANSPARENT;
            }
        });
        found && hidden
    }

    fn temp_png(name: &str, width: u32, height: u32) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("sodamd-view-{}-{name}.png", std::process::id()));
        image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([x as u8, y as u8, 128, 255])
        })
        .save(&path)
        .expect("the temp directory is writable");
        path
    }

    #[test]
    fn a_blurred_segment_with_an_image_draws_the_preview() {
        let path = temp_png("blurred-image", 24, 16);
        let name = path.file_name().unwrap().to_string_lossy();
        let image_source = format!("![preview]({name})");
        let text = format!(
            "intro paragraph\n\n{image_source}\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\ntail paragraph\n"
        );
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(110);
        tab.text = text.clone();
        tab.path = Some(path.clone());
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let texture = images.texture(&path).expect("the test image loads").id();
        let start = text.find(&image_source).unwrap();
        let range = start..start + image_source.chars().count();
        table_grid::request_selection(&ctx, edit_id(tab.id), range, true);

        let focused = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));
        assert!(
            !painted_texture(&focused, texture),
            "the focused image line should reveal its Markdown source"
        );
        assert!(!source_is_hidden(&focused, &image_source));

        ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("another-widget")));
        let blurred = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.04, vec![]);
        assert!(!super::has_editor_focus(&ctx, edit_id(tab.id)));
        assert!(
            painted_texture(&blurred, texture),
            "a blurred segment should draw the image preview, not its Markdown source"
        );
        assert!(
            source_is_hidden(&blurred, &image_source),
            "a blurred segment should reserve the image's rows and hide its source"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_blurred_segment_with_a_formula_draws_the_preview() {
        let formula = "$$\\frac{p}{q}$$";
        let text = format!(
            "intro paragraph\n\n{formula}\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\ntail paragraph\n"
        );
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(111);
        tab.text = text.clone();
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let start = text.find(formula).unwrap();
        let range = start..start + formula.chars().count();
        table_grid::request_selection(&ctx, edit_id(tab.id), range, true);

        let focused = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        assert!(super::has_editor_focus(&ctx, edit_id(tab.id)));
        assert!(
            !painted_text(&focused, "p") && !painted_text(&focused, "q"),
            "the focused formula line should reveal its Markdown source"
        );
        assert!(!source_is_hidden(&focused, formula));

        ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("another-widget")));
        let blurred = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.04, vec![]);
        assert!(!super::has_editor_focus(&ctx, edit_id(tab.id)));
        assert!(
            painted_text(&blurred, "p") && painted_text(&blurred, "q"),
            "a blurred segment should paint the formula preview, not its Markdown source"
        );
        assert!(
            source_is_hidden(&blurred, formula),
            "a blurred segment should reserve the formula's row and hide its source"
        );
    }

    #[test]
    fn resolve_rejects_unc_and_network_paths() {
        let base = Path::new("docs");
        for blocked in [
            r"\\attacker\share\a.png",
            "//attacker/share/a.png",
            r"\\?\UNC\attacker\share\a.png",
            "https://example.com/a.png",
            "file://attacker/share/a.png",
            "DATA:image/png;base64,AAAA",
        ] {
            assert_eq!(resolve(Some(base), blocked), None, "should block {blocked}");
            assert_eq!(resolve(None, blocked), None, "should block {blocked}");
        }
    }

    #[test]
    fn unmeasured_blocks_use_a_conservative_skip_margin() {
        let clip = Rect::from_min_size(egui::pos2(0.0, 1000.0), egui::vec2(800.0, 600.0));
        let margin = 300.0;
        let estimate = 20.0;
        assert!(virtual_item_visible(600.0, None, estimate, clip, margin));
        assert!(!virtual_item_visible(500.0, None, estimate, clip, margin));
        assert!(virtual_item_visible(1400.0, None, estimate, clip, margin));
        assert!(virtual_item_visible(
            500.0,
            Some(250.0),
            estimate,
            clip,
            margin
        ));
        assert!(!virtual_item_visible(
            500.0,
            Some(150.0),
            estimate,
            clip,
            margin
        ));
    }

    #[test]
    fn clear_state_removes_tab_entries_from_egui_memory() {
        let ctx = egui::Context::default();
        let id = edit_id(99);
        let seg_id = table_grid::segment_id(id, 0, 0);
        let cell_id = table_grid::cell_id(
            id,
            0,
            table_model::CellLocation {
                table: 0,
                row: 0,
                col: 0,
            },
        );
        TextEditState::default().store(&ctx, id);
        TextEditState::default().store(&ctx, seg_id);
        TextEditState::default().store(&ctx, cell_id);
        let mut grid = table_grid::EditorState::default();
        table_grid::track_widget(&mut grid, seg_id);
        table_grid::track_widget(&mut grid, cell_id);
        table_grid::store_state(&ctx, id, grid);
        ctx.data_mut(|data| {
            data.insert_temp(
                id.with("markdown-spans"),
                std::sync::Arc::new(super::CachedSpans {
                    revision: 1,
                    source_mode: false,
                    spans: std::sync::Arc::new(Vec::new()),
                    links: std::sync::Arc::new(Vec::new()),
                }),
            );
            data.insert_temp(virtual_cache_id(id), super::VirtualCache::default());
            data.insert_temp(egui::Id::new(("typewriter", id)), 3usize);
        });

        super::clear_state(&ctx, id);

        assert!(TextEditState::load(&ctx, id).is_none());
        assert!(TextEditState::load(&ctx, seg_id).is_none());
        assert!(TextEditState::load(&ctx, cell_id).is_none());
        assert!(
            ctx.data(|data| data
                .get_temp::<std::sync::Arc<super::CachedSpans>>(id.with("markdown-spans")))
                .is_none()
        );
        assert!(
            ctx.data(|data| data.get_temp::<super::VirtualCache>(virtual_cache_id(id)))
                .is_none()
        );
        assert!(
            ctx.data(|data| data.get_temp::<usize>(egui::Id::new(("typewriter", id))))
                .is_none()
        );
    }

    #[test]
    fn invalidate_clears_previous_epoch_widget_states() {
        let ctx = egui::Context::default();
        let id = edit_id(100);
        let seg_id = table_grid::segment_id(id, 0, 1);
        TextEditState::default().store(&ctx, seg_id);
        let mut grid = table_grid::EditorState::default();
        table_grid::track_widget(&mut grid, seg_id);
        table_grid::store_state(&ctx, id, grid);

        table_grid::invalidate(&ctx, id, None);

        let after = table_grid::load_state(&ctx, id);
        assert_eq!(after.epoch, 1);
        assert!(after.tracked.is_empty());
        assert!(TextEditState::load(&ctx, seg_id).is_none());
    }

    #[test]
    fn link_at_in_matches_link_at_on_cjk_and_front_matter() {
        let text = "---\ntitle: [ignored](https://front.example)\n---\n\n\
                    中文 [链接](https://a.example) 与 [two](https://b.example) end\n";
        let cached = super::markdown::links(text);
        for (byte, _) in text.char_indices() {
            assert_eq!(
                super::markdown::link_at_in(&cached, byte),
                super::markdown::link_at(text, byte),
                "mismatch at byte {byte}"
            );
        }
    }

    #[test]
    fn text_view_keystroke_publishes_updated_cached_spans_revision() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(42);
        tab.text = "hello [site](https://example.com)".to_owned();
        let page = Page::default();
        let raw = egui::RawInput {
            events: vec![egui::Event::Text("!".to_owned())],
            ..Default::default()
        };
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::show(
                    ui,
                    &mut tab,
                    &tokens,
                    tokens.typography.body,
                    &page,
                    &mut images,
                    &mut crate::tex::service::TexService::default(),
                );
            });
            super::focus(ctx, &tab);
        });
        let before_rev = tab.revision;
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::show(
                    ui,
                    &mut tab,
                    &tokens,
                    tokens.typography.body,
                    &page,
                    &mut images,
                    &mut crate::tex::service::TexService::default(),
                );
            });
        });
        // Block editing re-parses the whole document on the following frame.
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::show(
                    ui,
                    &mut tab,
                    &tokens,
                    tokens.typography.body,
                    &page,
                    &mut images,
                    &mut crate::tex::service::TexService::default(),
                );
            });
        });
        assert!(tab.revision > before_rev);
        let cached = ctx
            .data(|data| {
                data.get_temp::<std::sync::Arc<super::CachedSpans>>(
                    edit_id(tab.id).with("markdown-spans"),
                )
            })
            .expect("cached spans published");
        assert_eq!(cached.revision, tab.revision);
        assert_eq!(cached.links.len(), 1);
    }

    #[test]
    fn readonly_page_does_not_append_a_table_row_on_tab() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(120);
        tab.text = "| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let editable = Page::default();
        let readonly = Page {
            readonly: true,
            ..Page::default()
        };
        let tab_key = egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        // First frame lays the table out as segmented widgets.
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &editable, 0.0, vec![]);
        assert!(super::is_segmented(&ctx, id));
        let d = tab.text.find('d').expect("d cell");
        table_grid::request_selection(&ctx, id, d..d + 1, true);
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &editable,
            0.02,
            vec![],
        );
        assert!(super::has_editor_focus(&ctx, id));

        // Read-only: Tab is ignored and the table keeps its three rows.
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &readonly,
            0.04,
            vec![tab_key.clone()],
        );
        assert_eq!(tab.text, "| a | b |\n| --- | --- |\n| c | d |\n");

        // Editable: the same Tab appends a row from the last cell.
        table_grid::request_selection(&ctx, id, d..d + 1, true);
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &editable,
            0.06,
            vec![],
        );
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &editable,
            0.08,
            vec![tab_key],
        );
        assert_eq!(tab.text, "| a | b |\n| --- | --- |\n| c | d |\n|  |  |\n");
    }

    #[test]
    fn a_find_jump_in_segmented_view_does_not_take_focus() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(121);
        tab.text = "alpha\n\n| a | b |\n| --- | --- |\n| c | d |\n\nalpha needle\n".to_owned();
        let id = edit_id(tab.id);
        let plain = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &plain, 0.0, vec![]);
        assert!(super::is_segmented(&ctx, id));
        let needle = tab.text.rfind("needle").expect("needle");
        let found = super::Found {
            matches: std::iter::once(needle..needle + 6).collect(),
            current: Some(0),
        };
        // With the find bar open the query field keeps the keyboard.
        let searching = Page {
            jump: Some(Jump::Range(needle..needle + 6)),
            found: Some(found),
            ..Page::default()
        };
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &searching,
            0.02,
            vec![],
        );
        assert!(!super::has_editor_focus(&ctx, id));

        // Without the find bar the same jump focuses the target segment.
        let jumping = Page {
            jump: Some(Jump::Range(needle..needle + 6)),
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &jumping, 0.04, vec![]);
        assert!(super::has_editor_focus(&ctx, id));
    }

    #[test]
    fn focus_in_segmented_view_targets_the_first_segment() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(122);
        tab.text = "intro\n\n| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        assert!(super::is_segmented(&ctx, id));
        assert!(!super::has_editor_focus(&ctx, id));

        super::focus(&ctx, &tab);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        assert!(super::has_editor_focus(&ctx, id));
    }

    #[test]
    fn source_mode_takes_the_segmented_caret_and_drops_the_widget_state() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(123);
        tab.text = "| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let rich = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &rich, 0.0, vec![]);
        assert!(super::is_segmented(&ctx, id));
        let epoch = table_grid::load_state(&ctx, id).epoch;
        let d = tab.text.find('d').expect("d cell");
        table_grid::request_selection(&ctx, id, d..d + 1, true);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &rich, 0.02, vec![]);
        assert_eq!(super::selection(&ctx, id), d..d + 1);

        let source = Page {
            source: true,
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &source, 0.04, vec![]);
        let state = table_grid::load_state(&ctx, id);
        assert!(!state.segmented);
        assert!(state.epoch > epoch, "the segmented widgets were retired");
        assert!(state.active_range.is_none());
        assert!(state.tracked.is_empty());
        assert!(state.pending.is_none());
        assert_eq!(super::selection(&ctx, id), d..d + 1);
    }

    #[test]
    fn segmented_jump_to_a_table_line_lands_on_its_first_cell() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        for (line, cell_marker) in [(0usize, 'a'), (2, 'c')] {
            let mut tab = crate::tabs::Tab::new(130 + line as u64);
            tab.text = "| a | b |\n| --- | --- |\n| c | d |\n\nafter\n".to_owned();
            let id = edit_id(tab.id);
            let expected = char_index(&tab.text, tab.text.find(cell_marker).unwrap());
            let page = Page {
                jump: Some(Jump::Line(line)),
                ..Page::default()
            };
            let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
            assert!(super::is_segmented(&ctx, id));
            assert_eq!(super::selection(&ctx, id), expected..expected);
            assert!(super::has_editor_focus(&ctx, id));
        }

        let mut tab = crate::tabs::Tab::new(133);
        tab.text = "| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let end = tab.text.chars().count();
        let last = char_index(&tab.text, tab.text.find('d').unwrap() + 1);
        let page = Page {
            jump: Some(Jump::Range(end..end)),
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        assert_eq!(super::selection(&ctx, edit_id(tab.id)), last..last);
    }

    #[test]
    fn select_all_in_segmented_view_selects_the_whole_document() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(134);
        tab.text = "intro\n\n| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        assert!(super::is_segmented(&ctx, id));

        let chars = tab.text.chars().count();
        super::select_all(&ctx, &tab);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        assert_eq!(super::selection(&ctx, id), 0..chars);
        assert!(super::cross_selection(&ctx, id).is_some());

        let mut fresh = crate::tabs::Tab::new(135);
        fresh.text = "| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let fresh_id = edit_id(fresh.id);
        let fresh_chars = fresh.text.chars().count();
        let _ = virtual_run(&ctx, &mut fresh, &tokens, &mut images, &page, 0.06, vec![]);
        super::select_all(&ctx, &fresh);
        let _ = virtual_run(&ctx, &mut fresh, &tokens, &mut images, &page, 0.08, vec![]);
        assert_eq!(super::selection(&ctx, fresh_id), 0..fresh_chars);
    }

    #[test]
    fn focus_in_a_table_first_document_lands_on_a_cell() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(136);
        tab.text = "| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        assert!(!super::has_editor_focus(&ctx, id));
        super::focus(&ctx, &tab);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        let a = char_index(&tab.text, tab.text.find('a').unwrap());
        assert_eq!(super::selection(&ctx, id), a..a);
        assert!(super::has_editor_focus(&ctx, id));
    }

    #[test]
    fn task_box_click_toggles_in_a_segmented_document() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(137);
        tab.text = "intro\n\n| a | b |\n| --- | --- |\n| c | d |\n\n- [ ] task\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let first = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        assert!(super::is_segmented(&ctx, id));
        let marker = virtual_marker(&first, "[ ]").expect("the task box is drawn");
        let pos = marker + egui::vec2(3.0, 6.0);
        let button = |pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &page,
            0.02,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &page,
            0.04,
            vec![button(false)],
        );
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.06, vec![]);
        assert!(tab.text.contains("- [x] task"), "{}", tab.text);
        assert!(tab.text.contains("| a | b |"), "{}", tab.text);
    }

    /// The screen-space center of the first painted text containing `needle`.
    fn painted_text_center(output: &egui::FullOutput, needle: &str) -> Option<egui::Pos2> {
        let mut found = None;
        for_each_painted_shape(output, |shape| {
            if found.is_none()
                && let egui::Shape::Text(text) = shape
                && text.galley.text().contains(needle)
            {
                found = Some(text.pos + text.galley.rect.center().to_vec2());
            }
        });
        found
    }

    #[test]
    fn table_toolbar_action_keeps_focus_on_the_result_cell() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(139);
        tab.text = "| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let c = char_index(&tab.text, tab.text.find('c').unwrap());
        table_grid::request_selection(&ctx, id, c..c, true);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        assert!(super::has_editor_focus(&ctx, id));
        let focused = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.04, vec![]);
        let label = crate::strings(crate::Lang::En).item_table_row;
        let pos = painted_text_center(&focused, label).expect("table toolbar row is painted");
        let expected =
            crate::commands::table_edit(&tab.text, c..c, crate::commands::TableEdit::RowBelow)
                .expect("the toolbar action changes the table");
        let button = |pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &page,
            0.06,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &page,
            0.08,
            vec![button(false)],
        );
        for at in [0.10, 0.12] {
            let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, at, vec![]);
        }
        assert_eq!(tab.text, expected.text);
        let row_start = tab.text.rfind("|  |  |").expect("inserted row");
        let content_start = char_index(&tab.text, row_start + 3);
        assert_eq!(super::selection(&ctx, id), content_start..content_start);
        assert!(super::has_editor_focus(&ctx, id));
    }

    #[test]
    fn whole_line_multiline_selection_has_a_rect() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(142);
        tab.text = "first line\nsecond line\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let chars = tab.text.chars().count();
        super::select_chars(&ctx, id, 0..chars, true);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        let rect = tab.selection_rect.expect("full-line selection rect");
        assert!(rect.width() > 0.0 && rect.height() > 0.0, "{rect:?}");
    }

    #[test]
    fn cell_selection_and_caret_rects_reach_the_page() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(138);
        tab.text = "| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let d = char_index(&tab.text, tab.text.find('d').unwrap());
        table_grid::request_selection(&ctx, id, d..d + 1, true);
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        assert!(tab.selection_rect.is_some(), "cell selection rect");
        assert!(tab.caret_rect.is_some(), "cell caret rect");
    }

    #[test]
    fn segmented_typing_undoes_and_redoes_through_document_history() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let original = "intro\n\n| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let mut tab = crate::tabs::Tab::new(140);
        tab.text = original.clone();
        let id = edit_id(tab.id);
        let start = Page {
            jump: Some(Jump::Range(0..0)),
            ..Page::default()
        };
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &start, 0.0, vec![]);
        let _ = virtual_run(
            &ctx,
            &mut tab,
            &tokens,
            &mut images,
            &Page::default(),
            0.02,
            vec![egui::Event::Text("x".to_owned())],
        );
        assert!(tab.text.starts_with("xintro"), "{}", tab.text);
        assert_eq!(
            table_grid::document_history_available(&ctx, id),
            (true, false)
        );

        assert!(super::history_step(&ctx, id, &mut tab.text, false));
        assert_eq!(tab.text, original);
        assert_eq!(super::selection(&ctx, id), 0..0);
        assert_eq!(
            table_grid::document_history_available(&ctx, id),
            (false, true)
        );

        assert!(super::history_step(&ctx, id, &mut tab.text, true));
        assert!(tab.text.starts_with("xintro"), "{}", tab.text);
        assert_eq!(super::selection(&ctx, id), 1..1);
        assert_eq!(
            table_grid::document_history_available(&ctx, id),
            (true, false)
        );
    }

    #[test]
    fn rewrite_adjusts_caret_across_the_changed_fence_line() {
        let old_line = 6..13;
        assert_eq!(
            super::adjust_range_for_rewrite(15..15, old_line.clone(), 7, 9),
            17..17
        );
        assert_eq!(
            super::adjust_range_for_rewrite(8..8, old_line.clone(), 7, 9),
            8..8
        );
        assert_eq!(super::adjust_range_for_rewrite(5..5, old_line, 7, 9), 5..5);
    }

    #[test]
    fn snap_segmented_range_handles_table_pipes_and_the_document_end() {
        let text = "| a | b |\n| --- | --- |\n| c | d |\n";
        let tables = table_model::tables(text);
        let a = char_index(text, text.find('a').unwrap());
        assert_eq!(super::snap_segmented_range(text, &tables, 0..0), Some(a..a));
        let end = text.chars().count();
        let d_end = char_index(text, text.find('d').unwrap() + 1);
        assert_eq!(
            super::snap_segmented_range(text, &tables, end..end),
            Some(d_end..d_end)
        );
    }

    #[test]
    fn char_at_byte_walks_sorted_matches_once() {
        let text = "中文abc文";
        let mut cursor = (0, 0);
        assert_eq!(super::char_at_byte(text, 0, &mut cursor), 0);
        assert_eq!(super::char_at_byte(text, 3, &mut cursor), 1);
        assert_eq!(super::char_at_byte(text, 6, &mut cursor), 2);
        assert_eq!(super::char_at_byte(text, 9, &mut cursor), 5);
        // An out-of-order jump still resolves correctly.
        assert_eq!(super::char_at_byte(text, 3, &mut cursor), 1);
    }

    #[test]
    fn document_scan_and_render_caches_reuse_until_revision_changes() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(150);
        tab.text = "intro\n\n![alt](missing.png)\n\n$x^2$\n\nend\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let scan = ctx
            .data(|data| {
                data.get_temp::<std::sync::Arc<super::DocumentScan>>(id.with("document-scan"))
            })
            .expect("scan cached");
        assert_eq!(scan.revision, tab.revision);

        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        let scan2 = ctx
            .data(|data| {
                data.get_temp::<std::sync::Arc<super::DocumentScan>>(id.with("document-scan"))
            })
            .expect("scan cached");
        assert!(std::sync::Arc::ptr_eq(&scan, &scan2));

        tab.text.push_str("more\n");
        tab.edited();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.04, vec![]);
        let scan3 = ctx
            .data(|data| {
                data.get_temp::<std::sync::Arc<super::DocumentScan>>(id.with("document-scan"))
            })
            .expect("scan cached");
        assert_eq!(scan3.revision, tab.revision);
        assert!(!std::sync::Arc::ptr_eq(&scan, &scan3));
    }

    fn parsed_items(text: &str) -> Vec<super::VirtualItem> {
        let tables = super::table_model::tables(text);
        let ranges = super::block_segments(text, &tables);
        super::virtual_items(text, &ranges, &tables)
    }

    fn cached_item(
        cache: &super::ItemParseCache,
        needle: &str,
    ) -> std::sync::Arc<super::ItemParse> {
        cache
            .by_hash
            .values()
            .flatten()
            .find(|entry| entry.text.contains(needle))
            .cloned()
            .expect("cached item")
    }

    #[test]
    fn incremental_item_parse_matches_whole_document_parse() {
        let text = concat!(
            "---\ntitle: demo\n---\n\n",
            "Heading\n=======\n\n",
            "Paragraph with **bold**, `code`, $x^2$, [inline](https://example.com/a) and ",
            "https://example.org/b.\n\n",
            "<!-- comment\n\nstill comment -->\n\n",
            "- item one\nlazy continuation\n- item two\n\n",
            "> quote one\nlazy quote continuation\n\n",
            "```rust\nfn main() { let x = 1; }\n```\n\n",
            "~~~python\ndef f():\n    return 1\n~~~\n\n",
            "| a | b |\n| - | - |\n| 1 | 2 |\n\n",
            "---\n\n",
            "Trailing paragraph with ![alt](missing.png) and <https://example.net>.\n",
        );
        assert!(!super::markdown::has_reference_definitions(text));
        let items = parsed_items(text);
        assert!(super::incremental_parse_eligible(text, &items));
        let expected_spans = super::syntax::highlight(text, super::markdown::spans(text));
        let expected_links = super::markdown::links(text);
        let mut cache = super::ItemParseCache::default();
        let (spans, links) = super::parse_document_incrementally(text, &items, false, &mut cache);
        assert_eq!(spans, expected_spans);
        assert_eq!(links, expected_links);
        let (source_spans, source_links) =
            super::parse_document_incrementally(text, &items, true, &mut cache);
        assert!(source_spans.is_empty());
        assert_eq!(source_links, expected_links);
    }

    #[test]
    fn reference_and_footnote_definitions_keep_the_whole_document_parser() {
        for text in [
            "[label]: https://example.com\n\n[label]\n",
            "Text with footnote[^1].\n\n[^1]: Note text.\n",
            "[multi\nline]: /url\n",
            "A literal ]: sequence in prose.\n",
        ] {
            assert!(super::markdown::has_reference_definitions(text), "{text:?}");
        }
        for text in [
            "Paragraph\n\n    indented code\n",
            "  <!-- foo -->\n\n    <!-- foo -->\n",
            "    indented code\n\nparagraph\n\n    more code\n",
        ] {
            let items = parsed_items(text);
            assert!(!super::incremental_parse_eligible(text, &items), "{text:?}");
        }
        for text in [
            "Plain text with [inline](https://example.com): colon after link.\n",
            "https://example.com\n",
            "```\n[label]: https://example.com\n```\n",
        ] {
            if text.contains("]:") {
                continue;
            }
            assert!(
                !super::markdown::has_reference_definitions(text),
                "{text:?}"
            );
        }

        let ctx = egui::Context::default();
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(152);
        tab.text = "Footnote[^1].\n\n[^1]: [ref]: https://example.com\n".to_owned();
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let id = super::edit_id(tab.id);
        let scan = super::document_scan(&ctx, id, &tab);
        let cached = super::document_spans(&ctx, id, &tab, &scan, false);
        assert_eq!(
            cached.spans.as_slice(),
            super::syntax::highlight(&tab.text, super::markdown::spans(&tab.text))
        );
        assert_eq!(cached.links.as_slice(), super::markdown::links(&tab.text));
    }

    #[test]
    fn item_parse_cache_reuses_unchanged_blocks_and_reparses_edits() {
        let text = "alpha **bold**\n\n```rust\nfn main() { let x = 1; }\n```\n\n[link](https://example.com)\n\nomega\n";
        let items = parsed_items(text);
        assert!(super::incremental_parse_eligible(text, &items));
        let mut cache = super::ItemParseCache::default();
        let (spans, links) = super::parse_document_incrementally(text, &items, false, &mut cache);
        assert_eq!(
            spans,
            super::syntax::highlight(text, super::markdown::spans(text))
        );
        assert_eq!(links, super::markdown::links(text));
        let alpha = cached_item(&cache, "alpha");
        let code = cached_item(&cache, "fn main");
        let link = cached_item(&cache, "[link]");
        let omega = cached_item(&cache, "omega");

        let edited = text.replace("omega\n", "omega!\n");
        let items = parsed_items(&edited);
        let (spans, links) =
            super::parse_document_incrementally(&edited, &items, false, &mut cache);
        assert_eq!(
            spans,
            super::syntax::highlight(&edited, super::markdown::spans(&edited))
        );
        assert_eq!(links, super::markdown::links(&edited));
        assert!(std::sync::Arc::ptr_eq(
            &alpha,
            &cached_item(&cache, "alpha")
        ));
        assert!(std::sync::Arc::ptr_eq(
            &code,
            &cached_item(&cache, "fn main")
        ));
        assert!(std::sync::Arc::ptr_eq(
            &link,
            &cached_item(&cache, "[link]")
        ));
        assert!(!std::sync::Arc::ptr_eq(
            &omega,
            &cached_item(&cache, "omega!")
        ));
    }

    #[test]
    fn seeded_item_cache_matches_incremental_parse() {
        let text = "---\ntitle: demo\n---\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nalpha **bold**\n\n```rust\nfn main() { let x = 1; }\n```\n\n[link](https://example.com)\n\nomega\n";
        let items = parsed_items(text);
        assert!(super::incremental_parse_eligible(text, &items));
        let spans = super::parse_spans(text, false);
        let links = super::markdown::links(text);
        let mut cache = super::ItemParseCache::default();
        assert!(super::seed_item_cache(
            text, &items, false, &spans, &links, &mut cache
        ));
        let alpha = cached_item(&cache, "alpha");
        let code = cached_item(&cache, "fn main");
        let (spans_again, links_again) =
            super::parse_document_incrementally(text, &items, false, &mut cache);
        assert_eq!(spans_again, spans);
        assert_eq!(links_again, links);
        assert!(std::sync::Arc::ptr_eq(
            &alpha,
            &cached_item(&cache, "alpha")
        ));
        assert!(std::sync::Arc::ptr_eq(
            &code,
            &cached_item(&cache, "fn main")
        ));

        let edited = text.replace("omega\n", "omega!\n");
        let items = parsed_items(&edited);
        let (spans, links) =
            super::parse_document_incrementally(&edited, &items, false, &mut cache);
        assert_eq!(
            spans,
            super::syntax::highlight(&edited, super::markdown::spans(&edited))
        );
        assert_eq!(links, super::markdown::links(&edited));
        assert!(std::sync::Arc::ptr_eq(
            &code,
            &cached_item(&cache, "fn main")
        ));
    }

    fn gfm_markdown_examples() -> Vec<(usize, String)> {
        let raw = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../markdown/tests/fixtures/gfm-spec-0.29-gfm.json"
        ))
        .expect("GFM fixture");
        let mut examples = Vec::new();
        let mut rest = raw.as_str();
        while let Some(at) = rest.find("\"markdown\": \"") {
            let mut cursor = at + "\"markdown\": \"".len();
            let mut markdown = String::new();
            loop {
                let ch = rest[cursor..]
                    .chars()
                    .next()
                    .expect("unterminated JSON string");
                cursor += ch.len_utf8();
                match ch {
                    '"' => break,
                    '\\' => {
                        let esc = rest[cursor..].chars().next().expect("dangling escape");
                        cursor += esc.len_utf8();
                        match esc {
                            'n' => markdown.push('\n'),
                            'r' => markdown.push('\r'),
                            't' => markdown.push('\t'),
                            'b' => markdown.push('\u{0008}'),
                            'f' => markdown.push('\u{000C}'),
                            '"' => markdown.push('"'),
                            '\\' => markdown.push('\\'),
                            '/' => markdown.push('/'),
                            'u' => {
                                let code = u32::from_str_radix(&rest[cursor..cursor + 4], 16)
                                    .expect("unicode escape");
                                cursor += 4;
                                let code = if (0xD800..=0xDBFF).contains(&code) {
                                    assert_eq!(&rest[cursor..cursor + 2], "\\u");
                                    let low =
                                        u32::from_str_radix(&rest[cursor + 2..cursor + 6], 16)
                                            .expect("low surrogate");
                                    cursor += 6;
                                    0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00)
                                } else {
                                    code
                                };
                                markdown.push(char::from_u32(code).expect("valid scalar"));
                            }
                            other => panic!("unsupported JSON escape {other:?}"),
                        }
                    }
                    other => markdown.push(other),
                }
            }
            rest = &rest[cursor..];
            let number_at = rest.find("\"number\": ").map(|at| at + 10).unwrap_or(0);
            let number_end = rest[number_at..]
                .find(|ch: char| !ch.is_ascii_digit())
                .map_or(rest.len(), |at| number_at + at);
            let number = rest[number_at..number_end].parse().unwrap_or(0);
            examples.push((number, markdown.replace('→', "\t")));
            rest = &rest[number_end..];
        }
        examples
    }

    #[test]
    fn incremental_item_parse_matches_whole_document_on_gfm_corpus() {
        let examples = gfm_markdown_examples();
        assert!(examples.len() >= 672, "GFM examples: {}", examples.len());
        let mut cache = super::ItemParseCache::default();
        let mut checked = 0usize;
        let mut fallback = 0usize;
        let mut failures = Vec::new();
        for (number, text) in &examples {
            let items = parsed_items(text);
            if !super::incremental_parse_eligible(text, &items) {
                fallback += 1;
                continue;
            }
            let expected_spans = super::syntax::highlight(text, super::markdown::spans(text));
            let expected_links = super::markdown::links(text);
            let (spans, links) =
                super::parse_document_incrementally(text, &items, false, &mut cache);
            checked += 1;
            if spans != expected_spans || links != expected_links {
                failures.push(format!(
                    "example {number}: spans_equal={} links_equal={} text={:?}",
                    spans == expected_spans,
                    links == expected_links,
                    text.chars().take(160).collect::<String>()
                ));
            }
        }
        assert_eq!(checked + fallback, examples.len());
        assert!(
            checked >= 560 && fallback >= 90,
            "checked examples: {checked}, fallback: {fallback}"
        );
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn segment_render_cache_tracks_the_tab_revision() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::light();
        let mut images = Images::default();
        let mut tab = crate::tabs::Tab::new(151);
        tab.text = "intro $x$\n\n| a | b |\n| --- | --- |\n| c | d |\n".to_owned();
        let id = edit_id(tab.id);
        let page = Page::default();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.0, vec![]);
        let caches = ctx
            .data(|data| {
                data.get_temp::<super::SegmentRenderCaches>(id.with("segment-render-caches"))
            })
            .expect("segment caches");
        assert_eq!(caches.revision, tab.revision);
        assert!(!caches.formulas.is_empty());
        tab.text.push_str("\nmore\n");
        tab.edited();
        let _ = virtual_run(&ctx, &mut tab, &tokens, &mut images, &page, 0.02, vec![]);
        let caches = ctx
            .data(|data| {
                data.get_temp::<super::SegmentRenderCaches>(id.with("segment-render-caches"))
            })
            .expect("segment caches");
        assert_eq!(caches.revision, tab.revision);
        assert!(!caches.formulas.is_empty());
    }

    #[test]
    #[ignore = "manual release benchmark"]
    fn bench_link_hover_lookup() {
        let block = "Paragraph with ordinary words and **emphasis** across the document.\n\n";
        let label = "a_forty_character_example_link_label_123";
        let target = "https://example.com/some/path";
        let mut text = String::new();
        for _ in 0..2000 {
            text.push_str(block);
        }
        let link_byte = text.len() + 1;
        text.push_str(&format!("[{label}]({target})\n\n"));
        for _ in 0..2000 {
            text.push_str(block);
        }
        let hit = char_index(&text, link_byte + 10);
        let cached_links = super::markdown::links(&text);
        let simulate = || {
            let (link, range) =
                super::hovered_link_span(&text, &cached_links, None, hit).expect("link under hit");
            (range.start, range.end, link.target)
        };
        let _ = std::hint::black_box(simulate());
        let mut samples_us = Vec::with_capacity(7);
        for _ in 0..7 {
            let start = std::time::Instant::now();
            let _ = std::hint::black_box(simulate());
            samples_us.push(start.elapsed().as_micros());
        }
        samples_us.sort_unstable();
        println!(
            "link_hover_lookup (bytes={}, label_chars={}): median={} us [min={}, max={}]",
            text.len(),
            label.len(),
            samples_us[3],
            samples_us[0],
            samples_us[6]
        );
    }

    /// Plain-text typing and scrolling proxy for the manual release benchmark.
    ///
    /// Runs the real block editor headlessly with the embedded fonts at a
    /// fixed 1000x800 logical viewport. It measures CPU-side frame construction
    /// (parse/scan/cache invalidation/layout and widget rebuild), not GPU
    /// swap or hardware input latency; use the same machine and release
    /// binary for comparisons.
    #[test]
    #[ignore = "manual release benchmark"]
    fn bench_plain_editing_frames() {
        fn plain_text(target: usize) -> String {
            let block = "The quick brown fox jumps over the lazy dog while the editor keeps typing responsive.\n\n";
            let mut text = String::with_capacity(target + block.len());
            while text.len() < target {
                text.push_str(block);
            }
            text
        }

        fn stats(samples: &[std::time::Duration]) -> (f64, f64) {
            let mut ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
            ms.sort_by(f64::total_cmp);
            let median = ms[ms.len() / 2];
            let p95 = ms[((ms.len() as f64 * 0.95).ceil() as usize)
                .saturating_sub(1)
                .min(ms.len() - 1)];
            (median, p95)
        }

        for size in [1_000_000usize, 5_000_000] {
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            let tokens = Tokens::light();
            let mut images = Images::default();
            let mut tab = crate::tabs::Tab::new(900 + size as u64);
            tab.text = plain_text(size);
            let page = Page {
                virtualize: true,
                ..Page::default()
            };
            let open_start = std::time::Instant::now();
            let _ = std::hint::black_box(virtual_run(
                &ctx,
                &mut tab,
                &tokens,
                &mut images,
                &page,
                0.0,
                vec![],
            ));
            let open_ms = open_start.elapsed().as_secs_f64() * 1000.0;
            for frame in 1..=4 {
                let _ = virtual_run(
                    &ctx,
                    &mut tab,
                    &tokens,
                    &mut images,
                    &page,
                    f64::from(frame) * 0.016,
                    vec![],
                );
            }

            let id = edit_id(tab.id);
            table_grid::request_selection(&ctx, id, 0..0, true);
            let _ = virtual_run(
                &ctx,
                &mut tab,
                &tokens,
                &mut images,
                &page,
                0.1,
                vec![egui::Event::PointerMoved(egui::pos2(500.0, 400.0))],
            );
            let before_typing = tab.text.len();
            let mut type_samples = Vec::with_capacity(15);
            for sample in 0..15 {
                let start = std::time::Instant::now();
                let _ = std::hint::black_box(virtual_run(
                    &ctx,
                    &mut tab,
                    &tokens,
                    &mut images,
                    &page,
                    0.2 + f64::from(sample) * 0.016,
                    vec![egui::Event::Text("x".into())],
                ));
                type_samples.push(start.elapsed());
            }
            assert!(
                tab.text.len() > before_typing + 10,
                "typing events must reach the editor"
            );

            let mut scroll_samples = Vec::with_capacity(15);
            for sample in 0..15 {
                let start = std::time::Instant::now();
                let _ = std::hint::black_box(virtual_run(
                    &ctx,
                    &mut tab,
                    &tokens,
                    &mut images,
                    &page,
                    0.5 + f64::from(sample) * 0.016,
                    vec![
                        egui::Event::PointerMoved(egui::pos2(500.0, 400.0)),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: egui::vec2(0.0, -5.0),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                ));
                scroll_samples.push(start.elapsed());
            }
            let (type_median, type_p95) = stats(&type_samples);
            let (scroll_median, scroll_p95) = stats(&scroll_samples);
            println!(
                "plain_edit_frames (bytes={size}, state={}): open={open_ms:.1} ms; \
                 typing median={type_median:.2} ms p95={type_p95:.2} ms (ifps={:.1}); \
                 scroll median={scroll_median:.2} ms p95={scroll_p95:.2} ms (fps={:.1})",
                if super::is_segmented(&ctx, id) {
                    "block"
                } else {
                    "page"
                },
                1000.0 / type_median,
                1000.0 / scroll_median,
            );
        }
    }
}
