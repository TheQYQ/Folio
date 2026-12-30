//! Markdown pagination and text-based PDF export.
//!
//! The exporter deliberately uses only parser events and embedded font bytes;
//! it never launches a browser, fetches remote resources or renders pages to
//! images. Positions are calculated from the top of an A4 page and converted
//! to PDF's bottom-left origin when emitting operations.

use std::collections::HashMap;
use std::path::Path;

use printpdf::{
    Actions, Color, ColorArray, FontId, LinkAnnotation, Mm, Op, PaintMode, ParsedFont, PdfDocument,
    PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt, RawImage, Rect, Rgb, TextItem, XObjectId,
    XObjectTransform,
};
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};

use crate::tex::service::{ExportedFormula, TexExportConfig};

const PAGE_WIDTH: f32 = 595.276;
const PAGE_HEIGHT: f32 = 841.89;
const DEFAULT_MARGIN: f32 = 52.0;
const DEFAULT_BODY_SIZE: f32 = 10.8;
const DEFAULT_BODY_LEADING: f32 = 17.2;
const DEFAULT_FONT_SIZE: f32 = 16.0;
const DEFAULT_LINE_HEIGHT: f32 = 1.75;
const DEFAULT_CONTENT_WIDTH: f32 = 820.0;

const INTER_REGULAR: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Inter-Regular.ttf"
));
const INTER_BOLD: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Inter-Bold.ttf"
));
const NOTO_REGULAR: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/NotoSansSC-Regular.subset.ttf"
));
const NOTO_BOLD: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/NotoSansSC-Bold.subset.ttf"
));
const MONO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/JetBrainsMono-Regular.ttf"
));
const EMOJI: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/NotoEmoji-Regular.ttf"
));

/// Colours, page margins and typography for PDF rendering.
#[derive(Debug, Clone)]
pub struct PdfStyle {
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub quote_bar: Color,
    pub code_bg: Color,
    pub code_text: Color,
    pub table_header_bg: Color,
    pub link: Color,
    /// Body text size in PDF points.
    pub body_size: f32,
    /// Body line leading in PDF points.
    pub body_leading: f32,
    /// Left/right page margin in PDF points.
    pub margin: f32,
}

impl Default for PdfStyle {
    fn default() -> Self {
        Self {
            background: rgb(1.0, 1.0, 1.0),
            text: gray(0.12),
            muted: gray(0.42),
            border: gray(0.78),
            quote_bar: gray(0.72),
            code_bg: gray(0.955),
            code_text: gray(0.16),
            table_header_bg: gray(0.955),
            link: rgb(0.05, 0.32, 0.62),
            body_size: DEFAULT_BODY_SIZE,
            body_leading: DEFAULT_BODY_LEADING,
            margin: DEFAULT_MARGIN,
        }
    }
}

impl PdfStyle {
    /// Builds a default-layout PDF palette from the active editor tokens.
    pub fn from_tokens(tokens: &sodamd_theme::Tokens) -> Self {
        let colors = tokens.colors;
        Self {
            background: token_color(colors.bg),
            text: token_color(colors.text),
            muted: token_color(colors.text_secondary),
            border: token_color(colors.border),
            quote_bar: token_color(colors.border_strong),
            code_bg: token_color(colors.code_bg),
            code_text: token_color(colors.text),
            table_header_bg: token_color(colors.surface_alt),
            link: token_color(colors.accent_text),
            ..Self::default()
        }
    }

    /// Builds a PDF style from the active tokens and editor typography
    /// preferences. Values are relative to the default preferences so the
    /// default export keeps its existing layout.
    pub fn from_settings(
        tokens: &sodamd_theme::Tokens,
        font_size: f32,
        line_height: f32,
        content_width: f32,
    ) -> Self {
        let mut style = Self::from_tokens(tokens);
        let font_scale = (font_size / DEFAULT_FONT_SIZE).clamp(0.5, 2.0);
        style.body_size = DEFAULT_BODY_SIZE * font_scale;
        let leading_ratio = (line_height
            * (DEFAULT_BODY_LEADING / DEFAULT_BODY_SIZE / DEFAULT_LINE_HEIGHT))
            .clamp(1.1, 3.0);
        style.body_leading = style.body_size * leading_ratio;
        style.margin =
            (DEFAULT_MARGIN * (DEFAULT_CONTENT_WIDTH / content_width.max(1.0))).clamp(32.0, 72.0);
        style
    }

    fn scale(&self) -> f32 {
        self.body_size / DEFAULT_BODY_SIZE
    }

    fn leading_scale(&self) -> f32 {
        self.body_leading / DEFAULT_BODY_LEADING
    }

    fn content_width(&self) -> f32 {
        PAGE_WIDTH - self.margin * 2.0
    }

    fn content_bottom(&self) -> f32 {
        PAGE_HEIGHT - self.margin - 8.0
    }
}

/// Non-fatal findings from a PDF export.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfReport {
    /// Image destinations that could not be loaded and fell back to alt text.
    pub missing_images: Vec<String>,
    /// Raw HTML was present and omitted from the PDF.
    pub has_raw_html: bool,
    /// Footnotes were present; the PDF does not render footnote definitions.
    pub has_footnotes: bool,
    /// Warnings reported by the PDF writer itself.
    pub save_warnings: Vec<String>,
    /// Math formulas that could not be rendered with TeX Live and stayed source.
    pub math_fallbacks: usize,
}

impl PdfReport {
    /// Whether the export produced any warning worth surfacing.
    pub fn has_warnings(&self) -> bool {
        !self.missing_images.is_empty()
            || self.has_raw_html
            || self.has_footnotes
            || !self.save_warnings.is_empty()
            || self.math_fallbacks > 0
    }
}

fn token_color(color: sodamd_theme::Rgba8) -> Color {
    rgb(
        f32::from(color.r) / 255.0,
        f32::from(color.g) / 255.0,
        f32::from(color.b) / 255.0,
    )
}

/// Renders Markdown to an A4 PDF with selectable, searchable text.
///
/// `source` is the Markdown file when known. Relative image paths are resolved
/// from its parent; unsaved documents use the PDF destination's directory.
#[cfg(test)]
pub fn write_pdf(
    markdown: &str,
    title: &str,
    destination: &Path,
    source: Option<&Path>,
) -> Result<(), String> {
    write_pdf_with_style(markdown, title, destination, source, &PdfStyle::default()).map(|_| ())
}

/// Renders Markdown to an A4 PDF with the caller's style and returns warnings.
#[cfg(test)]
pub fn write_pdf_with_style(
    markdown: &str,
    title: &str,
    destination: &Path,
    source: Option<&Path>,
    style: &PdfStyle,
) -> Result<PdfReport, String> {
    write_pdf_with_style_and_math(markdown, title, destination, source, style, None)
}

type MathRenderFn<'a> = dyn FnMut(&str, bool) -> Result<ExportedFormula, String> + 'a;

/// Renders Markdown to PDF, optionally typesetting math through TeX Live.
pub fn write_pdf_with_style_and_math(
    markdown: &str,
    title: &str,
    destination: &Path,
    source: Option<&Path>,
    style: &PdfStyle,
    tex: Option<&TexExportConfig>,
) -> Result<PdfReport, String> {
    match tex {
        Some(config) => {
            let rgb = color_rgb(&style.text);
            let mut render = |formula: &str, display: bool| config.formula(formula, display, rgb);
            write_pdf_with_math_renderer(
                markdown,
                title,
                destination,
                source,
                style,
                Some(&mut render),
            )
        }
        None => write_pdf_with_math_renderer(markdown, title, destination, source, style, None),
    }
}

fn write_pdf_with_math_renderer(
    markdown: &str,
    title: &str,
    destination: &Path,
    source: Option<&Path>,
    style: &PdfStyle,
    render: Option<&mut MathRenderFn<'_>>,
) -> Result<PdfReport, String> {
    let mut report = scan_report(markdown);
    let mut document = PdfDocument::new(title);
    let fonts = Fonts::new(&mut document)?;
    let mut options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    if render.is_some() {
        options |= Options::ENABLE_MATH;
    }
    let mut parser = Events::new(Parser::new_ext(markdown, options));
    let mut blocks = parse_blocks(&mut parser, None);
    resolve_math_blocks(&mut blocks, render, &mut document, &mut report);
    let base_dir = source
        .and_then(|path| path.parent())
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| destination.parent().unwrap_or_else(|| Path::new(".")));

    let margin = style.margin;
    let mut layout = Layout {
        document: &mut document,
        fonts: &fonts,
        base_dir,
        style,
        report,
        pages: vec![Vec::new()],
        y: margin,
    };
    layout.draw_blocks(&blocks, margin, style.content_width());
    layout.finish(title);
    let mut report = std::mem::take(&mut layout.report);
    let pages = std::mem::take(&mut layout.pages)
        .into_iter()
        .map(|ops| PdfPage::new(Mm(210.0), Mm(297.0), ops))
        .collect();
    document.with_pages(pages);

    let mut warnings = Vec::new();
    let bytes = document.save(&PdfSaveOptions::default(), &mut warnings);
    report.save_warnings = warnings
        .into_iter()
        .map(|warning| format!("{warning:?}"))
        .collect();
    sodamd_fs::atomic_write(destination, &bytes).map_err(|error| error.to_string())?;
    Ok(report)
}

