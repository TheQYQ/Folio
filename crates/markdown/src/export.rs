//! Self-contained HTML export.
//!
//! [`to_html`] renders a GFM fragment, [`to_html_document`] wraps it in a
//! standalone document with a built-in light/dark stylesheet, and
//! [`to_html_themed`] lets the caller supply the application's palette.
//! [`to_html_document_with_local_images`] additionally inlines local images as
//! base64 `data:` URIs.

use std::fs;
use std::path::Path;

use pulldown_cmark::{Alignment, CowStr, Event, Options, Parser, Tag, TagEnd, html};

/// Outcome of an HTML export that inlines local images.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HtmlImageReport {
    /// Number of images replaced by a base64 `data:` URI.
    pub embedded: usize,
    /// Distinct image destinations that could not be embedded, in order of
    /// first appearance. Their original links are kept in the HTML.
    pub missing: Vec<String>,
    /// Number of math formulas rendered through the supplied math callback.
    pub math_rendered: usize,
    /// TeX sources that could not be rendered and stayed as source fallbacks.
    pub math_fallbacks: Vec<String>,
}

type HtmlMathRenderer<'a> = dyn FnMut(&str, bool) -> Option<HtmlMathImage> + 'a;

/// A rendered math formula for standalone HTML export.
#[derive(Clone, Debug)]
pub struct HtmlMathImage {
    pub png: Vec<u8>,
    pub width_em: f32,
    pub height_em: f32,
    pub depth_em: f32,
}

/// Colour palette for themed HTML export.
///
/// Each value is a CSS colour (for example `#1f2328` or `rgb(31 35 40)`) and is
/// injected as one custom property: `--bg`, `--fg`, `--accent` and `--code-bg`.
#[derive(Debug, Clone, Copy)]
pub struct HtmlPalette {
    /// Page background (`--bg`).
    pub background: &'static str,
    /// Body text (`--fg`).
    pub text: &'static str,
    /// Links and blockquote rules (`--accent`).
    pub accent: &'static str,
    /// Inline code and code blocks (`--code-bg`).
    pub code_background: &'static str,
}

impl Default for HtmlPalette {
    fn default() -> Self {
        Self {
            background: "#ffffff",
            text: "#1f2328",
            accent: "#0969da",
            code_background: "#f6f8fa",
        }
    }
}

/// Owned colours for options-driven standalone HTML export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlTheme {
    /// Page background (`--bg`).
    pub background: String,
    /// Body text (`--fg`).
    pub text: String,
    /// Links and blockquote rules (`--accent`).
    pub accent: String,
    /// Inline code and code blocks (`--code-bg`).
    pub code_background: String,
}

impl HtmlTheme {
    /// Copies a static [`HtmlPalette`] into an owned theme.
    pub fn from_palette(palette: &HtmlPalette) -> Self {
        Self {
            background: palette.background.to_string(),
            text: palette.text.to_string(),
            accent: palette.accent.to_string(),
            code_background: palette.code_background.to_string(),
        }
    }
}

/// Options for a standalone HTML document.
#[derive(Debug, Clone)]
pub struct HtmlExportOptions {
    /// Colours written into the stylesheet variables.
    pub theme: HtmlTheme,
    /// Body font size in CSS pixels.
    pub font_size: f32,
    /// Body line height as a multiplier.
    pub line_height: f32,
    /// Maximum content width in CSS pixels.
    pub content_width: f32,
    /// Add the `prefers-color-scheme: dark` override on top of the theme.
    pub auto_dark: bool,
}

impl Default for HtmlExportOptions {
    fn default() -> Self {
        Self {
            theme: HtmlTheme::from_palette(&HtmlPalette::default()),
            font_size: 16.0,
            line_height: 1.65,
            content_width: 736.0,
            auto_dark: true,
        }
    }
}

/// Renders markdown as an HTML fragment with GFM tables, strikethrough, task
/// lists, and GitHub-style blockquote alerts.
pub fn to_html_gfm(markdown: &str) -> String {
    let mut out = String::new();
    push_body_with_options(&mut out, markdown, gfm_options());
    out
}

/// Renders markdown as a CommonMark HTML fragment without GFM extensions.
pub fn to_html_commonmark(markdown: &str) -> String {
    let mut out = String::new();
    push_body_inner(
        &mut out,
        markdown,
        Options::empty(),
        None,
        false,
        false,
        None,
    );
    out
}

/// Renders markdown as an HTML fragment with the export extensions, including
/// footnotes in addition to GFM.
pub fn to_html(markdown: &str) -> String {
    let mut out = String::new();
    push_body(&mut out, markdown);
    out
}

/// Renders markdown as a standalone HTML5 document.
///
/// The embedded stylesheet uses the default light palette and switches colours
/// with `@media (prefers-color-scheme: dark)`.
pub fn to_html_document(markdown: &str, title: &str) -> String {
    document_with_options(markdown, title, &HtmlExportOptions::default())
}

/// Renders markdown as a standalone HTML5 document using `palette`.
///
/// Unlike [`to_html_document`] there is no automatic dark-mode override: the
/// caller already picked the colours, so the palette always wins.
pub fn to_html_themed(markdown: &str, title: &str, palette: &HtmlPalette) -> String {
    let options = HtmlExportOptions {
        theme: HtmlTheme::from_palette(palette),
        auto_dark: false,
        ..Default::default()
    };
    document_with_options(markdown, title, &options)
}

/// Renders markdown as a standalone HTML5 document, inlining local images.
///
/// Remote (`http://`, `https://`), protocol-relative (`//`) and `data:` image
/// destinations stay as written. Other destinations are read from disk and
/// replaced by a base64 `data:` URI; relative paths are resolved against
/// `base_dir`. Images that are relative without a `base_dir`, have an
/// unsupported extension, or cannot be read keep their original link and are
/// listed once in [`HtmlImageReport::missing`].
pub fn to_html_document_with_local_images(
    markdown: &str,
    title: &str,
    base_dir: Option<&Path>,
) -> (String, HtmlImageReport) {
    to_html_document_with_local_images_and_options(
        markdown,
        title,
        base_dir,
        &HtmlExportOptions::default(),
    )
}

/// Renders a standalone HTML5 document with explicit theme/typography options,
/// inlining local images as `data:` URIs like
/// [`to_html_document_with_local_images`].
pub fn to_html_document_with_local_images_and_options(
    markdown: &str,
    title: &str,
    base_dir: Option<&Path>,
    options: &HtmlExportOptions,
) -> (String, HtmlImageReport) {
    document_with_local_images_options_and_math(markdown, title, base_dir, options, None)
}

/// Renders a standalone HTML document while routing math events through
/// `math`; returning `None` keeps the formula as escaped source.
pub fn to_html_document_with_local_images_options_and_math(
    markdown: &str,
    title: &str,
    base_dir: Option<&Path>,
    options: &HtmlExportOptions,
    math: &mut HtmlMathRenderer<'_>,
) -> (String, HtmlImageReport) {
    document_with_local_images_options_and_math(markdown, title, base_dir, options, Some(math))
}

fn document_with_local_images_options_and_math(
    markdown: &str,
    title: &str,
    base_dir: Option<&Path>,
    options: &HtmlExportOptions,
    math: Option<&mut HtmlMathRenderer<'_>>,
) -> (String, HtmlImageReport) {
    let mut out = String::with_capacity(markdown.len() + 4096);
    push_document_head(&mut out, title, options);
    let mut embedder = ImageEmbedder {
        base_dir,
        report: HtmlImageReport::default(),
    };
    let export_options = if math.is_some() {
        export_options() | Options::ENABLE_MATH
    } else {
        export_options()
    };
    push_body_inner(
        &mut out,
        markdown,
        export_options,
        Some(&mut embedder),
        true,
        true,
        math,
    );
    out.push_str(
        "</body>
</html>
",
    );
    (out, embedder.report)
}