/// Scans for constructs the PDF renderer cannot faithfully represent.
fn scan_report(markdown: &str) -> PdfReport {
    let mut report = PdfReport::default();
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_FOOTNOTES;
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Html(_) | Event::InlineHtml(_) => report.has_raw_html = true,
            Event::FootnoteReference(_) | Event::Start(Tag::FootnoteDefinition(_)) => {
                report.has_footnotes = true;
            }
            _ => {}
        }
    }
    report
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Regular,
    Bold,
    Mono,
}

struct Face {
    parsed: ParsedFont,
    id: FontId,
}

struct Fonts {
    faces: Vec<Face>,
}

impl Fonts {
    fn new(document: &mut PdfDocument) -> Result<Self, String> {
        let sources = [
            INTER_REGULAR,
            INTER_BOLD,
            MONO,
            NOTO_REGULAR,
            NOTO_BOLD,
            EMOJI,
        ];
        let mut faces = Vec::with_capacity(sources.len());
        for bytes in sources {
            let parsed = ParsedFont::from_bytes(bytes, 0, &mut Vec::new())
                .ok_or_else(|| "embedded PDF font could not be parsed".to_string())?;
            let id = document.add_font(&parsed);
            faces.push(Face { parsed, id });
        }
        Ok(Self { faces })
    }

    fn select(&self, role: Role, character: char) -> usize {
        let primary = match role {
            Role::Regular => 0,
            Role::Bold => 1,
            Role::Mono => 2,
        };
        let fallback = match role {
            Role::Bold => 4,
            _ => 3,
        };
        for index in [primary, fallback, 5, 0] {
            if self.faces[index]
                .parsed
                .lookup_glyph_index(u32::from(character))
                .is_some()
            {
                return index;
            }
        }
        primary
    }

    fn glyph_width(&self, face: usize, character: char, size: f32) -> f32 {
        let parsed = &self.faces[face].parsed;
        let units = f32::from(parsed.font_metrics.units_per_em.max(1));
        let glyph = parsed.lookup_glyph_index(u32::from(character)).unwrap_or(0);
        let advance = parsed
            .get_glyph_width_internal(glyph)
            .map(|width| width as f32)
            .unwrap_or(units * 0.5);
        advance / units * size
    }

    fn text_width(&self, text: &str, role: Role, size: f32) -> f32 {
        text.chars()
            .map(|character| {
                let face = self.select(role, character);
                self.glyph_width(face, character, size)
            })
            .sum()
    }
}

#[derive(Clone, Debug)]
struct Span {
    text: String,
    role: Role,
    link: Option<String>,
}

#[derive(Clone, Debug)]
enum Inline {
    Text(Span),
    Break,
    Image { alt: String, source: String },
    Math { tex: String, display: bool },
    RenderedMath(PdfMath),
}

#[derive(Clone, Debug)]
struct PdfMath {
    id: XObjectId,
    width_em: f32,
    height_em: f32,
    depth_em: f32,
    display: bool,
    pixel_width: f32,
    pixel_height: f32,
}

#[derive(Clone, Debug)]
enum Block {
    Heading {
        level: u8,
        content: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    Code(String),
    Quote(Vec<Block>),
    List {
        ordered: bool,
        start: u64,
        items: Vec<Vec<Block>>,
    },
    Table {
        alignments: Vec<Alignment>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
}

struct Events<'a> {
    parser: Parser<'a>,
    pending: std::collections::VecDeque<Event<'a>>,
}

impl<'a> Iterator for Events<'a> {
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        self.pending.pop_front().or_else(|| self.parser.next())
    }
}

impl<'a> Events<'a> {
    fn new(parser: Parser<'a>) -> Self {
        Self {
            parser,
            pending: std::collections::VecDeque::new(),
        }
    }

    fn peek(&mut self) -> Option<&Event<'a>> {
        if self.pending.is_empty()
            && let Some(event) = self.parser.next()
        {
            self.pending.push_back(event);
        }
        self.pending.front()
    }

    fn push_back(&mut self, event: Event<'a>) {
        self.pending.push_front(event);
    }
}

#[derive(Clone, Copy)]
enum BlockStop {
    Item,
    Quote,
}

fn parse_blocks(parser: &mut Events<'_>, stop: Option<BlockStop>) -> Vec<Block> {
    let mut blocks = Vec::new();
    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::Paragraph) => {
                blocks.push(Block::Paragraph(parse_inlines(
                    parser,
                    InlineStop::Paragraph,
                )));
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let content = parse_inlines(parser, InlineStop::Heading);
                blocks.push(Block::Heading {
                    level: level as u8,
                    content,
                });
            }
            Event::Start(Tag::CodeBlock(_)) => {
                let mut code = String::new();
                for event in parser.by_ref() {
                    match event {
                        Event::End(TagEnd::CodeBlock) => break,
                        Event::Text(text) | Event::Code(text) => code.push_str(&text),
                        Event::SoftBreak | Event::HardBreak => code.push('\n'),
                        _ => {}
                    }
                }
                blocks.push(Block::Code(code));
            }
            Event::Start(Tag::BlockQuote(_)) => {
                blocks.push(Block::Quote(parse_blocks(parser, Some(BlockStop::Quote))));
            }
            Event::Start(Tag::List(start)) => {
                blocks.push(parse_list(parser, start));
            }
            Event::Start(Tag::Table(alignments)) => {
                blocks.push(parse_table(parser, alignments));
            }
            Event::Rule => blocks.push(Block::Rule),
            Event::End(end)
                if stop.is_some_and(|stop| match stop {
                    BlockStop::Item => matches!(end, TagEnd::Item),
                    BlockStop::Quote => matches!(end, TagEnd::BlockQuote(_)),
                }) =>
            {
                return blocks;
            }
            _ => {}
        }
    }
    blocks
}

fn parse_list(parser: &mut Events<'_>, start: Option<u64>) -> Block {
    let mut items = Vec::new();
    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::Item) => {
                let mut item = Vec::new();
                if !matches!(parser.peek(), Some(Event::Start(Tag::Paragraph))) {
                    let (tight, ended) = parse_inlines_until(parser, InlineStop::Item);
                    if !tight.is_empty() {
                        item.push(Block::Paragraph(tight));
                    }
                    if ended {
                        items.push(item);
                        continue;
                    }
                }
                item.extend(parse_blocks(parser, Some(BlockStop::Item)));
                items.push(item);
            }
            Event::End(TagEnd::List(_)) => break,
            _ => {}
        }
    }
    Block::List {
        ordered: start.is_some(),
        start: start.unwrap_or(1),
        items,
    }
}

fn parse_table(parser: &mut Events<'_>, alignments: Vec<Alignment>) -> Block {
    let mut rows = Vec::new();
    let mut row: Option<Vec<Vec<Inline>>> = None;
    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::TableHead | Tag::TableRow) => row = Some(Vec::new()),
            Event::Start(Tag::TableCell) => {
                let cell = parse_inlines(parser, InlineStop::TableCell);
                if let Some(row) = row.as_mut() {
                    row.push(cell);
                }
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                if let Some(row) = row.take() {
                    rows.push(row);
                }
            }
            Event::End(TagEnd::Table) => break,
            _ => {}
        }
    }
    Block::Table { alignments, rows }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineStop {
    Paragraph,
    Heading,
    TableCell,
    Link,
    Emphasis,
    Strong,
    Item,
}

fn parse_inlines(parser: &mut Events<'_>, stop: InlineStop) -> Vec<Inline> {
    parse_inlines_until(parser, stop).0
}

fn parse_inlines_until(parser: &mut Events<'_>, stop: InlineStop) -> (Vec<Inline>, bool) {
    let mut content = Vec::new();
    let mut role = Role::Regular;
    let mut link = None;
    let ended = parse_inlines_inner(parser, stop, &mut content, &mut role, &mut link);
    (content, ended)
}