fn gfm_options() -> Options {
    crate::gfm_options()
}

fn export_options() -> Options {
    gfm_options() | Options::ENABLE_FOOTNOTES
}

fn push_body(out: &mut String, markdown: &str) {
    push_body_with_options(out, markdown, export_options());
}

fn push_body_with_options(out: &mut String, markdown: &str, options: Options) {
    push_body_inner(out, markdown, options, None, false, true, None);
}

#[allow(clippy::too_many_arguments)]
/// Table-conversion state tracked while the parser streams events.
struct TableState {
    alignments: Vec<Alignment>,
    cell: usize,
    head: bool,
    body: bool,
}

impl TableState {
    fn new() -> Self {
        Self {
            alignments: Vec::new(),
            cell: 0,
            head: false,
            body: false,
        }
    }

    fn cell_tag(&self) -> &'static str {
        if self.head { "th" } else { "td" }
    }

    fn alignment_name(&self, alignment: Alignment) -> Option<&'static str> {
        match alignment {
            Alignment::Left => Some("left"),
            Alignment::Center => Some("center"),
            Alignment::Right => Some("right"),
            Alignment::None => None,
        }
    }

    /// Rewrites one table-related event into raw HTML; returns `None` when it
    /// consumed the event, or `Some(event)` when it is not table syntax.
    fn event<'a>(&mut self, event: Event<'a>, events: &mut Vec<Event<'a>>) -> Option<Event<'a>> {
        match event {
            Event::Start(Tag::Table(table_alignments)) => {
                self.alignments = table_alignments;
                self.cell = 0;
                self.head = true;
                self.body = false;
                events.push(raw_event("<table>\n"));
                None
            }
            Event::Start(Tag::TableHead) => {
                self.cell = 0;
                events.push(raw_event("<thead>\n<tr>\n"));
                None
            }
            Event::Start(Tag::TableRow) => {
                self.cell = 0;
                if self.head {
                    events.push(raw_event("<tr>\n"));
                } else {
                    if !self.body {
                        self.body = true;
                        events.push(raw_event("<tbody>\n"));
                    }
                    events.push(raw_event("<tr>\n"));
                }
                None
            }
            Event::Start(Tag::TableCell) => {
                let mut html = format!("<{}", self.cell_tag());
                let alignment = self
                    .alignments
                    .get(self.cell)
                    .copied()
                    .and_then(|alignment| self.alignment_name(alignment));
                if let Some(alignment) = alignment {
                    html.push_str(&format!(" align=\"{alignment}\""));
                }
                html.push('>');
                events.push(raw_event(html));
                None
            }
            Event::End(TagEnd::TableCell) => {
                events.push(raw_event(format!("</{}>\n", self.cell_tag())));
                self.cell += 1;
                None
            }
            Event::End(TagEnd::TableRow) => {
                events.push(raw_event("</tr>\n"));
                None
            }
            Event::End(TagEnd::TableHead) => {
                self.head = false;
                events.push(raw_event("</tr>\n</thead>\n"));
                None
            }
            Event::End(TagEnd::Table) => {
                if self.body {
                    events.push(raw_event("</tbody>\n"));
                }
                events.push(raw_event("</table>\n"));
                None
            }
            event => Some(event),
        }
    }
}

fn push_body_inner(
    out: &mut String,
    markdown: &str,
    options: Options,
    mut images: Option<&mut ImageEmbedder<'_>>,
    sanitize_standalone: bool,
    gfm_extensions: bool,
    mut math: Option<&mut HtmlMathRenderer<'_>>,
) {
    let parser = Parser::new_ext(markdown, options);
    let mut events = Vec::new();
    let mut table = TableState::new();
    let mut in_image_alt = false;

    for event in parser {
        let Some(event) = table.event(event, &mut events) else {
            continue;
        };
        match event {
            event @ Event::Start(Tag::HtmlBlock) => {
                if matches!(events.last(), Some(Event::Start(Tag::Item))) {
                    events.push(raw_event("\n"));
                }
                events.push(event);
            }
            Event::TaskListMarker(checked) => {
                let input = if checked {
                    "<input checked=\"\" disabled=\"\" type=\"checkbox\"> "
                } else {
                    "<input disabled=\"\" type=\"checkbox\"> "
                };
                events.push(raw_event(input));
            }
            Event::Code(code) if !in_image_alt && code.contains('"') => {
                events.push(raw_event("<code>"));
                events.push(raw_event(escape_gfm_text(&code)));
                events.push(raw_event("</code>"));
            }
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                in_image_alt = true;
                let dest_url = match images.as_deref_mut() {
                    Some(embedder) => embedder.resolve(dest_url),
                    None => dest_url,
                };
                events.push(Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                }));
            }
            event @ Event::End(TagEnd::Image) => {
                in_image_alt = false;
                events.push(event);
            }
            Event::InlineMath(tex) => {
                push_math_event(&mut events, &tex, false, &mut math, &mut images);
            }
            Event::DisplayMath(tex) => {
                push_math_event(&mut events, &tex, true, &mut math, &mut images);
            }
            event => events.push(event),
        }
    }

    html::push_html(
        out,
        finish_events(events, sanitize_standalone, gfm_extensions).into_iter(),
    );
}

fn raw_event<'a>(html: impl Into<String>) -> Event<'a> {
    Event::InlineHtml(html.into().into())
}

fn push_math_event<'a>(
    events: &mut Vec<Event<'a>>,
    tex: &str,
    display: bool,
    math: &mut Option<&mut HtmlMathRenderer<'_>>,
    images: &mut Option<&mut ImageEmbedder<'_>>,
) {
    let rendered = math.as_mut().and_then(|render| render(tex, display));
    match rendered {
        Some(image) => {
            if let Some(embedder) = images.as_deref_mut() {
                embedder.report.math_rendered += 1;
            }
            events.push(raw_event(math_img_html(tex, &image, display)));
        }
        None => {
            if let Some(embedder) = images.as_deref_mut() {
                embedder.report.math_fallbacks.push(tex.to_string());
            }
            let source = if display {
                format!("$${tex}$$")
            } else {
                format!("${tex}$")
            };
            events.push(raw_event(format!(
                "<span class=\"math-fallback\">{}</span>",
                escape_html(&source)
            )));
        }
    }
}

fn math_img_html(tex: &str, image: &HtmlMathImage, display: bool) -> String {
    let src = format!("data:image/png;base64,{}", base64_encode(&image.png));
    let alt = escape_html(tex);
    let width = image.width_em.max(0.01);
    let height = image.height_em.max(0.01);
    let depth = image.depth_em.max(0.0);
    if display {
        format!(
            "<span class=\"math-display\"><img class=\"math-formula\" src=\"{src}\" alt=\"{alt}\" style=\"width: {width:.3}em; max-width: 100%; height: auto;\"></span>"
        )
    } else {
        format!(
            "<img class=\"math-formula math-inline\" src=\"{src}\" alt=\"{alt}\" style=\"height: {height:.3}em; vertical-align: -{depth:.3}em;\">"
        )
    }
}

/// Normalizes the event stream to what the GFM reference output expects:
///
/// - directly nested `<strong>` tags collapse into one (`****foo****`),
/// - plain text gains GitHub's autolink literals (GFM only),
/// - raw HTML passes through the tagfilter (`<title>` is escaped) (GFM only).
///
/// When `sanitize_standalone` is true (document exports), inline event handler
/// attributes and dangerous URL schemes (`javascript:`, `vbscript:`, non-image
/// `data:`) are additionally neutralized without affecting fragment GFM output.
/// Buffers consecutive `Text` events into a single node so later scans see
/// the same boundaries as the GFM reference renderer.
fn merge_text_events<'a>(events: Vec<Event<'a>>) -> Vec<Event<'a>> {
    let mut merged: Vec<Event<'a>> = Vec::with_capacity(events.len());
    let mut pending_text: Option<String> = None;
    for event in events {
        if let Event::Text(text) = event {
            if let Some(buf) = pending_text.as_mut() {
                buf.push_str(&text);
            } else {
                pending_text = Some(text.into_string());
            }
        } else {
            if let Some(buf) = pending_text.take() {
                merged.push(Event::Text(buf.into()));
            }
            merged.push(event);
        }
    }
    if let Some(buf) = pending_text {
        merged.push(Event::Text(buf.into()));
    }
    merged
}

/// Whether the event should be dropped because a nested `<strong>` collapses
/// into its direct `<strong>` parent in the GFM reference renderer.
fn show_event(event: Event<'_>, strong_stack: &mut Vec<bool>) -> bool {
    match &event {
        Event::Start(tag) => {
            let strong = matches!(tag, Tag::Strong);
            let nested = strong && strong_stack.last() == Some(&true);
            strong_stack.push(strong);
            !nested
        }
        Event::End(TagEnd::Strong) => {
            let nested = strong_stack.pop() == Some(true) && strong_stack.last() == Some(&true);
            !nested
        }
        Event::End(_) => {
            strong_stack.pop();
            true
        }
        _ => true,
    }
}

/// Filters one text node for GFM autolinks or quotes outside links and code.
fn finish_text<'a>(
    out: &mut Vec<Event<'a>>,
    text: CowStr<'a>,
    gfm_extensions: bool,
    in_link_or_code: bool,
) {
    if gfm_extensions && !in_link_or_code {
        push_autolinks(out, &text);
    } else if text.contains('"') {
        out.push(raw_event(escape_gfm_text(&text)));
    } else {
        out.push(Event::Text(text));
    }
}

/// Applies GFM tagfiltering and standalone sanitizing to raw HTML events.
fn finish_html<'a>(html: CowStr<'a>, gfm_extensions: bool, sanitize_standalone: bool) -> String {
    let filtered = if gfm_extensions {
        tagfilter(&html)
    } else {
        html.to_string()
    };
    if sanitize_standalone {
        sanitize_raw_html_events(&filtered)
    } else {
        filtered
    }
}

fn finish_events(
    events: Vec<Event<'_>>,
    sanitize_standalone: bool,
    gfm_extensions: bool,
) -> Vec<Event<'_>> {
    // Adjacent `Text` events were merged above, so each remaining one is a
    // whole text node. GitHub's literal autolinks are scanned per text node:
    // any other event (line break, inline code/HTML, a table cell's rewritten
    // tags) ends the previous node, so the next text starts at a boundary.
    let events = merge_text_events(events);
    let mut out = Vec::with_capacity(events.len());
    let mut link_depth = 0usize;
    let mut code_depth = 0usize;
    let mut in_image_alt = false;
    // The GFM reference renderer never nests `<strong>`: `****foo****` renders
    // as one `<strong>foo</strong>`, while nested `<em>` stays nested. Only a
    // direct `<strong>` parent collapses, so `<strong><em><strong>` is kept.
    let mut strong_stack: Vec<bool> = Vec::new();
    for event in events {
        if !show_event(event.clone(), &mut strong_stack) {
            continue;
        }
        match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                link_depth += 1;
                let dest_url = if sanitize_standalone && is_dangerous_url(&dest_url) {
                    CowStr::Borrowed("")
                } else {
                    dest_url
                };
                out.push(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }));
            }
            Event::End(TagEnd::Link) => {
                link_depth = link_depth.saturating_sub(1);
                out.push(event);
            }
            Event::Start(Tag::CodeBlock(_)) => {
                code_depth += 1;
                out.push(event);
            }
            Event::End(TagEnd::CodeBlock) => {
                code_depth = code_depth.saturating_sub(1);
                out.push(event);
            }
            Event::Start(Tag::Image { .. }) => {
                in_image_alt = true;
                out.push(event);
            }
            Event::End(TagEnd::Image) => {
                in_image_alt = false;
                out.push(event);
            }
            Event::Text(text) => {
                finish_text(
                    &mut out,
                    text,
                    gfm_extensions,
                    link_depth > 0 || code_depth > 0 || in_image_alt,
                );
            }
            Event::Html(html) => {
                let safe = finish_html(html, gfm_extensions, sanitize_standalone);
                out.push(Event::Html(safe.into()));
            }
            Event::InlineHtml(html) => {
                let safe = finish_html(html, gfm_extensions, sanitize_standalone);
                out.push(Event::InlineHtml(safe.into()));
            }
            event => out.push(event),
        }
    }
    out
}

/// Tags GitHub's tagfilter escapes wherever they appear as raw HTML.
const FILTERED_TAGS: [&str; 9] = [
    "title",
    "textarea",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "script",
    "plaintext",
];

/// Escapes the opening `<` of disallowed raw HTML tags, keeping the rest.
fn tagfilter(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut rest = 0;
    while let Some(open) = lower[rest..].find('<').map(|at| at + rest) {
        out.push_str(&html[rest..open]);
        let after = &lower[open + 1..];
        let filtered = FILTERED_TAGS.iter().any(|tag| {
            after.strip_prefix(tag).is_some_and(|tail| {
                tail.chars()
                    .next()
                    .is_some_and(|next| next.is_whitespace() || matches!(next, '>' | '/'))
            })
        });
        out.push_str(if filtered { "&lt;" } else { "<" });
        rest = open + 1;
    }
    out.push_str(&html[rest..]);
    out
}

/// Whether a link destination uses a script-executing or HTML-bearing URI scheme.
fn is_dangerous_url(url: &str) -> bool {
    let trimmed = url.trim_matches(|c: char| c.is_ascii_whitespace() || c.is_ascii_control());
    has_ascii_prefix(trimmed, "javascript:")
        || has_ascii_prefix(trimmed, "vbscript:")
        || (has_ascii_prefix(trimmed, "data:") && !has_ascii_prefix(trimmed, "data:image/"))
}

/// Escapes the opening `<` of raw HTML tags carrying inline event handlers
/// (e.g. `onerror=`, `onload=`) or script schemes (`javascript:`, `vbscript:`).
fn sanitize_raw_html_events(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = 0;
    while let Some(open) = html[rest..].find('<').map(|at| at + rest) {
        out.push_str(&html[rest..open]);
        let Some(close) = tag_close(html, open + 1) else {
            out.push_str(&html[open..]);
            return out;
        };
        let tag_inner = &html[open + 1..close];
        if tag_has_active_content(tag_inner) {
            out.push_str("&lt;");
        } else {
            out.push('<');
        }
        rest = open + 1;
    }
    out.push_str(&html[rest..]);
    out
}

/// The `>` ending the tag whose content starts at `from`, ignoring a `>`
/// inside a quoted attribute value.
fn tag_close(html: &str, from: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (offset, byte) in html.as_bytes()[from..].iter().enumerate() {
        match (quote, *byte) {
            (None, b'"' | b'\'') => quote = Some(*byte),
            (None, b'>') => return Some(from + offset),
            (Some(open), byte) if byte == open => quote = None,
            _ => {}
        }
    }
    None
}

fn tag_has_active_content(inner: &str) -> bool {
    let lower = inner.to_ascii_lowercase();
    let scheme = decoded_for_scheme(&lower);
    if scheme.contains("javascript:") || scheme.contains("vbscript:") {
        return true;
    }
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Attribute names begin after whitespace or `/` (not in the tag name).
        if bytes[i].is_ascii_whitespace() || bytes[i] == b'/' {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
                i += 1;
            }
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let name = &bytes[start..i];
            if name.len() >= 3 && name.starts_with(b"on") {
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    return true;
                }
            }
            continue;
        }
        i += 1;
    }
    false
}