fn parse_inlines_inner(
    parser: &mut Events<'_>,
    stop: InlineStop,
    output: &mut Vec<Inline>,
    role: &mut Role,
    link: &mut Option<String>,
) -> bool {
    while let Some(event) = parser.next() {
        if stop == InlineStop::Item
            && matches!(
                event,
                Event::Start(
                    Tag::List(_)
                        | Tag::BlockQuote(_)
                        | Tag::CodeBlock(_)
                        | Tag::Table(_)
                        | Tag::Heading { .. }
                )
            )
        {
            parser.push_back(event);
            return false;
        }
        match event {
            Event::End(end) if inline_end_matches(stop, &end) => return true,
            Event::Start(Tag::Strong) => parse_strong(parser, output, role, link),
            Event::Start(Tag::Emphasis) => {
                parse_inlines_inner(parser, InlineStop::Emphasis, output, role, link);
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                parse_link(parser, &dest_url, output, role, link);
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let alt = collect_image_alt(parser);
                output.push(Inline::Image {
                    alt,
                    source: dest_url.to_string(),
                });
            }
            Event::Text(text) => push_text(output, &text, *role, link.clone()),
            Event::Code(code) => push_text(output, &code, Role::Mono, link.clone()),
            Event::InlineMath(tex) => output.push(Inline::Math {
                tex: tex.to_string(),
                display: false,
            }),
            Event::DisplayMath(tex) => output.push(Inline::Math {
                tex: tex.to_string(),
                display: true,
            }),
            Event::SoftBreak => output.push(Inline::Text(Span {
                text: if stop == InlineStop::Item {
                    "\n".to_string()
                } else {
                    " ".to_string()
                },
                role: *role,
                link: link.clone(),
            })),
            Event::HardBreak => output.push(Inline::Break),
            Event::TaskListMarker(checked) => push_task_marker(output, checked, link.clone()),
            Event::Html(html) => push_text(output, &html, *role, link.clone()),
            _ => {}
        }
    }
    false
}

fn parse_strong(
    parser: &mut Events<'_>,
    output: &mut Vec<Inline>,
    role: &mut Role,
    link: &mut Option<String>,
) {
    let previous = *role;
    *role = Role::Bold;
    parse_inlines_inner(parser, InlineStop::Strong, output, role, link);
    *role = previous;
}

fn parse_link(
    parser: &mut Events<'_>,
    dest_url: &str,
    output: &mut Vec<Inline>,
    role: &mut Role,
    link: &mut Option<String>,
) {
    let previous = link.replace(dest_url.to_string());
    parse_inlines_inner(parser, InlineStop::Link, output, role, link);
    *link = previous;
}

fn collect_image_alt(parser: &mut Events<'_>) -> String {
    let mut alt = String::new();
    let mut depth = 1;
    for event in parser.by_ref() {
        match event {
            Event::Start(Tag::Image { .. }) => depth += 1,
            Event::End(TagEnd::Image) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Text(text) | Event::Code(text) => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak => alt.push(' '),
            _ => {}
        }
    }
    alt
}

fn push_task_marker(output: &mut Vec<Inline>, checked: bool, link: Option<String>) {
    push_text(
        output,
        if checked { "[x] " } else { "[ ] " },
        Role::Mono,
        link,
    );
}

fn resolve_math_blocks(
    blocks: &mut [Block],
    mut render: Option<&mut MathRenderFn<'_>>,
    document: &mut PdfDocument,
    report: &mut PdfReport,
) {
    if render.is_none() {
        return;
    }
    let mut cache = HashMap::new();
    for block in blocks {
        resolve_math_block(block, &mut render, document, report, &mut cache);
    }
}

fn resolve_math_block(
    block: &mut Block,
    render: &mut Option<&mut MathRenderFn<'_>>,
    document: &mut PdfDocument,
    report: &mut PdfReport,
    cache: &mut HashMap<String, Option<PdfMath>>,
) {
    match block {
        Block::Heading { content, .. } | Block::Paragraph(content) => {
            resolve_math_inlines(content, render, document, report, cache);
        }
        Block::Quote(children) => {
            for child in children {
                resolve_math_block(child, render, document, report, cache);
            }
        }
        Block::List { items, .. } => {
            for item in items {
                for child in item {
                    resolve_math_block(child, render, document, report, cache);
                }
            }
        }
        Block::Table { rows, .. } => {
            for row in rows {
                for cell in row {
                    resolve_math_inlines(cell, render, document, report, cache);
                }
            }
        }
        Block::Code(_) | Block::Rule => {}
    }
}

fn resolve_math_inlines(
    inlines: &mut [Inline],
    render: &mut Option<&mut MathRenderFn<'_>>,
    document: &mut PdfDocument,
    report: &mut PdfReport,
    cache: &mut HashMap<String, Option<PdfMath>>,
) {
    let Some(render) = render.as_deref_mut() else {
        return;
    };
    for inline in inlines.iter_mut() {
        let (source, display) = match inline {
            Inline::Math { tex, display } => (tex.clone(), *display),
            _ => continue,
        };
        let key = format!("{display}\u{1f}{source}");
        let resolved = if let Some(cached) = cache.get(&key) {
            cached.clone()
        } else {
            let rendered = render(&source, display).ok().and_then(|exported| {
                let raw = RawImage::decode_from_bytes(&exported.png, &mut Vec::new()).ok()?;
                let pixel_width = raw.width as f32;
                let pixel_height = raw.height as f32;
                let id = document.add_image(&raw);
                Some(PdfMath {
                    id,
                    width_em: exported.metrics.width_em,
                    height_em: exported.metrics.height_em,
                    depth_em: exported.metrics.depth_em,
                    display,
                    pixel_width,
                    pixel_height,
                })
            });
            cache.insert(key, rendered.clone());
            rendered
        };
        match resolved {
            Some(math) => *inline = Inline::RenderedMath(math),
            None => {
                report.math_fallbacks += 1;
                let literal = if display {
                    format!("$${source}$$")
                } else {
                    format!("${source}$")
                };
                *inline = Inline::Text(Span {
                    text: literal,
                    role: Role::Regular,
                    link: None,
                });
            }
        }
    }
}

fn color_rgb(color: &Color) -> [u8; 3] {
    match color {
        Color::Rgb(rgb) => [color_byte(rgb.r), color_byte(rgb.g), color_byte(rgb.b)],
        _ => [0, 0, 0],
    }
}

fn color_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn inline_end_matches(stop: InlineStop, end: &TagEnd) -> bool {
    match stop {
        InlineStop::Paragraph => matches!(end, TagEnd::Paragraph),
        InlineStop::Heading => matches!(end, TagEnd::Heading(_)),
        InlineStop::TableCell => matches!(end, TagEnd::TableCell),
        InlineStop::Link => matches!(end, TagEnd::Link),
        InlineStop::Emphasis => matches!(end, TagEnd::Emphasis),
        InlineStop::Strong => matches!(end, TagEnd::Strong),
        InlineStop::Item => matches!(end, TagEnd::Item),
    }
}

fn push_text(output: &mut Vec<Inline>, text: &str, role: Role, link: Option<String>) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text(previous)) = output.last_mut()
        && previous.role == role
        && previous.link == link
    {
        previous.text.push_str(text);
        return;
    }
    output.push(Inline::Text(Span {
        text: text.to_string(),
        role,
        link,
    }));
}

#[derive(Clone, Debug)]
struct Run {
    text: String,
    role: Role,
    link: Option<String>,
    math: Option<PdfMath>,
}

impl Run {
    fn style_key(&self) -> (Role, Option<&str>) {
        (self.role, self.link.as_deref())
    }

    fn is_whitespace(&self) -> bool {
        self.math.is_none() && self.text.chars().all(char::is_whitespace)
    }
}

type Line = Vec<Run>;

struct Layout<'a> {
    document: &'a mut PdfDocument,
    fonts: &'a Fonts,
    base_dir: &'a Path,
    style: &'a PdfStyle,
    report: PdfReport,
    pages: Vec<Vec<Op>>,
    y: f32,
}