/// `lower` the way a browser reads a URL attribute: character references
/// decoded and ASCII whitespace or control characters dropped, so
/// `javascript&colon;` and `java&#115;cript:` still read as a script scheme.
fn decoded_for_scheme(lower: &str) -> String {
    let mut out = String::with_capacity(lower.len());
    let mut i = 0;
    while i < lower.len() {
        if lower.as_bytes()[i] == b'&'
            && let Some((ch, len)) = decode_reference(&lower[i..])
        {
            if ch.is_ascii() && !ch.is_ascii_whitespace() && !ch.is_ascii_control() {
                out.push(ch);
            }
            i += len;
            continue;
        }
        let Some(ch) = lower[i..].chars().next() else {
            break;
        };
        if !(ch.is_ascii_whitespace() || ch.is_ascii_control()) {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

/// Decodes `&#NN;`, `&#xHH;` and the named references that can hide a URL
/// scheme; returns the character and the byte length of the reference.
fn decode_reference(text: &str) -> Option<(char, usize)> {
    let rest = text.strip_prefix('&')?;
    let end = rest.find(';')?;
    let body = &rest[..end];
    let ch = match body {
        "colon" => ':',
        "tab" => '\t',
        "newline" => '\n',
        _ => {
            let value = if let Some(hex) = body.strip_prefix("#x") {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                body.strip_prefix('#')?.parse::<u32>().ok()?
            };
            char::from_u32(value)?
        }
    };
    Some((ch, end + 2))
}

/// Pushes text, escaping quotes the way the reference renderer does.
fn push_text<'a>(out: &mut Vec<Event<'a>>, text: &str) {
    if text.is_empty() {
        return;
    }
    if text.contains('"') {
        out.push(raw_event(escape_gfm_text(text)));
    } else {
        out.push(Event::Text(text.to_string().into()));
    }
}

/// Splits one text event into plain text and GFM autolink literals.
fn push_autolinks<'a>(out: &mut Vec<Event<'a>>, text: &str) {
    let mut prev: Option<char> = None;
    let mut rest = text;
    while let Some(link) = next_autolink(rest, prev) {
        push_text(out, &rest[..link.start]);
        out.push(raw_event(format!(
            "<a href=\"{}\">",
            escape_gfm_text(&link.href)
        )));
        push_text(out, &rest[link.start..link.end]);
        out.push(raw_event("</a>"));
        prev = rest[..link.end].chars().next_back();
        rest = &rest[link.end..];
    }
    push_text(out, rest);
}

struct AutoLink {
    start: usize,
    end: usize,
    href: String,
}

/// Finds the next autolink literal: `www.`, `http(s)://`, `ftp://` or an email.
fn next_autolink(text: &str, mut prev: Option<char>) -> Option<AutoLink> {
    let has_at = text.contains('@');
    let mut no_email_before = 0usize;
    for (at, c) in text.char_indices() {
        let boundary = prev.is_none_or(|p| p.is_whitespace() || matches!(p, '*' | '_' | '~' | '('));
        prev = Some(c);
        if !boundary {
            continue;
        }
        let rest = &text[at..];
        if let Some(link) = match_url(rest, &["www."], true)
            .or_else(|| match_url(rest, &["http://", "https://", "ftp://"], false))
        {
            return Some(AutoLink {
                start: at + link.start,
                end: at + link.end,
                href: link.href,
            });
        }
        if has_at && at >= no_email_before {
            match email_at(rest) {
                Some(link) => {
                    return Some(AutoLink {
                        start: at + link.start,
                        end: at + link.end,
                        href: link.href,
                    });
                }
                None => {
                    let local_end = rest
                        .find(|ch: char| {
                            !matches!(ch, '.' | '-' | '_' | '+') && !ch.is_ascii_alphanumeric()
                        })
                        .unwrap_or(rest.len());
                    if !rest[local_end..].starts_with('@') {
                        no_email_before = at + local_end;
                    }
                }
            }
        }
    }
    None
}

/// A `www.`/scheme URL starting at the beginning of `text`, if any.
fn match_url(text: &str, prefixes: &[&str], scheme_less: bool) -> Option<AutoLink> {
    let prefix = prefixes.iter().find(|prefix| text.starts_with(**prefix))?;
    let length = text
        .find(|c: char| c.is_whitespace() || c == '<')
        .unwrap_or(text.len());
    let url = trim_url(&text[..length]);
    if url.len() <= prefix.len() {
        return None;
    }
    Some(AutoLink {
        start: 0,
        end: url.len(),
        href: if scheme_less {
            format!("http://{url}")
        } else {
            url.to_string()
        },
    })
}

/// An email address at the beginning of `text`, if any.
fn email_at(text: &str) -> Option<AutoLink> {
    let local = text
        .find(|c: char| !matches!(c, '.' | '-' | '_' | '+') && !c.is_ascii_alphanumeric())
        .unwrap_or(text.len());
    let domain_start = text[local..].strip_prefix('@')?;
    let domain = domain_start
        .find(|c: char| !matches!(c, '.' | '-' | '_') && !c.is_ascii_alphanumeric())
        .unwrap_or(domain_start.len());
    if domain_start[..domain].ends_with(['-', '_']) {
        return None;
    }
    let email = trim_url(&text[..local + 1 + domain]);
    let domain = &email[local + 1..];
    if local == 0 || !domain.contains('.') || domain.starts_with('.') {
        return None;
    }
    Some(AutoLink {
        start: 0,
        end: email.len(),
        href: format!("mailto:{email}"),
    })
}

/// Trims trailing punctuation, unbalanced `)` and a trailing entity.
fn trim_url(url: &str) -> &str {
    let mut end = url.len();
    loop {
        let slice = &url[..end];
        let Some(last) = slice.chars().next_back() else {
            break;
        };
        if matches!(last, '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~') {
            end -= last.len_utf8();
        } else if last == ')' && slice.matches(')').count() > slice.matches('(').count() {
            end -= 1;
        } else if last == ';'
            && let Some(ampersand) = slice.rfind('&')
            && {
                let entity = &slice[ampersand + 1..slice.len() - 1];
                !entity.is_empty()
                    && entity
                        .trim_start_matches('#')
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric())
            }
        {
            end = ampersand;
        } else {
            break;
        }
    }
    &url[..end]
}

fn escape_gfm_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Wraps the rendered body in a document.
fn document_with_options(markdown: &str, title: &str, options: &HtmlExportOptions) -> String {
    let mut out = String::with_capacity(markdown.len() + 4096);
    push_document_head(&mut out, title, options);
    push_body_inner(&mut out, markdown, export_options(), None, true, true, None);
    out.push_str("</body>\n</html>\n");
    out
}

/// Writes everything up to and including the opening `<body>` tag.
fn push_document_head(out: &mut String, title: &str, options: &HtmlExportOptions) {
    let title = escape_html(title);
    out.push_str("<!DOCTYPE html>\n<html>\n<head>\n");
    out.push_str("  <meta charset=\"utf-8\">\n");
    out.push_str("  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("  <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data: https: http:; style-src 'unsafe-inline'; font-src data:;\">\n");
    out.push_str(&format!("  <title>{title}</title>\n"));
    push_style(out, options);
    out.push_str("</head>\n<body>\n");
}

fn push_style(out: &mut String, options: &HtmlExportOptions) {
    out.push_str("  <style>\n    :root {\n");
    if options.auto_dark {
        out.push_str("      color-scheme: light dark;\n");
    }
    for (name, value) in [
        ("--bg", options.theme.background.as_str()),
        ("--fg", options.theme.text.as_str()),
        ("--accent", options.theme.accent.as_str()),
        ("--code-bg", options.theme.code_background.as_str()),
    ] {
        let value = css_value(value);
        out.push_str(&format!("      {name}: {value};\n"));
    }
    out.push_str("    }\n");
    if options.auto_dark {
        out.push_str(DARK_SCHEME);
    }
    let font_size = clamp_option(options.font_size, 8.0, 32.0, 16.0);
    let line_height = clamp_option(options.line_height, 1.0, 3.0, 1.65);
    let content_width = clamp_option(options.content_width, 320.0, 1600.0, 736.0);
    let css = BASE_CSS
        .replace(
            "max-width: 46rem;",
            &format!("max-width: {content_width:.0}px;"),
        )
        .replace("font-size: 16px;", &format!("font-size: {font_size:.1}px;"))
        .replace(
            "line-height: 1.65;",
            &format!("line-height: {line_height:.2};"),
        );
    out.push_str(&css);
    out.push_str("  </style>\n");
}