impl Layout<'_> {
    fn sx(&self, value: f32) -> f32 {
        value * self.style.scale()
    }

    fn ly(&self, value: f32) -> f32 {
        value * self.style.leading_scale()
    }

    /// `(ascent from the line top to the baseline, required height for math)`.
    fn line_metrics(&self, line: &Line, size: f32) -> (f32, f32) {
        let mut ascent = size;
        let mut descent = 0.0_f32;
        let mut has_math = false;
        for run in line {
            if let Some(math) = &run.math {
                has_math = true;
                ascent = ascent.max((math.height_em - math.depth_em).max(0.0) * size);
                descent = descent.max(math.depth_em.max(0.0) * size);
            }
        }
        let required = if has_math {
            ascent + descent + size * 0.15
        } else {
            0.0
        };
        (ascent, required)
    }

    fn line_height(&self, line: &Line, size: f32, leading: f32) -> f32 {
        let (_, required) = self.line_metrics(line, size);
        leading.max(required)
    }

    fn finish(&mut self, title: &str) {
        let title_size = 8.5 * self.style.scale().clamp(0.8, 1.5);
        let footer_y = PAGE_HEIGHT - (self.style.margin * 0.654).max(20.0);
        let running_title = title;
        for ops in &mut self.pages {
            let mut background = Vec::new();
            push_fill_rect(
                &mut background,
                0.0,
                0.0,
                PAGE_WIDTH,
                PAGE_HEIGHT,
                self.style.background.clone(),
            );
            ops.splice(0..0, background);
        }
        for (index, ops) in self.pages.iter_mut().enumerate() {
            if index > 0 {
                append_text(
                    ops,
                    self.fonts,
                    self.style.margin,
                    footer_y,
                    title_size,
                    &[Run {
                        text: running_title.to_string(),
                        role: Role::Regular,
                        link: None,
                        math: None,
                    }],
                    self.style.muted.clone(),
                    &self.style.link,
                );
            }
            let page_number = (index + 1).to_string();
            let width = self
                .fonts
                .text_width(&page_number, Role::Regular, title_size);
            let x = (PAGE_WIDTH - width) / 2.0;
            append_text(
                ops,
                self.fonts,
                x,
                footer_y,
                title_size,
                &[Run {
                    text: page_number,
                    role: Role::Regular,
                    link: None,
                    math: None,
                }],
                self.style.muted.clone(),
                &self.style.link,
            );
        }
    }

    fn new_page(&mut self) {
        self.pages.push(Vec::new());
        self.y = self.style.margin;
    }

    fn ensure(&mut self, height: f32) {
        if self.y + height > self.style.content_bottom() && self.y > self.style.margin + 0.5 {
            self.new_page();
        }
    }

    fn ops(&mut self) -> &mut Vec<Op> {
        let page = self.pages.len() - 1;
        &mut self.pages[page]
    }

    fn draw_blocks(&mut self, blocks: &[Block], left: f32, width: f32) {
        for block in blocks {
            match block {
                Block::Heading { level, content } => {
                    let size = self.sx(heading_size(*level));
                    let before = if self.y <= self.style.margin + 1.0 {
                        0.0
                    } else {
                        match level {
                            1 => self.ly(14.0),
                            2 => self.ly(12.0),
                            _ => self.ly(9.0),
                        }
                    };
                    self.y += before;
                    let lines = self.wrap_inlines(content, width, size);
                    let line_height = size * 1.35;
                    self.ensure(line_height * lines.len() as f32 + self.ly(8.0));
                    for line in &lines {
                        self.draw_line(line, left, size, line_height, self.style.text.clone());
                    }
                    self.y += self.ly(7.0);
                }
                Block::Paragraph(content) => {
                    self.draw_paragraph(
                        content,
                        left,
                        width,
                        self.style.body_size,
                        self.style.body_leading,
                        self.ly(7.0),
                    );
                }
                Block::Code(code) => self.draw_code(code, left, width),
                Block::Quote(children) => {
                    let start = self.y;
                    let indent = self.sx(16.0);
                    self.draw_blocks(children, left + indent, width - indent);
                    let end = self.y - self.ly(4.0);
                    if end > start {
                        let bar = self.style.quote_bar.clone();
                        let bar_x = left + self.sx(3.0);
                        let bar_width = self.sx(2.0);
                        push_fill_rect(self.ops(), bar_x, start, bar_width, end - start, bar);
                    }
                    self.y += self.ly(4.0);
                }
                Block::List {
                    ordered,
                    start,
                    items,
                } => {
                    for (index, item) in items.iter().enumerate() {
                        let marker = if *ordered {
                            format!("{}.", start.saturating_add(index as u64))
                        } else {
                            "•".to_string()
                        };
                        let marker_size = self.sx(10.5);
                        self.ensure(self.ly(18.0));
                        let marker_width =
                            self.fonts.text_width(&marker, Role::Regular, marker_size);
                        let marker_line = vec![Run {
                            text: marker,
                            role: Role::Regular,
                            link: None,
                            math: None,
                        }];
                        let marker_top = self.y;
                        let marker_room = self.sx(14.0);
                        self.draw_text_at(
                            &marker_line,
                            left + marker_room - marker_width.min(marker_room),
                            marker_top,
                            marker_size,
                            self.style.muted.clone(),
                        );
                        let indent = self.sx(18.0);
                        self.draw_blocks(item, left + indent, width - indent);
                        self.y += self.ly(2.0);
                    }
                    self.y += self.ly(5.0);
                }
                Block::Table { alignments, rows } => {
                    self.draw_table(alignments, rows, left, width);
                }
                Block::Rule => {
                    self.ensure(self.ly(18.0));
                    self.y += self.ly(7.0);
                    let top = self.y;
                    let rule = self.style.border.clone();
                    let thickness = self.sx(0.7);
                    push_fill_rect(self.ops(), left, top, width, thickness, rule);
                    self.y += self.ly(11.0);
                }
            }
        }
    }

    fn draw_paragraph(
        &mut self,
        content: &[Inline],
        left: f32,
        width: f32,
        size: f32,
        line_height: f32,
        after: f32,
    ) {
        if let Some((_, source)) = single_image(content)
            && let Some(raw) = self.load_image(source)
        {
            let natural_width = raw.width.max(1) as f32;
            let natural_height = raw.height.max(1) as f32;
            let max_height = self.sx(340.0);
            let scale = (width / natural_width)
                .min(max_height / natural_height)
                .min(1.0);
            let image_height = natural_height * scale;
            self.ensure(image_height + self.ly(10.0));
            let top = self.y;
            let id = self.document.add_image(&raw);
            self.ops().push(Op::UseXobject {
                id,
                transform: XObjectTransform {
                    translate_x: Some(Pt(left)),
                    translate_y: Some(Pt(PAGE_HEIGHT - top - image_height)),
                    scale_x: Some(scale),
                    scale_y: Some(scale),
                    dpi: Some(72.0),
                    ..Default::default()
                },
            });
            self.y += image_height + self.ly(9.0);
            return;
        }

        if let Some(math) = single_display_math(content) {
            self.draw_display_math(math, left, width, size);
            self.y += after;
            return;
        }

        let fallback;
        let content = if single_image(content).is_some() {
            fallback = vec![Inline::Text(Span {
                text: inline_text(content),
                role: Role::Regular,
                link: None,
            })];
            &fallback
        } else {
            content
        };

        let lines = self.wrap_inlines(content, width, size);
        for line in &lines {
            let height = self.line_height(line, size, line_height);
            self.ensure(height);
            self.draw_line(line, left, size, line_height, self.style.text.clone());
        }
        self.y += after;
    }

    fn draw_display_math(&mut self, math: &PdfMath, left: f32, width: f32, size: f32) {
        let natural_width = math.width_em * size;
        let natural_height = math.height_em * size;
        let scale = if natural_width > width && natural_width > 0.0 {
            width / natural_width
        } else {
            1.0
        };
        let draw_width = natural_width * scale;
        let draw_height = natural_height * scale;
        self.ensure(draw_height + self.ly(6.0));
        let top = self.y;
        let x = left + (width - draw_width).max(0.0) / 2.0;
        self.ops().push(Op::UseXobject {
            id: math.id.clone(),
            transform: XObjectTransform {
                translate_x: Some(Pt(x)),
                translate_y: Some(Pt(PAGE_HEIGHT - top - draw_height)),
                scale_x: Some(draw_width / math.pixel_width.max(1.0)),
                scale_y: Some(draw_height / math.pixel_height.max(1.0)),
                dpi: Some(72.0),
                ..Default::default()
            },
        });
        self.y += draw_height + self.ly(6.0);
    }

    fn load_image(&mut self, source: &str) -> Option<RawImage> {
        if let Some(image) = self.load_image_inner(source) {
            return Some(image);
        }
        if !self.report.missing_images.iter().any(|seen| seen == source) {
            self.report.missing_images.push(source.to_string());
        }
        None
    }

    fn load_image_inner(&self, source: &str) -> Option<RawImage> {
        const MAX_PDF_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
        const MAX_PDF_IMAGE_DIM: u32 = 16_384;
        const MAX_PDF_IMAGE_PIXELS: u64 = 33_554_432;

        let lower = source.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("data:")
            || source.starts_with("//")
            || source.starts_with(r"\\")
            || lower.starts_with(r"\\?\unc\")
        {
            return None;
        }
        let local_source = if lower.starts_with("file://") {
            let rest = &source["file://".len()..];
            if !rest.starts_with('/') {
                // Reject `file://host/share` URIs that trigger network requests.
                return None;
            }
            #[cfg(windows)]
            {
                let trimmed = rest.strip_prefix('/').unwrap_or(rest);
                if trimmed.as_bytes().get(1) == Some(&b':') {
                    trimmed
                } else {
                    rest
                }
            }
            #[cfg(not(windows))]
            {
                rest
            }
        } else if lower.starts_with("file:") {
            return None;
        } else {
            source
        };
        let path = Path::new(local_source);
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.base_dir.join(path)
        };
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if meta.file_type().is_symlink()
            || !meta.file_type().is_file()
            || meta.len() > MAX_PDF_IMAGE_BYTES
        {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        if w > MAX_PDF_IMAGE_DIM
            || h > MAX_PDF_IMAGE_DIM
            || (w as u64) * (h as u64) > MAX_PDF_IMAGE_PIXELS
        {
            return None;
        }
        RawImage::decode_from_bytes(&bytes, &mut Vec::new()).ok()
    }

    fn draw_code(&mut self, code: &str, left: f32, width: f32) {
        let size = self.sx(9.0);
        let leading = self.ly(13.5);
        self.y += self.ly(4.0);
        for source_line in code.split('\n') {
            let line = vec![Run {
                text: if source_line.is_empty() {
                    " ".to_string()
                } else {
                    source_line.trim_end_matches('\r').to_string()
                },
                role: Role::Mono,
                link: None,
                math: None,
            }];
            let wrapped = self.wrap_line(&line, width - self.sx(20.0), size);
            for visual_line in wrapped {
                self.ensure(leading + 2.0);
                let top = self.y;
                let background = self.style.code_bg.clone();
                push_fill_rect(self.ops(), left, top, width, leading + 2.0, background);
                self.draw_text_at(
                    &visual_line,
                    left + self.sx(10.0),
                    top,
                    size,
                    self.style.code_text.clone(),
                );
                self.y += leading + 2.0;
            }
        }
        self.y += self.ly(8.0);
    }

    fn draw_table(
        &mut self,
        alignments: &[Alignment],
        rows: &[Vec<Vec<Inline>>],
        left: f32,
        width: f32,
    ) {
        if rows.is_empty() {
            return;
        }
        let columns = rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(alignments.len());
        if columns == 0 {
            return;
        }
        let sizes = self.table_column_widths(rows, columns, width);
        let mut drawn_header = false;
        for (row_index, row) in rows.iter().enumerate() {
            let is_header = row_index == 0;
            let cell_lines = self.table_cell_lines(row, columns, &sizes, is_header);
            let height = self.table_row_height(&cell_lines);
            if self.y + height > self.style.content_bottom() && self.y > self.style.margin + 1.0 {
                self.new_page();
                if drawn_header && !is_header {
                    let header_lines = self.table_cell_lines(&rows[0], columns, &sizes, true);
                    let header_height = self.table_row_height(&header_lines);
                    self.draw_table_row(
                        &header_lines,
                        alignments,
                        &sizes,
                        left,
                        self.style.margin,
                        header_height,
                        true,
                    );
                    self.y += header_height;
                }
            }
            let top = self.y;
            self.draw_table_row(
                &cell_lines,
                alignments,
                &sizes,
                left,
                top,
                height,
                is_header,
            );
            self.y += height;
            if is_header {
                drawn_header = true;
            }
        }
        self.y += self.ly(10.0);
    }

    fn table_row_height(&self, lines: &[Vec<Line>]) -> f32 {
        let size = self.sx(9.3);
        let leading = self.ly(13.4);
        let tallest = lines
            .iter()
            .map(|lines| {
                lines
                    .iter()
                    .map(|line| self.line_height(line, size, leading))
                    .sum::<f32>()
            })
            .fold(0.0_f32, f32::max);
        self.ly(10.0) + if tallest > 0.0 { tallest } else { leading }
    }

    fn table_column_widths(
        &self,
        rows: &[Vec<Vec<Inline>>],
        columns: usize,
        width: f32,
    ) -> Vec<f32> {
        let size = self.sx(9.3);
        let mut weights = vec![42.0_f32; columns];
        for row in rows {
            for (column, cell) in row.iter().enumerate() {
                let text = inline_text(cell);
                let widest = text
                    .split_whitespace()
                    .map(|word| self.fonts.text_width(word, Role::Regular, size))
                    .fold(0.0_f32, f32::max);
                weights[column] = weights[column].max((widest + self.sx(14.0)).min(self.sx(190.0)));
            }
        }
        let total: f32 = weights.iter().sum();
        weights
            .iter()
            .map(|weight| width * weight / total)
            .collect()
    }

    fn table_cell_lines(
        &self,
        row: &[Vec<Inline>],
        columns: usize,
        widths: &[f32],
        header: bool,
    ) -> Vec<Vec<Line>> {
        let size = self.sx(9.3);
        (0..columns)
            .map(|column| {
                let cell = row.get(column).map(Vec::as_slice).unwrap_or(&[]);
                let role = if header { Role::Bold } else { Role::Regular };
                let mut lines =
                    self.wrap_inlines_with_role(cell, widths[column] - self.sx(12.0), size, role);
                if header {
                    for line in &mut lines {
                        for run in line {
                            if run.role != Role::Mono {
                                run.role = Role::Bold;
                            }
                        }
                    }
                }
                lines
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_table_row(
        &mut self,
        cells: &[Vec<Line>],
        alignments: &[Alignment],
        widths: &[f32],
        left: f32,
        top: f32,
        height: f32,
        header: bool,
    ) {
        if header {
            let header_background = self.style.table_header_bg.clone();
            push_fill_rect(
                self.ops(),
                left,
                top,
                widths.iter().sum(),
                height,
                header_background,
            );
        }
        let mut x = left;
        let size = self.sx(9.3);
        let cell_pad = self.sx(6.0);
        for (column, lines) in cells.iter().enumerate() {
            let cell_width = widths[column];
            let border = self.style.border.clone();
            push_stroke_rect(self.ops(), x, top, cell_width, height, border);
            let leading = self.ly(13.4);
            let mut line_top = top + self.ly(5.0);
            for line in lines {
                let line_width = line_width(line, self.fonts, size);
                let alignment = alignments.get(column).unwrap_or(&Alignment::None);
                let text_x = match alignment {
                    Alignment::Center => {
                        x + cell_pad + (cell_width - cell_pad * 2.0 - line_width) / 2.0
                    }
                    Alignment::Right => x + cell_width - cell_pad - line_width,
                    _ => x + cell_pad,
                };
                self.draw_text_at(line, text_x, line_top, size, self.style.text.clone());
                line_top += self.line_height(line, size, leading);
            }
            x += cell_width;
        }
    }

    fn wrap_inlines(&self, content: &[Inline], width: f32, size: f32) -> Vec<Line> {
        wrap_inlines_with_role(self.fonts, content, width, size, Role::Regular)
    }

    fn wrap_inlines_with_role(
        &self,
        content: &[Inline],
        width: f32,
        size: f32,
        default_role: Role,
    ) -> Vec<Line> {
        wrap_inlines_with_role(self.fonts, content, width, size, default_role)
    }

    fn wrap_line(&self, line: &Line, width: f32, size: f32) -> Vec<Line> {
        let text = line.iter().map(|run| run.text.as_str()).collect::<String>();
        wrap_inlines_with_role(
            self.fonts,
            &[Inline::Text(Span {
                text,
                role: Role::Mono,
                link: None,
            })],
            width,
            size,
            Role::Mono,
        )
    }

    fn draw_line(&mut self, line: &Line, left: f32, size: f32, leading: f32, color: Color) {
        let height = self.line_height(line, size, leading);
        self.draw_text_at(line, left, self.y, size, color);
        self.y += height;
    }

    fn draw_text_at(&mut self, line: &Line, left: f32, top: f32, size: f32, color: Color) {
        let (baseline_offset, _) = self.line_metrics(line, size);
        let fonts = self.fonts;
        let link_color = self.style.link.clone();
        let baseline = PAGE_HEIGHT - top - baseline_offset;
        let mut cursor_x = left;
        for run in line {
            if let Some(math) = &run.math {
                let width = math.width_em * size;
                let height = math.height_em * size;
                let ascent = (math.height_em - math.depth_em).max(0.0) * size;
                let image_top = top + baseline_offset - ascent;
                let scale_x = width / math.pixel_width.max(1.0);
                let scale_y = height / math.pixel_height.max(1.0);
                self.ops().push(Op::UseXobject {
                    id: math.id.clone(),
                    transform: XObjectTransform {
                        translate_x: Some(Pt(cursor_x)),
                        translate_y: Some(Pt(PAGE_HEIGHT - image_top - height)),
                        scale_x: Some(scale_x),
                        scale_y: Some(scale_y),
                        dpi: Some(72.0),
                        ..Default::default()
                    },
                });
                cursor_x += width;
            } else {
                let width = fonts.text_width(&run.text, run.role, size);
                let ops = self.ops();
                append_text(
                    ops,
                    fonts,
                    cursor_x,
                    baseline,
                    size,
                    std::slice::from_ref(run),
                    color.clone(),
                    &link_color,
                );
                cursor_x += width;
            }
        }
    }
}

fn wrap_inlines_with_role(
    fonts: &Fonts,
    content: &[Inline],
    width: f32,
    size: f32,
    default_role: Role,
) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut current = Line::new();
    let mut current_width = 0.0;

    for inline in content {
        match inline {
            Inline::Break => finish_line(&mut lines, &mut current, &mut current_width, fonts, size),
            Inline::Image { alt, .. } => push_wrapped_text(
                fonts,
                &mut lines,
                &mut current,
                &mut current_width,
                alt,
                default_role,
                None,
                width,
                size,
            ),
            Inline::Text(span) => push_wrapped_text(
                fonts,
                &mut lines,
                &mut current,
                &mut current_width,
                &span.text,
                span.role,
                span.link.clone(),
                width,
                size,
            ),
            Inline::RenderedMath(math) => {
                let math_width = math.width_em * size;
                if current_width + math_width > width && !current.is_empty() {
                    finish_line(&mut lines, &mut current, &mut current_width, fonts, size);
                }
                current.push(Run {
                    text: String::new(),
                    role: default_role,
                    link: None,
                    math: Some(math.clone()),
                });
                current_width += math_width;
            }
            Inline::Math { tex, display } => {
                let literal = if *display {
                    format!("$${tex}$$")
                } else {
                    format!("${tex}$")
                };
                push_wrapped_text(
                    fonts,
                    &mut lines,
                    &mut current,
                    &mut current_width,
                    &literal,
                    default_role,
                    None,
                    width,
                    size,
                );
            }
        }
    }
    finish_line(&mut lines, &mut current, &mut current_width, fonts, size);
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    lines
}

#[allow(clippy::too_many_arguments)]
fn push_wrapped_text(
    fonts: &Fonts,
    lines: &mut Vec<Line>,
    current: &mut Line,
    current_width: &mut f32,
    text: &str,
    role: Role,
    link: Option<String>,
    width: f32,
    size: f32,
) {
    for token in line_tokens(text) {
        if token == "\n" {
            finish_line(lines, current, current_width, fonts, size);
            continue;
        }
        let mut run = Run {
            text: token.to_string(),
            role,
            link: link.clone(),
            math: None,
        };
        let token_width = fonts.text_width(token, role, size);
        let leading_space = token.chars().next().is_some_and(char::is_whitespace);
        if leading_space && current.is_empty() {
            continue;
        }
        if *current_width + token_width <= width || current.is_empty() {
            if token_width > width && !token.chars().all(char::is_whitespace) {
                for character in token.chars() {
                    let character = character.to_string();
                    let character_width = fonts.text_width(&character, role, size);
                    if *current_width + character_width > width && !current.is_empty() {
                        finish_line(lines, current, current_width, fonts, size);
                    }
                    push_run(
                        current,
                        &mut Run {
                            text: character,
                            role,
                            link: link.clone(),
                            math: None,
                        },
                    );
                    *current_width += character_width;
                }
            } else {
                push_run(current, &mut run);
                *current_width += token_width;
            }
        } else {
            while current
                .last()
                .is_some_and(|run| run.text.chars().all(char::is_whitespace))
            {
                if let Some(run) = current.pop() {
                    *current_width -= fonts.text_width(&run.text, role, size);
                }
            }
            finish_line(lines, current, current_width, fonts, size);
            if !leading_space {
                push_run(current, &mut run);
                *current_width += token_width;
            }
        }
    }
}

fn heading_size(level: u8) -> f32 {
    match level {
        1 => 23.0,
        2 => 18.5,
        3 => 15.5,
        4 => 13.2,
        5 => 11.8,
        _ => 11.0,
    }
}

fn single_image(content: &[Inline]) -> Option<(&str, &str)> {
    let mut found = None;
    for inline in content {
        match inline {
            Inline::Image { alt, source } if found.is_none() => {
                found = Some((alt.as_str(), source.as_str()))
            }
            Inline::Text(span) if span.text.trim().is_empty() => {}
            _ => return None,
        }
    }
    found
}

fn single_display_math(content: &[Inline]) -> Option<&PdfMath> {
    let mut found = None;
    for inline in content {
        match inline {
            Inline::RenderedMath(math) if math.display && found.is_none() => found = Some(math),
            Inline::Text(span) if span.text.trim().is_empty() => {}
            _ => return None,
        }
    }
    found
}

fn inline_text(content: &[Inline]) -> String {
    let mut output = String::new();
    for inline in content {
        match inline {
            Inline::Text(span) => output.push_str(&span.text),
            Inline::Break => output.push(' '),
            Inline::Image { alt, .. } => output.push_str(alt),
            Inline::Math { tex, .. } => output.push_str(tex),
            Inline::RenderedMath(_) => output.push(' '),
        }
    }
    output
}

fn run_width(run: &Run, fonts: &Fonts, size: f32) -> f32 {
    match &run.math {
        Some(math) => math.width_em * size,
        None => fonts.text_width(&run.text, run.role, size),
    }
}

fn line_width(line: &Line, fonts: &Fonts, size: f32) -> f32 {
    line.iter().map(|run| run_width(run, fonts, size)).sum()
}

fn finish_line(
    lines: &mut Vec<Line>,
    current: &mut Line,
    width: &mut f32,
    fonts: &Fonts,
    size: f32,
) {
    while current.last().is_some_and(Run::is_whitespace) {
        if let Some(run) = current.pop() {
            *width -= run_width(&run, fonts, size);
        }
    }
    if !current.is_empty() {
        lines.push(std::mem::take(current));
    }
    *width = 0.0;
}

fn push_run(line: &mut Line, run: &mut Run) {
    if let Some(previous) = line.last_mut()
        && previous.math.is_none()
        && run.math.is_none()
        && previous.style_key() == run.style_key()
    {
        previous.text.push_str(&run.text);
        return;
    }
    line.push(run.clone());
}

fn line_tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = None;
    let mut ascii_word = false;
    for (index, character) in text.char_indices() {
        let whitespace = character.is_whitespace();
        let group = character.is_ascii_alphanumeric() || (!character.is_ascii() && !whitespace);
        if let Some(begin) = start {
            if whitespace || group != ascii_word || (!group && !whitespace) {
                tokens.push(&text[begin..index]);
                start = Some(index);
                ascii_word = group;
            }
        } else {
            start = Some(index);
            ascii_word = group;
        }
        if whitespace {
            tokens.push(&text[index..index + character.len_utf8()]);
            start = None;
        }
    }
    if let Some(start) = start {
        tokens.push(&text[start..]);
    }
    tokens
}

// The renderer passes position, size, line and both colours explicitly; a
// wrapper struct would only add indirection at every call site.
#[allow(clippy::too_many_arguments)]
fn append_text(
    ops: &mut Vec<Op>,
    fonts: &Fonts,
    x: f32,
    baseline: f32,
    size: f32,
    line: &[Run],
    color: Color,
    link_color: &Color,
) {
    let mut cursor_x = x;
    for run in line {
        if run.math.is_some() {
            continue;
        }
        let mut segments: Vec<(usize, String)> = Vec::new();
        for character in run.text.chars() {
            let face = fonts.select(run.role, character);
            if segments
                .last()
                .is_some_and(|(previous, text)| *previous == face && !text.ends_with('\n'))
            {
                segments
                    .last_mut()
                    .expect("segment checked")
                    .1
                    .push(character);
            } else {
                segments.push((face, character.to_string()));
            }
        }
        for (face, text) in segments {
            let font = PdfFontHandle::External(fonts.faces[face].id.clone());
            let width = fonts.text_width(&text, run.role, size);
            ops.push(Op::SaveGraphicsState);
            ops.push(Op::StartTextSection);
            ops.push(Op::SetFont {
                font,
                size: Pt(size),
            });
            ops.push(Op::SetFillColor {
                col: if run.link.is_some() {
                    link_color.clone()
                } else {
                    color.clone()
                },
            });
            ops.push(Op::SetTextCursor {
                pos: Point {
                    x: Pt(cursor_x),
                    y: Pt(baseline),
                },
            });
            ops.push(Op::ShowText {
                items: vec![TextItem::Text(text)],
            });
            ops.push(Op::EndTextSection);
            ops.push(Op::RestoreGraphicsState);
            if let Some(url) = &run.link
                && is_safe_pdf_uri(url)
            {
                let top = PAGE_HEIGHT - baseline - size * 0.85;
                let height = size * 1.3;
                ops.push(Op::LinkAnnotation {
                    link: LinkAnnotation::new(
                        Rect::from_xywh(
                            Pt(cursor_x),
                            Pt(PAGE_HEIGHT - top - height),
                            Pt(width.max(2.0)),
                            Pt(height),
                        ),
                        Actions::uri(url.clone()),
                        None,
                        Some(link_array(link_color)),
                        None,
                    ),
                });
            }
            cursor_x += width;
        }
    }
}

fn is_safe_pdf_uri(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

fn link_array(color: &Color) -> ColorArray {
    match color {
        Color::Rgb(rgb) => ColorArray::Rgb([rgb.r, rgb.g, rgb.b]),
        _ => ColorArray::Rgb([0.05, 0.32, 0.62]),
    }
}

fn rgb(r: f32, g: f32, b: f32) -> Color {
    Color::Rgb(Rgb {
        r,
        g,
        b,
        icc_profile: None,
    })
}

fn gray(value: f32) -> Color {
    rgb(value, value, value)
}

fn push_fill_rect(ops: &mut Vec<Op>, left: f32, top: f32, width: f32, height: f32, color: Color) {
    ops.push(Op::SetFillColor { col: color });
    ops.push(Op::DrawRectangle {
        rectangle: Rect {
            x: Pt(left),
            y: Pt(PAGE_HEIGHT - top - height),
            width: Pt(width),
            height: Pt(height),
            mode: Some(PaintMode::Fill),
            winding_order: None,
        },
    });
}

fn push_stroke_rect(ops: &mut Vec<Op>, left: f32, top: f32, width: f32, height: f32, color: Color) {
    ops.push(Op::SetOutlineColor { col: color });
    ops.push(Op::SetOutlineThickness { pt: Pt(0.55) });
    ops.push(Op::DrawRectangle {
        rectangle: Rect {
            x: Pt(left),
            y: Pt(PAGE_HEIGHT - top - height),
            width: Pt(width),
            height: Pt(height),
            mode: Some(PaintMode::Stroke),
            winding_order: None,
        },
    });
}

#[cfg(test)]
mod tests {
    use super::{
        PdfDocument, PdfStyle, Role, write_pdf, write_pdf_with_math_renderer, write_pdf_with_style,
    };
    use crate::tex::formula::FormulaMetrics;
    use crate::tex::service::ExportedFormula;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};

    fn destination(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("sodamd-pdf-{name}-{}.pdf", std::process::id()))
    }

    fn export(markdown: &str, path: &Path) {
        write_pdf(markdown, "测试 PDF", path, None).expect("PDF written");
    }

    fn read_pdf(path: &Path) -> printpdf::PdfDocument {
        let bytes = std::fs::read(path).expect("PDF read back");
        assert!(bytes.starts_with(b"%PDF-"));
        printpdf::PdfDocument::parse(
            &bytes,
            &printpdf::PdfParseOptions::default(),
            &mut Vec::new(),
        )
        .expect("generated PDF parses")
    }

    fn visible_text(document: &printpdf::PdfDocument) -> String {
        document
            .extract_text()
            .into_iter()
            .map(|page| page.concat())
            .collect::<String>()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    #[test]
    fn writes_searchable_chinese_english_and_code() {
        let path = destination("basic");
        let markdown = "# 标题 Title\n\n中文段落与 English paragraph。\n\n\
                        ```rust\nfn main() { println!(\"代码\"); }\n```\n\n\
                        [链接](https://example.com) ![缺失图片](missing.png)";
        export(markdown, &path);
        let document = read_pdf(&path);
        let text = visible_text(&document);
        assert!(text.contains("标题Title"), "{text}");
        assert!(text.contains("中文段落与Englishparagraph"), "{text}");
        assert!(text.contains("fnmain(){println!(\"代码\");}"), "{text}");
        assert!(text.contains("链接"), "{text}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn compact_and_nested_list_items_keep_their_text() {
        let path = destination("lists");
        export(
            "- first item\n- second item\n  1. nested one\n  2. nested two\n\n\
             - loose item\n\n  continuation\n",
            &path,
        );
        let text = visible_text(&read_pdf(&path));
        for expected in [
            "firstitem",
            "seconditem",
            "nestedone",
            "nestedtwo",
            "looseitem",
            "continuation",
        ] {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn missing_image_only_replaces_that_image() {
        let path = destination("broken-image");
        export(
            "before\n\n![**可显示的** `替代文字`](definitely-missing.png)\n\nafter",
            &path,
        );
        let text = visible_text(&read_pdf(&path));
        assert!(text.contains("可显示的替代文字"), "{text}");
        assert!(text.contains("before") && text.contains("after"), "{text}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn relative_local_image_is_embedded_as_xobject() {
        let directory = std::env::temp_dir().join(format!(
            "sodamd-pdf-image-{}-{}",
            std::process::id(),
            line!()
        ));
        std::fs::create_dir_all(&directory).expect("temporary image directory");
        let image_path = directory.join("pixel.png");
        image::RgbImage::new(48, 24)
            .save(&image_path)
            .expect("write fixture PNG");
        let markdown_path = directory.join("document.md");
        std::fs::write(&markdown_path, "![local](pixel.png)").expect("write source");
        let pdf_path = directory.join("document.pdf");
        write_pdf(
            "![local](pixel.png)",
            "image",
            &pdf_path,
            Some(&markdown_path),
        )
        .expect("PDF with image");
        let bytes = std::fs::read(&pdf_path).expect("read PDF");
        let compact = bytes.windows(14).any(|window| window == b"/Subtype/Image");
        let spaced = bytes.windows(15).any(|window| window == b"/Subtype /Image");
        assert!(compact || spaced, "PDF has no image XObject");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    #[ignore = "requires local TeX Live"]
    fn real_tex_math_pdf_smoke() {
        let tools = crate::tex::tools::discover("");
        assert!(tools.formula_ready(), "TeX Live not discovered: {tools:?}");
        let cache =
            std::env::temp_dir().join(format!("sodamd-pdf-real-math-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let config = crate::tex::service::TexExportConfig {
            enabled: true,
            tools,
            preamble: crate::tex::DEFAULT_PREAMBLE.to_owned(),
            cache_root: cache.clone(),
        };
        let path = destination("real-math");
        let markdown = concat!(
            "Inline $\\frac{1}{2}$ and\n\n",
            r"$$\begin{pmatrix}a&b\\c&d\end{pmatrix}$$",
            "\n\n| A |\n| - |\n| $x^2$ |"
        );
        let report = super::write_pdf_with_style_and_math(
            markdown,
            "real math",
            &path,
            None,
            &PdfStyle::default(),
            Some(&config),
        )
        .expect("real math PDF");
        assert_eq!(report.math_fallbacks, 0, "{:?}", report);
        let document = read_pdf(&path);
        assert!(!document.resources.xobjects.map.is_empty());
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir_all(cache);
    }

    #[test]
    fn rejects_unc_image_paths_and_unsafe_link_schemes() {
        let mut document = PdfDocument::new("test");
        let fonts = super::Fonts::new(&mut document).expect("fonts");
        let style = super::PdfStyle::default();
        let mut layout = super::Layout {
            document: &mut document,
            fonts: &fonts,
            base_dir: Path::new("."),
            style: &style,
            report: super::PdfReport::default(),
            pages: vec![Vec::new()],
            y: style.margin,
        };
        for blocked in [
            r"\\attacker\share\a.png",
            "//attacker/share/a.png",
            r"\\?\UNC\attacker\share\a.png",
            "file://attacker/share/a.png",
            "HTTPS://example.com/a.png",
            "DATA:image/png;base64,AAAA",
        ] {
            assert!(layout.load_image(blocked).is_none(), "blocked {blocked}");
        }
        assert!(super::is_safe_pdf_uri("https://example.com"));
        assert!(super::is_safe_pdf_uri("HTTP://example.com"));
        assert!(super::is_safe_pdf_uri("mailto:a@example.com"));
        assert!(!super::is_safe_pdf_uri("javascript:alert(1)"));
        assert!(!super::is_safe_pdf_uri("file:///etc/passwd"));
    }

    #[test]
    fn long_document_gets_multiple_pages_and_page_numbers() {
        let path = destination("pagination");
        let markdown = (0..120)
            .map(|i| format!("第 {i} 段 Chinese paragraph with enough words to wrap.\n\n"))
            .collect::<String>();
        export(&markdown, &path);
        let document = read_pdf(&path);
        assert!(document.pages.len() > 1, "expected several pages");
        let text = visible_text(&document);
        assert!(text.contains("第119段"), "{text}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn breaks_long_ascii_without_losing_characters() {
        let fonts = FontsForTest::new();
        let line = "x".repeat(1_000);
        let lines = fonts.wrap(&line, 100.0);
        assert!(lines.len() > 5);
        let reconstructed: String = lines
            .iter()
            .flat_map(|line| line.iter().map(|run| run.text.as_str()))
            .collect();
        assert_eq!(reconstructed, line);
    }

    #[test]
    fn embedded_cjk_subsets_cover_non_gb2312_gbk_hanzi() {
        let samples = "喆镕堃垚玥珺旻犇骉繁體臺灣電腦軟體網閱讀編輯・";
        for (name, bytes) in [
            ("NotoSansSC-Regular", super::NOTO_REGULAR),
            ("NotoSansSC-Bold", super::NOTO_BOLD),
        ] {
            let parsed = super::ParsedFont::from_bytes(bytes, 0, &mut Vec::new())
                .unwrap_or_else(|| panic!("{name} failed to parse"));
            let missing: String = samples
                .chars()
                .filter(|ch| parsed.lookup_glyph_index(u32::from(*ch)).is_none())
                .collect();
            assert!(missing.is_empty(), "{name} missing glyphs: {missing}");
        }
    }

    #[test]
    fn report_lists_missing_images_raw_html_and_footnotes() {
        let path = destination("report");
        let report = write_pdf_with_style(
            "# Title\n\n![alt](missing.png)\n\n<u>raw</u>\n\n[^1]\n\n[^1]: note\n",
            "Report",
            &path,
            None,
            &PdfStyle::default(),
        )
        .expect("PDF written");
        assert_eq!(report.missing_images, vec!["missing.png".to_string()]);
        assert!(report.has_raw_html);
        assert!(report.has_footnotes);
        assert!(report.has_warnings());
        let _ = std::fs::remove_file(&path);

        let clean = write_pdf_with_style(
            "# Title\n\nplain text\n",
            "Clean",
            &path,
            None,
            &PdfStyle::default(),
        )
        .expect("clean PDF written");
        assert!(!clean.has_warnings());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn style_from_tokens_uses_the_active_palette() {
        let light = PdfStyle::from_tokens(&sodamd_theme::Tokens::light());
        let dark = PdfStyle::from_tokens(&sodamd_theme::Tokens::dark());
        assert_ne!(
            format!("{:?}", light.background),
            format!("{:?}", dark.background)
        );
        assert_ne!(format!("{:?}", light.text), format!("{:?}", dark.text));
    }

    #[test]
    fn style_from_settings_scales_typography_and_margins() {
        let tokens = sodamd_theme::Tokens::light();
        let defaults = PdfStyle::from_tokens(&tokens);
        let same = PdfStyle::from_settings(&tokens, 16.0, 1.75, 820.0);
        assert!((same.body_size - defaults.body_size).abs() < 0.001);
        assert!((same.body_leading - defaults.body_leading).abs() < 0.001);
        assert!((same.margin - defaults.margin).abs() < 0.001);

        let large = PdfStyle::from_settings(&tokens, 24.0, 2.2, 500.0);
        assert!(large.body_size > defaults.body_size);
        assert!(large.body_leading > defaults.body_leading);
        assert!(large.margin > defaults.margin);
        let wide = PdfStyle::from_settings(&tokens, 16.0, 1.75, 1600.0);
        assert!(wide.margin < defaults.margin);
    }

    #[test]
    fn larger_typography_wraps_to_more_pages() {
        let markdown = (0..180)
            .map(|i| format!("第 {i} 段 Chinese paragraph with enough words to wrap.\n\n"))
            .collect::<String>();
        let default_path = destination("typography-default");
        let large_path = destination("typography-large");
        let tokens = sodamd_theme::Tokens::light();
        write_pdf_with_style(
            &markdown,
            "typography",
            &default_path,
            None,
            &PdfStyle::from_settings(&tokens, 16.0, 1.75, 820.0),
        )
        .expect("default PDF written");
        write_pdf_with_style(
            &markdown,
            "typography",
            &large_path,
            None,
            &PdfStyle::from_settings(&tokens, 28.0, 2.4, 500.0),
        )
        .expect("large PDF written");
        let default_pages = read_pdf(&default_path).pages.len();
        let large_pages = read_pdf(&large_path).pages.len();
        assert!(
            large_pages > default_pages,
            "large typography should use more pages: {large_pages} <= {default_pages}"
        );
        let _ = std::fs::remove_file(default_path);
        let _ = std::fs::remove_file(large_path);
    }

    struct FontsForTest(super::Fonts);

    impl FontsForTest {
        fn new() -> Self {
            let mut document = PdfDocument::new("test");
            Self(super::Fonts::new(&mut document).expect("fonts"))
        }

        fn wrap(&self, text: &str, width: f32) -> Vec<Vec<super::Run>> {
            super::wrap_inlines_with_role(
                &self.0,
                &[super::Inline::Text(super::Span {
                    text: text.to_string(),
                    role: Role::Regular,
                    link: None,
                })],
                width,
                10.0,
                Role::Regular,
            )
        }
    }

    fn math_png() -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 40, 60, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn math_metrics() -> FormulaMetrics {
        FormulaMetrics {
            width_em: 2.0,
            height_em: 1.5,
            depth_em: 0.5,
        }
    }

    #[test]
    fn inline_display_and_table_math_become_embedded_xobjects() {
        let path = destination("math-images");
        let png = math_png();
        let mut calls = 0usize;
        let mut render = |tex: &str, _display: bool| -> Result<ExportedFormula, String> {
            calls += 1;
            assert!(!tex.contains("bad"));
            Ok(ExportedFormula {
                png: png.clone(),
                metrics: math_metrics(),
            })
        };
        let markdown = concat!(
            "Inline $x^2$ and $x^2$ again.

",
            r"$$y=\frac{1}{2}$$",
            "

| A |
| - |
| $z$ |

Plain text with no math."
        );
        let report = write_pdf_with_math_renderer(
            markdown,
            "math",
            &path,
            None,
            &PdfStyle::default(),
            Some(&mut render),
        )
        .expect("math PDF written");
        assert_eq!(report.math_fallbacks, 0);
        assert_eq!(calls, 3, "duplicate formula source should reuse the cache");
        let document = read_pdf(&path);
        assert!(
            !document.resources.xobjects.map.is_empty(),
            "formula XObject missing"
        );
        let text = visible_text(&document);
        assert!(!text.contains("$x^2$"), "{text}");
        assert!(
            text.contains("Inline") && text.contains("Plaintextwithnomath"),
            "{text}"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn math_render_failure_keeps_source_text_and_reports_count() {
        let path = destination("math-fallback");
        let mut calls = 0usize;
        let mut render = |_tex: &str, _display: bool| -> Result<ExportedFormula, String> {
            calls += 1;
            Err("simulated TeX error".to_owned())
        };
        let report = write_pdf_with_math_renderer(
            "Inline $x^2$ and

$$y=1$$",
            "math fallback",
            &path,
            None,
            &PdfStyle::default(),
            Some(&mut render),
        )
        .expect("fallback PDF written");
        assert_eq!(report.math_fallbacks, 2);
        assert_eq!(calls, 2);
        assert!(report.has_warnings());
        let text = visible_text(&read_pdf(&path));
        assert!(text.contains("$x^2$"), "{text}");
        assert!(text.contains("$$y=1$$"), "{text}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn renderer_without_math_events_never_calls_tex() {
        let path = destination("math-none");
        let mut calls = 0usize;
        let mut render = |_tex: &str, _display: bool| -> Result<ExportedFormula, String> {
            calls += 1;
            Ok(ExportedFormula {
                png: math_png(),
                metrics: math_metrics(),
            })
        };
        let report = write_pdf_with_math_renderer(
            "Plain text $ without a formula",
            "math none",
            &path,
            None,
            &PdfStyle::default(),
            Some(&mut render),
        )
        .expect("PDF written");
        assert_eq!(calls, 0);
        assert_eq!(report.math_fallbacks, 0);
        let _ = std::fs::remove_file(path);
    }
}