fn clamp_option(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// Escapes text for HTML element content and quoted attributes.
fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Keeps a palette value inside its custom-property declaration.
///
/// Only characters used by ordinary CSS colour tokens survive, so a value can
/// never close the declaration, the rule or the `<style>` element.
fn css_value(value: &str) -> String {
    value
        .chars()
        .filter(|&c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '#' | '(' | ')' | ',' | '.' | '%' | '-' | '_' | ' ' | '/')
        })
        .collect()
}

/// Maximum file size allowed when inlining a local image as a `data:` URI.
const MAX_EMBED_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// Embeds local images as `data:` URIs while rendering, tracking the outcome.
struct ImageEmbedder<'a> {
    base_dir: Option<&'a Path>,
    report: HtmlImageReport,
}

impl ImageEmbedder<'_> {
    fn resolve<'e>(&mut self, destination: CowStr<'e>) -> CowStr<'e> {
        let Some(uri) = self.embed(&destination) else {
            return destination;
        };
        CowStr::from(uri)
    }

    /// Returns the `data:` URI for a readable local image, or `None` when the
    /// destination must stay as written.
    fn embed(&mut self, destination: &str) -> Option<String> {
        if is_external_destination(destination) {
            return None;
        }
        if is_blocked_local_destination(destination) {
            self.record_missing(destination);
            return None;
        }
        let path = Path::new(destination);
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else if let Some(base_dir) = self.base_dir {
            base_dir.join(path)
        } else {
            self.record_missing(destination);
            return None;
        };
        let Some(mime) = image_mime(&path) else {
            self.record_missing(destination);
            return None;
        };
        let Ok(meta) = fs::symlink_metadata(&path) else {
            self.record_missing(destination);
            return None;
        };
        if meta.file_type().is_symlink()
            || !meta.file_type().is_file()
            || meta.len() > MAX_EMBED_IMAGE_BYTES
        {
            self.record_missing(destination);
            return None;
        }
        let Ok(bytes) = fs::read(&path) else {
            self.record_missing(destination);
            return None;
        };
        if !matches_image_magic(mime, &bytes) {
            self.record_missing(destination);
            return None;
        }
        self.report.embedded += 1;
        let mut uri = String::with_capacity(26 + bytes.len().div_ceil(3) * 4);
        uri.push_str("data:");
        uri.push_str(mime);
        uri.push_str(";base64,");
        uri.push_str(&base64_encode(&bytes));
        Some(uri)
    }

    fn record_missing(&mut self, destination: &str) {
        if !self.report.missing.iter().any(|seen| seen == destination) {
            self.report.missing.push(destination.to_string());
        }
    }
}

/// Blocks UNC/network shares and `file:` URIs from hitting local or SMB I/O.
fn is_blocked_local_destination(destination: &str) -> bool {
    destination.starts_with(r"\\")
        || has_ascii_prefix(destination, r"\\?\unc\")
        || has_ascii_prefix(destination, "file:")
}

/// Verifies file contents match the declared image MIME type so a spoofed
/// filename (e.g. `secret.png`) cannot embed arbitrary non-image bytes.
fn matches_image_magic(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        "image/bmp" => bytes.starts_with(b"BM"),
        "image/svg+xml" => {
            let prefix = &bytes[..bytes.len().min(1024)];
            let Ok(text) = std::str::from_utf8(prefix) else {
                return false;
            };
            let trimmed = text.trim_start_matches('\u{feff}').trim_start();
            trimmed.starts_with('<') && trimmed.to_ascii_lowercase().contains("<svg")
        }
        _ => false,
    }
}

/// Remote URLs, protocol-relative URLs and existing `data:` URIs stay as-is.
fn is_external_destination(destination: &str) -> bool {
    ["http://", "https://", "data:", "//"]
        .into_iter()
        .any(|prefix| has_ascii_prefix(destination, prefix))
}

fn has_ascii_prefix(value: &str, prefix: &str) -> bool {
    value
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// Maps a path extension to the MIME type used in the `data:` URI.
fn image_mime(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

/// Encodes bytes as standard RFC 4648 base64 with padding.
fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(ALPHABET[(first >> 2) as usize] as char);
        out.push(ALPHABET[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(third & 0b11_1111) as usize] as char
        } else {
            '='
        });
    }
    out
}

const DARK_SCHEME: &str = r#"    @media (prefers-color-scheme: dark) {
      :root {
        --bg: #0d1117;
        --fg: #e6edf3;
        --accent: #58a6ff;
        --code-bg: #161b22;
      }
    }

"#;

const BASE_CSS: &str = r#"    * {
      box-sizing: border-box;
    }

    html {
      -webkit-text-size-adjust: 100%;
    }

    body {
      max-width: 46rem;
      margin: 0 auto;
      padding: 2rem 1.25rem 4rem;
      background: var(--bg);
      color: var(--fg);
      font-family: system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue",
        Arial, "Noto Sans", sans-serif;
      font-size: 16px;
      line-height: 1.65;
      overflow-wrap: break-word;
    }

    h1,
    h2,
    h3,
    h4,
    h5,
    h6 {
      margin: 1.8em 0 0.6em;
      line-height: 1.25;
    }

    h1 { font-size: 2em; }
    h2 { font-size: 1.5em; }
    h3 { font-size: 1.25em; }

    p, ul, ol, table, pre, blockquote { margin: 0 0 1rem; }

    a { color: var(--accent); }

    ul, ol { padding-left: 1.6em; }

    li { margin: 0.25em 0; }

    li:has(> input[type="checkbox"]) { list-style: none; }

    li > input[type="checkbox"] { margin-right: 0.5em; }

    blockquote {
      margin: 1.25rem 0;
      padding: 0.25rem 1rem;
      border-left: 0.25rem solid var(--accent);
      opacity: 0.9;
    }

    code, kbd, samp, pre {
      font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas,
        "Liberation Mono", monospace;
      font-size: 0.9em;
    }

    code {
      padding: 0.15em 0.35em;
      background: var(--code-bg);
      border-radius: 4px;
    }

    pre {
      padding: 1rem;
      background: var(--code-bg);
      border-radius: 8px;
      overflow-x: auto;
      line-height: 1.45;
    }

    pre code {
      padding: 0;
      background: none;
      font-size: 1em;
    }

    table {
      display: block;
      max-width: 100%;
      overflow-x: auto;
      border-collapse: collapse;
    }

    th, td {
      padding: 0.45rem 0.7rem;
      border: 1px solid var(--code-bg);
    }

    th {
      background: var(--code-bg);
      text-align: left;
    }

    img { max-width: 100%; height: auto; }

    hr {
      margin: 2rem 0;
      border: 0;
      border-top: 1px solid var(--code-bg);
    }

    .footnote-definition {
      margin-top: 2rem;
      font-size: 0.9em;
      opacity: 0.85;
    }

    .math-display {
      display: block;
      margin: 1rem 0;
      text-align: center;
    }

    .math-display img {
      max-width: 100%;
      height: auto;
    }

    .math-fallback {
      font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas,
        "Liberation Mono", monospace;
    }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_heading_paragraph_emphasis_and_link() {
        let html = to_html(
            "# Title\n\nA paragraph with *emphasis*, **strong** and [a link](https://example.com).",
        );
        assert!(html.contains("<h1>Title</h1>"), "{html}");
        assert!(
            html.contains("<p>A paragraph with <em>emphasis</em>"),
            "{html}"
        );
        assert!(html.contains("<strong>strong</strong>"), "{html}");
        assert!(
            html.contains("<a href=\"https://example.com\">a link</a>"),
            "{html}"
        );
    }

    #[test]
    fn renders_tables() {
        let html = to_html("| a | b |\n| --- | --- |\n| 1 | 2 |");
        assert!(html.contains("<table>"), "{html}");
        assert!(html.contains("<th>a</th>"), "{html}");
        assert!(html.contains("<td>1</td>"), "{html}");
    }

    #[test]
    fn renders_task_lists() {
        let html = to_html("- [x] done\n- [ ] todo");
        assert!(
            html.contains("<input checked=\"\" disabled=\"\" type=\"checkbox\">"),
            "{html}"
        );
        assert!(
            html.contains("<input disabled=\"\" type=\"checkbox\">"),
            "{html}"
        );
    }

    #[test]
    fn renders_gfm_extensions() {
        assert!(to_html("~~gone~~").contains("<del>gone</del>"));
        let footnotes = to_html("Text[^1]\n\n[^1]: note");
        assert!(footnotes.contains("footnote-reference"), "{footnotes}");
        assert!(footnotes.contains("footnote-definition"), "{footnotes}");
    }

    #[test]
    fn document_is_standalone_html5() {
        let doc = to_html_document("hello", "Hello");
        assert!(doc.starts_with("<!DOCTYPE html>"), "{doc}");
        assert!(doc.contains("<meta charset=\"utf-8\">"), "{doc}");
        assert!(
            doc.contains("<meta name=\"viewport\" content=\"width=device-width"),
            "{doc}"
        );
        assert!(doc.contains("@media (prefers-color-scheme: dark)"), "{doc}");
        assert!(doc.contains("<p>hello</p>"), "{doc}");
    }

    #[test]
    fn escapes_document_title() {
        let doc = to_html_document("hi", "<b> & \"quoted\" 'single'");
        assert!(
            doc.contains("<title>&lt;b&gt; &amp; &quot;quoted&quot; &#39;single&#39;</title>"),
            "{doc}"
        );
        assert!(!doc.contains("<b>"), "{doc}");
    }

    #[test]
    fn injects_palette_as_css_variables() {
        let palette = HtmlPalette {
            background: "#101418",
            text: "#e8eaed",
            accent: "#8ab4f8",
            code_background: "#202428",
        };
        let doc = to_html_themed("text", "themed", &palette);
        for expected in [
            "--bg: #101418;",
            "--fg: #e8eaed;",
            "--accent: #8ab4f8;",
            "--code-bg: #202428;",
        ] {
            assert!(doc.contains(expected), "missing {expected} in {doc}");
        }
        assert!(doc.contains("<p>text</p>"), "{doc}");
    }

    #[test]
    fn palette_values_cannot_escape_the_style_element() {
        let palette = HtmlPalette {
            background: "red; } </style><script>alert(1)</script>",
            ..HtmlPalette::default()
        };
        let doc = to_html_themed("x", "t", &palette);
        assert!(!doc.contains("<script>"), "{doc}");
        assert!(!doc.contains("</style><script>"), "{doc}");
        assert!(doc.contains("--bg: red"), "{doc}");
    }

    #[test]
    fn escapes_code_blocks() {
        let html = to_html("```html\n<script>alert(\"x\")</script> & <b>\n```");
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(html.contains("&amp;"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
    }

    #[test]
    fn autolinks_gfm_literals() {
        let html = to_html_gfm("Visit www.example.com or https://example.com/a?b=1&c=2.");
        assert!(
            html.contains("<a href=\"http://www.example.com\">www.example.com</a>"),
            "{html}"
        );
        assert!(
            html.contains("<a href=\"https://example.com/a?b=1&amp;c=2\">"),
            "{html}"
        );
    }

    #[test]
    fn autolinks_trim_trailing_punctuation_and_balance_parens() {
        let html = to_html_gfm("See (www.example.com/a(b)), ok.");
        assert!(
            html.contains("<a href=\"http://www.example.com/a(b)\">www.example.com/a(b)</a>"),
            "{html}"
        );
    }

    #[test]
    fn autolinks_emails() {
        let html = to_html_gfm("Mail me@example.com now");
        assert!(
            html.contains("<a href=\"mailto:me@example.com\">me@example.com</a>"),
            "{html}"
        );
    }

    #[test]
    fn autolinks_literals_after_soft_and_hard_breaks() {
        let cases = [
            (
                "line one\nhttps://next-line.example",
                "https://next-line.example",
            ),
            ("line one  \nhttps://hard.example", "https://hard.example"),
            (
                "- line one\n  www.in-list.example",
                "http://www.in-list.example",
            ),
            (
                "> line one\n> mail@quote.example",
                "mailto:mail@quote.example",
            ),
        ];
        for (markdown, href) in cases {
            let html = to_html_gfm(markdown);
            assert!(
                html.contains(&format!("<a href=\"{href}\">")),
                "{markdown:?} rendered as {html}"
            );
        }
        // A literal glued to preceding text in the same text node is still
        // rejected, while an inline code span ends that text node.
        let glued = to_html_gfm("wordhttps://glued.example");
        assert!(!glued.contains("<a "), "{glued}");
        let after_code = to_html_gfm("see `code`www.after-code.example");
        assert!(
            after_code.contains("<a href=\"http://www.after-code.example\">"),
            "{after_code}"
        );
    }

    #[test]
    fn autolinks_literals_inside_table_cells() {
        let markdown = "| https://head.example | b |\n| --- | --- |\n| https://literal.example | www.literal.example |\n| mail@cell.example | https://second-row.example |";
        let html = to_html_gfm(markdown);
        for href in [
            "https://head.example",
            "https://literal.example",
            "http://www.literal.example",
            "mailto:mail@cell.example",
            "https://second-row.example",
        ] {
            assert!(
                html.contains(&format!("<a href=\"{href}\">")),
                "missing {href} in {html}"
            );
        }
        assert!(
            to_html(markdown).contains("<a href=\"https://literal.example\">"),
            "{markdown}"
        );
    }

    #[test]
    fn autolinks_skip_code_and_link_text() {
        let html = to_html_gfm("`www.example.com` [www.example.com](https://target.example)");
        assert!(!html.contains("href=\"http://www.example.com\""), "{html}");
        assert!(
            html.contains("<a href=\"https://target.example\">www.example.com</a>"),
            "{html}"
        );
    }

    #[test]
    fn tagfilters_inline_html() {
        let html = to_html_gfm("a <title> b <script> c");
        assert!(html.contains("&lt;title>"), "{html}");
        assert!(html.contains("&lt;script>"), "{html}");
        assert!(!html.contains("<title>"), "{html}");
    }

    #[test]
    fn tagfilters_html_blocks() {
        let html = to_html_gfm(
            "<strong> <title> <style> <em>\n\n<blockquote>\n  <xmp> is disallowed.  <XMP> is also disallowed.\n</blockquote>\n",
        );
        assert_eq!(
            html,
            "<p><strong> &lt;title> &lt;style> <em></p>\n<blockquote>\n  &lt;xmp> is disallowed.  &lt;XMP> is also disallowed.\n</blockquote>\n"
        );
        assert_eq!(
            to_html_gfm("<script>alert(1)</script>\n"),
            "&lt;script>alert(1)</script>\n"
        );
    }

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("sodamd-export-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const PNG_HEADER: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

    fn slash_path(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn math_callback_renders_images_and_reports_fallbacks() {
        let options = HtmlExportOptions::default();
        let mut render = |tex: &str, _display: bool| {
            (tex != "bad").then(|| HtmlMathImage {
                png: vec![1, 2, 3],
                width_em: 1.5,
                height_em: 1.25,
                depth_em: 0.25,
            })
        };
        let markdown = "Inline $a<b$ and

$$x^2$$

$$bad$$";
        let (doc, report) = to_html_document_with_local_images_options_and_math(
            markdown,
            "Math",
            None,
            &options,
            &mut render,
        );
        assert_eq!(report.math_rendered, 2, "{doc}");
        assert_eq!(report.math_fallbacks, vec!["bad".to_owned()]);
        assert!(doc.contains("class=\"math-formula math-inline\""), "{doc}");
        assert!(doc.contains("alt=\"a&lt;b\""), "{doc}");
        assert!(
            doc.contains("height: 1.250em; vertical-align: -0.250em;"),
            "{doc}"
        );
        assert!(doc.contains("class=\"math-display\""), "{doc}");
        assert!(
            doc.contains("width: 1.500em; max-width: 100%; height: auto;"),
            "{doc}"
        );
        assert!(
            doc.contains("<span class=\"math-fallback\">$$bad$$</span>"),
            "{doc}"
        );
        assert!(doc.contains(".math-display"), "{doc}");
        assert!(doc.contains("data:image/png;base64,AQID"), "{doc}");
    }

    #[test]
    fn without_math_callback_delimiters_stay_text() {
        let options = HtmlExportOptions::default();
        let (doc, report) = to_html_document_with_local_images_and_options(
            "Inline $x$ and $$y$$",
            "Math",
            None,
            &options,
        );
        assert_eq!(report.math_rendered, 0);
        assert!(report.math_fallbacks.is_empty());
        assert!(doc.contains("$x$"), "{doc}");
        assert!(doc.contains("$$y$$"), "{doc}");
        assert!(!doc.contains("math-formula"), "{doc}");
    }

    #[test]
    fn base64_encodes_rfc4648_vectors() {
        for (bytes, encoded) in [
            (&b""[..], ""),
            (&b"f"[..], "Zg=="),
            (&b"fo"[..], "Zm8="),
            (&b"foo"[..], "Zm9v"),
            (&b"foob"[..], "Zm9vYg=="),
            (&b"fooba"[..], "Zm9vYmE="),
            (&b"foobar"[..], "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(bytes), encoded);
        }
    }

    #[test]
    fn embeds_local_png_and_svg_as_data_uris() {
        let dir = TempDir::new("embed");
        dir.write("pixel.png", PNG_HEADER);
        dir.write("diagram.svg", b"<svg></svg>");
        let svg = slash_path(&dir.0.join("diagram.svg"));
        let markdown = format!(
            "{}\n\n![diagram](<{svg}>)\n",
            r#"![pixel & one](pixel.png "title & x")"#
        );
        let (doc, report) = to_html_document_with_local_images(&markdown, "Images", Some(&dir.0));
        assert_eq!(
            report,
            HtmlImageReport {
                embedded: 2,
                missing: Vec::new(),
                ..Default::default()
            },
            "{doc}"
        );
        assert!(doc.starts_with("<!DOCTYPE html>"), "{doc}");
        assert!(doc.contains("@media (prefers-color-scheme: dark)"), "{doc}");
        assert!(
            doc.contains("<img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"pixel &amp; one\" title=\"title &amp; x\" />"),
            "{doc}"
        );
        assert!(
            doc.contains(
                "<img src=\"data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=\" alt=\"diagram\" />"
            ),
            "{doc}"
        );
        assert!(doc.ends_with("</body>\n</html>\n"), "{doc}");
    }

    #[test]
    fn keeps_remote_data_and_protocol_relative_images() {
        let markdown = concat!(
            "![a](https://example.com/a.png?x=1&y=2)\n\n",
            "![b](http://example.com/b.png)\n\n",
            "![c](//cdn.example.com/c.png)\n\n",
            "![d](data:image/png;base64,AAAA)\n",
        );
        let dir = TempDir::new("external");
        let (doc, report) = to_html_document_with_local_images(markdown, "External", Some(&dir.0));
        assert_eq!(report, HtmlImageReport::default(), "{doc}");
        assert!(
            doc.contains("<img src=\"https://example.com/a.png?x=1&amp;y=2\" alt=\"a\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"http://example.com/b.png\" alt=\"b\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"//cdn.example.com/c.png\" alt=\"c\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"data:image/png;base64,AAAA\" alt=\"d\" />"),
            "{doc}"
        );
    }

    #[test]
    fn reports_missing_images_in_order_without_duplicates() {
        let dir = TempDir::new("missing");
        dir.write("ok.png", PNG_HEADER);
        dir.write("notes.txt", b"not an image");
        let markdown = concat!(
            "![first](missing.png)\n\n",
            "![ok](ok.png)\n\n",
            "![again](missing.png)\n\n",
            "![text](notes.txt)\n\n",
            "![other](also-missing.jpg)\n",
        );
        let (doc, report) = to_html_document_with_local_images(markdown, "Missing", Some(&dir.0));
        assert_eq!(report.embedded, 1, "{doc}");
        assert_eq!(
            report.missing,
            vec![
                "missing.png".to_string(),
                "notes.txt".to_string(),
                "also-missing.jpg".to_string(),
            ],
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"ok\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"missing.png\" alt=\"first\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"missing.png\" alt=\"again\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"notes.txt\" alt=\"text\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"also-missing.jpg\" alt=\"other\" />"),
            "{doc}"
        );
    }

    #[test]
    fn relative_images_need_a_base_dir_while_absolute_paths_do_not() {
        let dir = TempDir::new("no-base");
        let absolute = slash_path(&dir.write("absolute.png", PNG_HEADER));
        let markdown = format!("![rel](img/relative.png)\n\n![abs](<{absolute}>)\n");
        let (doc, report) = to_html_document_with_local_images(&markdown, "No base", None);
        assert_eq!(report.embedded, 1, "{doc}");
        assert_eq!(
            report.missing,
            vec!["img/relative.png".to_string()],
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"img/relative.png\" alt=\"rel\" />"),
            "{doc}"
        );
        assert!(
            doc.contains("<img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"abs\" />"),
            "{doc}"
        );
    }

    #[test]
    fn maps_supported_extensions_to_mime_types() {
        let dir = TempDir::new("mimes");
        let cases: &[(&str, &str, &[u8])] = &[
            ("a.png", "image/png", PNG_HEADER),
            ("b.jpg", "image/jpeg", &[0xFF, 0xD8, 0xFF, 0xE0]),
            ("c.JPEG", "image/jpeg", &[0xFF, 0xD8, 0xFF, 0xE0]),
            ("d.gif", "image/gif", b"GIF89a"),
            ("e.webp", "image/webp", b"RIFF\x00\x00\x00\x00WEBP"),
            ("f.bmp", "image/bmp", b"BM\x00\x00"),
            ("g.svg", "image/svg+xml", b"<svg></svg>"),
        ];
        let mut markdown = String::new();
        for (name, _, bytes) in cases {
            dir.write(name, bytes);
            markdown.push_str(&format!("![{name}]({name})\n\n"));
        }
        let (doc, report) = to_html_document_with_local_images(&markdown, "MIME", Some(&dir.0));
        assert_eq!(
            report,
            HtmlImageReport {
                embedded: cases.len(),
                missing: Vec::new(),
                ..Default::default()
            },
            "{doc}"
        );
        for (name, mime, bytes) in cases {
            let encoded = base64_encode(bytes);
            assert!(
                doc.contains(&format!(
                    "<img src=\"data:{mime};base64,{encoded}\" alt=\"{name}\" />"
                )),
                "missing {mime} in {doc}"
            );
        }
    }

    #[test]
    fn rejects_unc_and_network_image_paths() {
        let dir = TempDir::new("unc");
        let markdown = concat!(
            "![unc](<\\\\attacker\\share\\a.png>)\n\n",
            "![proto](//attacker/share/a.png)\n\n",
            "![verbatim](<\\\\?\\UNC\\attacker\\share\\a.png>)\n\n",
            "![file](<file://attacker/share/a.png>)\n",
        );
        let (doc, report) = to_html_document_with_local_images(markdown, "UNC", Some(&dir.0));
        assert_eq!(report.embedded, 0, "{doc}");
        assert!(!doc.contains("src=\"data:"), "{doc}");
    }

    #[test]
    fn rejects_spoofed_non_image_content_with_image_extension() {
        let dir = TempDir::new("spoof");
        dir.write("fake.png", b"root:x:0:0:root:/root:/bin/sh");
        let (doc, report) =
            to_html_document_with_local_images("![fake](fake.png)", "Spoof", Some(&dir.0));
        assert_eq!(report.embedded, 0, "{doc}");
        assert_eq!(report.missing, vec!["fake.png".to_string()], "{doc}");
        assert!(!doc.contains("src=\"data:"), "{doc}");
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_images() {
        let dir = TempDir::new("symlink");
        let target = dir.write("real.png", PNG_HEADER);
        let link = dir.0.join("link.png");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let (doc, report) =
            to_html_document_with_local_images("![link](link.png)", "Symlink", Some(&dir.0));
        assert_eq!(report.embedded, 0, "{doc}");
        assert_eq!(report.missing, vec!["link.png".to_string()], "{doc}");
    }

    #[test]
    fn escapes_preserved_image_destinations_and_alt_text() {
        let markdown = r#"![a & "b"](<pic&"x".png>)"#;
        let (doc, report) = to_html_document_with_local_images(markdown, "Escape", None);
        assert_eq!(report.missing, vec![r#"pic&"x".png"#.to_string()], "{doc}");
        assert!(doc.contains("src=\"pic&amp;%22x%22.png\""), "{doc}");
        // Alt text runs through the shared text pipeline, which already
        // escapes quotes, and the image writer escapes that output again.
        assert!(
            doc.contains("alt=\"a &amp;amp; &amp;quot;b&amp;quot;\""),
            "{doc}"
        );
    }

    #[test]
    fn plain_document_export_keeps_local_image_links() {
        let dir = TempDir::new("plain");
        dir.write("pixel.png", PNG_HEADER);
        let doc = to_html_document("![pixel](pixel.png)", "Plain");
        assert!(
            doc.contains("<img src=\"pixel.png\" alt=\"pixel\" />"),
            "{doc}"
        );
        assert!(!doc.contains("src=\"data:"), "{doc}");
    }

    #[test]
    fn standalone_document_includes_csp_and_neutralizes_xss() {
        let md = concat!(
            "[bad1](javascript:alert(1))\n\n",
            "[bad2](<  JaVaScRiPt:alert(1)>)\n\n",
            "[bad3](<data:text/html,<script>alert(1)</script>>)\n\n",
            "[ok](https://example.com) [anchor](#sec) [rel](other.md)\n\n",
            "<img src=x onerror=alert(1)>\n\n",
            "<svg onload=alert(1)></svg>\n\n",
            "<details><summary>More</summary><u>hi</u> <sup>2</sup></details>\n",
        );
        let csp = "http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data: https: http:; style-src 'unsafe-inline'; font-src data:;\"";
        let docs = [
            to_html_document(md, "XSS"),
            to_html_themed(md, "XSS", &HtmlPalette::default()),
            to_html_document_with_local_images(md, "XSS", None).0,
        ];
        for doc in docs {
            assert!(doc.contains(csp), "missing CSP in {doc}");
            assert!(!doc.contains("href=\"javascript:"), "{doc}");
            assert!(!doc.contains("href=\"JaVaScRiPt:"), "{doc}");
            assert!(!doc.contains("href=\"data:text/html"), "{doc}");
            assert!(doc.contains("href=\"https://example.com\""), "{doc}");
            assert!(doc.contains("href=\"#sec\""), "{doc}");
            assert!(doc.contains("href=\"other.md\""), "{doc}");
            assert!(doc.contains("&lt;img src=x onerror=alert(1)>"), "{doc}");
            assert!(doc.contains("&lt;svg onload=alert(1)>"), "{doc}");
            assert!(
                doc.contains("<details><summary>More</summary><u>hi</u> <sup>2</sup></details>"),
                "{doc}"
            );
        }
    }

    #[test]
    fn raw_html_handlers_and_script_schemes_hidden_from_the_scanner_are_escaped() {
        let md = concat!(
            "<img src=\">\" onerror=alert(1)>\n\n",
            "<a href=\"javascript&colon;alert(2)\">x</a>\n\n",
            "<a href=\"java&#115;cript:alert(3)\">y</a>\n\n",
            "<a href=\"java\tscript:alert(4)\">z</a>\n\n",
            "<img src=x onerror=alert(5)>\n",
        );
        let doc = to_html_document(md, "XSS");
        assert!(doc.contains("&lt;img src=\">\" onerror=alert(1)>"), "{doc}");
        assert!(
            doc.contains("&lt;a href=\"javascript&colon;alert(2)\">"),
            "{doc}"
        );
        assert!(
            doc.contains("&lt;a href=\"java&#115;cript:alert(3)\">"),
            "{doc}"
        );
        assert!(
            doc.contains("&lt;a href=\"java\tscript:alert(4)\">"),
            "{doc}"
        );
        assert!(doc.contains("&lt;img src=x onerror=alert(5)>"), "{doc}");
    }

    #[test]
    fn collapses_directly_nested_strong_emphasis() {
        assert_eq!(to_html_gfm("****foo****"), "<p><strong>foo</strong></p>\n");
        assert_eq!(
            to_html_gfm("__foo, __bar__, baz__"),
            "<p><strong>foo, bar, baz</strong></p>\n"
        );
        // `<em>` stays nested, and a `<strong>` inside an `<em>` inside a
        // `<strong>` is not a direct child and is kept.
        assert_eq!(to_html_gfm("*_foo_*"), "<p><em><em>foo</em></em></p>\n");
        assert_eq!(
            to_html_gfm("**foo *bar **baz**\nbim* bop**"),
            "<p><strong>foo <em>bar <strong>baz</strong>\nbim</em> bop</strong></p>\n"
        );
    }

    #[test]
    fn options_drive_theme_typography_and_width_without_dark_override() {
        let options = HtmlExportOptions {
            theme: HtmlTheme {
                background: "rgb(1, 2, 3)".to_owned(),
                text: "rgb(4, 5, 6)".to_owned(),
                accent: "rgb(7, 8, 9)".to_owned(),
                code_background: "rgb(10, 11, 12)".to_owned(),
            },
            font_size: 18.0,
            line_height: 1.8,
            content_width: 640.0,
            auto_dark: false,
        };
        let (doc, report) =
            to_html_document_with_local_images_and_options("hello", "Options", None, &options);
        assert!(report.missing.is_empty());
        assert!(doc.contains("--bg: rgb(1, 2, 3);"));
        assert!(doc.contains("--fg: rgb(4, 5, 6);"));
        assert!(doc.contains("--accent: rgb(7, 8, 9);"));
        assert!(doc.contains("--code-bg: rgb(10, 11, 12);"));
        assert!(doc.contains("font-size: 18.0px;"));
        assert!(doc.contains("line-height: 1.80;"));
        assert!(doc.contains("max-width: 640px;"));
        assert!(!doc.contains("prefers-color-scheme"));
    }

    #[test]
    #[ignore = "manual release benchmark"]
    fn bench_html_export_punctuation_heavy() {
        fn bench(label: &str, md: &str) {
            let _ = std::hint::black_box(to_html(md));
            let mut samples_us = Vec::with_capacity(5);
            for _ in 0..5 {
                let start = std::time::Instant::now();
                let _ = std::hint::black_box(to_html(md));
                samples_us.push(start.elapsed().as_micros());
            }
            samples_us.sort_unstable();
            println!(
                "{label}: median={} us [min={}, max={}]",
                samples_us[2], samples_us[0], samples_us[4]
            );
        }

        let stars = "a*".repeat(15_000);
        let underscores = "a_".repeat(15_000);
        bench("html_export_stars_30kb", &stars);
        bench("html_export_underscores_30kb", &underscores);
    }
}
