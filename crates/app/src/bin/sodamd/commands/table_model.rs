//! Byte-accurate source ranges for GFM tables.
//!
//! Row and cell ranges are relative to the whole document. Line ranges exclude
//! the line ending, while a table's range includes its final line ending when
//! present. Pipes inside code spans still need escaping in GFM, so only a
//! backslash-escaped pipe is treated as a cell separator.

use std::ops::Range;

pub use super::ColumnAlign;

/// One parsed row; row ranges exclude the CRLF/LF line ending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub range: Range<usize>,
    pub cells: Vec<TableCell>,
}

/// A cell's raw span and its trimmed content span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCell {
    /// The cell between its delimiters, including surrounding padding.
    pub range: Range<usize>,
    /// The trimmed content, always a valid char boundary range. An empty cell
    /// has a zero-width range at the end of its leading whitespace.
    pub content: Range<usize>,
}

/// A complete header, delimiter and contiguous pipe-bearing body rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableBlock {
    /// From the first header byte through the final row's line ending.
    pub range: Range<usize>,
    pub header: TableRow,
    pub delimiter: TableRow,
    /// Body row zero is source row index 2.
    pub body: Vec<TableRow>,
    /// Delimiter alignments, in header column order; `None` means default.
    pub alignments: Vec<Option<ColumnAlign>>,
}

impl TableBlock {
    /// The number of columns declared by the header and delimiter.
    pub fn column_count(&self) -> usize {
        self.alignments.len()
    }

    /// Source row `0` is the header, `1` the delimiter and `2..` the body.
    pub fn row(&self, row: usize) -> Option<&TableRow> {
        match row {
            0 => Some(&self.header),
            1 => Some(&self.delimiter),
            _ => self.body.get(row - 2),
        }
    }

    /// All editable cells as `(source row, column, cell)`, skipping the
    /// delimiter row. Ragged body rows enumerate only the cells present.
    pub fn editable_cells(&self) -> impl Iterator<Item = (usize, usize, &TableCell)> + '_ {
        let header = self
            .header
            .cells
            .iter()
            .enumerate()
            .map(|(col, cell)| (0, col, cell));
        let body = self.body.iter().enumerate().flat_map(|(row, line)| {
            line.cells
                .iter()
                .enumerate()
                .map(move |(col, cell)| (row + 2, col, cell))
        });
        header.chain(body)
    }
}

/// Identifies an editable cell by table and source row/column indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellLocation {
    pub table: usize,
    /// `0` is the header and `2` is the first body row.
    pub row: usize,
    pub col: usize,
}

/// Finds all structurally valid tables outside fenced and indented code.
pub fn tables(text: &str) -> Vec<TableBlock> {
    let lines = source_lines(text);
    let mut blocks = Vec::new();
    let mut index = 0;
    let mut fence: Option<(u8, usize)> = None;
    let mut paragraph_open = false;

    while index < lines.len() {
        let line = &lines[index];
        let source = &text[line.start..line.end];
        let (prefix, _) = row_content_start(source);
        let content = &source[prefix..];

        if track_fence(&mut fence, content) {
            paragraph_open = false;
            index += 1;
            continue;
        }
        if fence.is_some() {
            index += 1;
            continue;
        }
        if content.trim().is_empty() || atx_heading_row(content) {
            paragraph_open = false;
            index += 1;
            continue;
        }

        let Some((header, delimiter, alignments, container_indent)) =
            parse_table_head(text, &lines, index, paragraph_open)
        else {
            paragraph_open = true;
            index += 1;
            continue;
        };
        let (body, last) = collect_body_rows(text, &lines, index, container_indent);

        blocks.push(TableBlock {
            range: line.start..lines[last].next,
            header,
            delimiter,
            body,
            alignments,
        });
        paragraph_open = false;
        index = last + 1;
    }

    blocks
}

/// Updates the open fence state for a fence-marker line. Returns `false` when
/// `content` is not a fence marker at all.
fn track_fence(fence: &mut Option<(u8, usize)>, content: &str) -> bool {
    let Some((byte, length)) = fence_marker(content) else {
        return false;
    };
    match *fence {
        None => *fence = Some((byte, length)),
        Some((open, width))
            if byte == open && length >= width && fence_close_has_only_space(content, length) =>
        {
            *fence = None;
        }
        Some(_) => {}
    }
    true
}

/// Parses the header and delimiter rows starting at `index` and validates the
/// delimiter alignments. Returns the rows, alignments and header container
/// indent, or `None` when the lines do not form a valid table head.
fn parse_table_head(
    text: &str,
    lines: &[SourceLine],
    index: usize,
    paragraph_open: bool,
) -> Option<(TableRow, TableRow, Vec<Option<ColumnAlign>>, usize)> {
    let line = &lines[index];
    let (header, heavy, list_header, prefix_len) = parse_row_meta(text, line, 0, true)?;
    let container_indent = if list_header { prefix_len } else { 0 };
    let delimiter_line = lines.get(index + 1)?;
    let delimiter =
        parse_row_meta(text, delimiter_line, container_indent, true).map(|meta| meta.0)?;
    let alignments = delimiter_alignments(text, &delimiter)?;
    if alignments.len() != header.cells.len() || (!heavy && paragraph_open) {
        return None;
    }
    Some((header, delimiter, alignments, container_indent))
}

/// Whether a line at `container_indent` cannot continue a table body.
fn breaks_table_body(source: &str, container_indent: usize) -> bool {
    if source.starts_with('\t') {
        return true;
    }
    let leading = source.bytes().take_while(|byte| *byte == b' ').count();
    if leading < container_indent {
        return true;
    }
    let inner = &source[container_indent..];
    let inner_indent = inner.bytes().take_while(|byte| *byte == b' ').count();
    if inner_indent >= 4 || inner.starts_with('\t') {
        return true;
    }
    let (prefix, list_marker) = row_content_start(inner);
    let content = &inner[prefix..];
    fence_marker(content).is_some()
        || starts_block_quote(inner)
        || list_marker
        || atx_heading_row(content)
        || thematic_break_row(content)
        || content.trim().is_empty()
}

/// Collects contiguous body rows after the delimiter and returns them with
/// the index of the last table line.
fn collect_body_rows(
    text: &str,
    lines: &[SourceLine],
    index: usize,
    container_indent: usize,
) -> (Vec<TableRow>, usize) {
    let mut body = Vec::new();
    let mut last = index + 1;
    let mut next = index + 2;
    while next < lines.len() {
        let candidate = &lines[next];
        let source = &text[candidate.start..candidate.end];
        if breaks_table_body(source, container_indent) {
            break;
        }
        let Some(row) = parse_row_meta(text, candidate, container_indent, false).map(|meta| meta.0)
        else {
            break;
        };
        body.push(row);
        last = next;
        next += 1;
    }
    (body, last)
}

/// Locates an editable cell at a document byte offset, including padding and
/// the raw end boundary. Delimiter cells, line endings and bytes outside cell
/// ranges return `None`.
pub fn locate_cell(text: &str, byte: usize) -> Option<CellLocation> {
    if byte > text.len() || !text.is_char_boundary(byte) {
        return None;
    }
    for (table, block) in tables(text).iter().enumerate() {
        for (row, col, cell) in block.editable_cells() {
            if cell.range.start <= byte && byte <= cell.range.end {
                return Some(CellLocation { table, row, col });
            }
        }
    }
    None
}

/// Escapes unescaped pipes and converts CR/LF newlines to `<br>`.
///
/// Existing `\|` sequences are preserved; an even backslash run means the
/// following pipe is not yet escaped and receives one additional backslash.
pub fn escape_cell_input(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek().is_some_and(|(_, next)| *next == '\n') {
                    chars.next();
                }
                out.push_str("<br>");
            }
            '\n' => out.push_str("<br>"),
            '|' => {
                if !pipe_is_escaped(raw, index) {
                    out.push('\\');
                }
                out.push('|');
            }
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct SourceLine {
    start: usize,
    end: usize,
    next: usize,
}

fn source_lines(text: &str) -> Vec<SourceLine> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        if byte != b'\n' {
            continue;
        }
        let end = if index > start && text.as_bytes()[index - 1] == b'\r' {
            index - 1
        } else {
            index
        };
        lines.push(SourceLine {
            start,
            end,
            next: index + 1,
        });
        start = index + 1;
    }
    lines.push(SourceLine {
        start,
        end: text.len(),
        next: text.len(),
    });
    lines
}

/// Byte offset where a row's cell content begins after its leading indentation
/// (up to three spaces) and list marker, plus whether a list marker was seen.
pub(super) fn row_content_start(line: &str) -> (usize, bool) {
    let indent = line.bytes().take_while(|byte| *byte == b' ').count();
    if indent > 3 || line.starts_with('\t') {
        return (0, false);
    }
    let after = &line[indent..];
    if let Some(rest) = strip_list_marker(after) {
        return (line.len() - rest.len(), true);
    }
    (indent, false)
}

fn strip_list_marker(rest: &str) -> Option<&str> {
    let bytes = rest.as_bytes();
    let marker_len = match bytes.first()? {
        b'-' | b'*' | b'+' => 1,
        b'0'..=b'9' => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if digits == 0 || digits > 9 || !matches!(bytes.get(digits), Some(b'.' | b')')) {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    let after = rest.get(marker_len..)?;
    let after = after
        .strip_prefix(' ')
        .or_else(|| after.strip_prefix('\t'))?;
    Some(after)
}

fn atx_heading_row(content: &str) -> bool {
    let trimmed = content.trim_start_matches([' ', '\t']);
    let hashes = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    (1..=6).contains(&hashes)
        && trimmed[hashes..]
            .bytes()
            .next()
            .is_none_or(|byte| matches!(byte, b' ' | b'\t'))
}

fn thematic_break_row(content: &str) -> bool {
    let trimmed = content.trim_end();
    for marker in ['*', '-', '_'] {
        let mut count = 0usize;
        let mut only_marker = true;
        for ch in trimmed.chars() {
            if ch == marker {
                count += 1;
            } else if !matches!(ch, ' ' | '\t') {
                only_marker = false;
                break;
            }
        }
        if only_marker && count >= 3 {
            return true;
        }
    }
    false
}

fn row_content<'a>(
    text: &'a str,
    line: &SourceLine,
    container_indent: usize,
) -> Option<(&'a str, usize, bool)> {
    let source = &text[line.start..line.end];
    if source.starts_with('\t') {
        return None;
    }
    let leading = source.bytes().take_while(|byte| *byte == b' ').count();
    if leading < container_indent {
        return None;
    }
    let inner = &source[container_indent..];
    let inner_indent = inner.bytes().take_while(|byte| *byte == b' ').count();
    if inner_indent >= 4 || inner.starts_with('\t') {
        return None;
    }
    let (prefix, list_marker) = row_content_start(inner);
    let content = &inner[prefix..];
    if atx_heading_row(content) {
        return None;
    }
    Some((content, container_indent + prefix, list_marker))
}

fn unescaped_pipes(content: &str) -> Vec<usize> {
    content
        .char_indices()
        .filter(|(index, ch)| *ch == '|' && !pipe_is_escaped(content, *index))
        .map(|(index, _)| index)
        .collect()
}

fn split_row_cells(
    text: &str,
    line: &SourceLine,
    base: usize,
    pipes: &[usize],
    leading_outer: bool,
    trailing_outer: bool,
) -> Vec<TableCell> {
    let first_separator = usize::from(leading_outer);
    let last_separator = if trailing_outer {
        pipes.len().saturating_sub(1)
    } else {
        pipes.len()
    };
    let mut cells = Vec::new();
    let mut content_start = if leading_outer {
        base + pipes[0] + 1
    } else {
        base
    };
    for separator in &pipes[first_separator..last_separator] {
        let end = base + *separator;
        cells.push(cell_at(text, content_start, end));
        content_start = end + 1;
    }
    let final_end = if trailing_outer && pipes.len() > first_separator {
        base + pipes[pipes.len() - 1]
    } else {
        line.end
    };
    cells.push(cell_at(text, content_start, final_end));
    cells
}

fn parse_row_meta(
    text: &str,
    line: &SourceLine,
    container_indent: usize,
    require_pipe: bool,
) -> Option<(TableRow, bool, bool, usize)> {
    let (content, prefix, list_marker) = row_content(text, line, container_indent)?;
    let pipes = unescaped_pipes(content);
    let base = line.start + prefix;
    if pipes.is_empty() {
        if require_pipe || content.trim().is_empty() {
            return None;
        }
        return Some((
            TableRow {
                range: line.start..line.end,
                cells: vec![cell_at(text, base, line.end)],
            },
            false,
            list_marker,
            prefix,
        ));
    }
    let heavy = content.trim_start().starts_with('|');
    let leading_outer = pipes
        .first()
        .is_some_and(|pipe| content[..*pipe].trim().is_empty());
    let trailing_outer = pipes
        .last()
        .is_some_and(|pipe| content[*pipe + 1..].trim().is_empty());
    if pipes.len() == 1 && leading_outer && trailing_outer {
        return None;
    }
    let cells = split_row_cells(text, line, base, &pipes, leading_outer, trailing_outer);

    Some((
        TableRow {
            range: line.start..line.end,
            cells,
        },
        heavy,
        list_marker,
        prefix,
    ))
}

fn cell_at(text: &str, start: usize, end: usize) -> TableCell {
    let raw = &text[start..end];
    let trimmed = raw.trim();
    let leading = raw.len() - raw.trim_start().len();
    let content_start = start + leading;
    let content_end = content_start + trimmed.len();
    TableCell {
        range: start..end,
        content: content_start..content_end,
    }
}

fn pipe_is_escaped(source: &str, pipe: usize) -> bool {
    source[..pipe]
        .bytes()
        .rev()
        .take_while(|byte| *byte == b'\\')
        .count()
        % 2
        == 1
}

fn delimiter_alignments(text: &str, row: &TableRow) -> Option<Vec<Option<ColumnAlign>>> {
    row.cells
        .iter()
        .map(|cell| {
            let marker = &text[cell.content.clone()];
            let left = marker.starts_with(':');
            let right = marker.ends_with(':');
            let hyphens = marker.strip_prefix(':').unwrap_or(marker);
            let hyphens = hyphens.strip_suffix(':').unwrap_or(hyphens);
            if hyphens.is_empty() || !hyphens.bytes().all(|byte| byte == b'-') {
                return None;
            }
            let alignment = match (left, right) {
                (true, true) => Some(ColumnAlign::Center),
                (true, false) => Some(ColumnAlign::Left),
                (false, true) => Some(ColumnAlign::Right),
                (false, false) => None,
            };
            Some(alignment)
        })
        .collect()
}

fn starts_block_quote(line: &str) -> bool {
    let indent = line.bytes().take_while(|byte| *byte == b' ').count();
    indent <= 3 && line[indent..].starts_with('>')
}

fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let indent = line.bytes().take_while(|byte| *byte == b' ').count();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let byte = *rest.as_bytes().first()?;
    if !matches!(byte, b'`' | b'~') {
        return None;
    }
    let length = rest.bytes().take_while(|next| *next == byte).count();
    (length >= 3).then_some((byte, length))
}

fn fence_close_has_only_space(line: &str, length: usize) -> bool {
    let indent = line.bytes().take_while(|byte| *byte == b' ').count();
    line[indent + length..]
        .bytes()
        .all(|byte| matches!(byte, b' ' | b'\t'))
}

#[cfg(test)]
mod tests {
    use super::{CellLocation, ColumnAlign, escape_cell_input, locate_cell, tables};
    fn cell_values<'a>(text: &'a str, row: &super::TableRow) -> Vec<&'a str> {
        row.cells
            .iter()
            .map(|cell| &text[cell.content.clone()])
            .collect()
    }

    #[test]
    fn parses_a_table_with_global_ranges_alignment_and_editable_cells() {
        let text = "before\n| 姓名 | 年龄 |\n| :--- | ---: |\n| 张三 | 20 |\nafter\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 1);
        let block = &blocks[0];
        let start = text.find('|').unwrap();
        assert_eq!(block.range, start..text.len());
        assert!(text[block.range.clone()].ends_with('\n'));
        assert_eq!(block.column_count(), 2);
        assert_eq!(
            block.alignments,
            vec![Some(ColumnAlign::Left), Some(ColumnAlign::Right)]
        );
        assert_eq!(cell_values(text, &block.header), ["姓名", "年龄"]);
        assert_eq!(cell_values(text, &block.body[0]), ["张三", "20"]);
        assert_eq!(cell_values(text, &block.body[1]), ["after"]);

        let name = &block.header.cells[0];
        let name_start = text.find("姓名").unwrap();
        assert_eq!(name.content, name_start..name_start + "姓名".len());
        assert_eq!(&text[name.range.clone()], " 姓名 ");

        let locations: Vec<_> = block
            .editable_cells()
            .map(|(row, col, _)| (row, col))
            .collect();
        assert_eq!(locations, [(0, 0), (0, 1), (2, 0), (2, 1), (3, 0)]);
    }

    #[test]
    fn omitted_outer_pipes_and_escaped_pipes_do_not_split_cells() {
        let text = "a | `b\\|c` | d\\|e\n--- | --- | ---\n1 | 2 | 3\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 1);
        let block = &blocks[0];
        assert_eq!(cell_values(text, &block.header), ["a", "`b\\|c`", "d\\|e"]);
        assert_eq!(cell_values(text, &block.body[0]), ["1", "2", "3"]);

        let trailing_only = "a|\n---|\nb|\n";
        let block = &tables(trailing_only)[0];
        assert_eq!(cell_values(trailing_only, &block.header), ["a"]);
        assert_eq!(cell_values(trailing_only, &block.body[0]), ["b"]);

        // GFM requires the pipe in inline code to be escaped too.
        let code_pipe = "| `a|b` | c |\n| --- | --- | --- |\n";
        let block = &tables(code_pipe)[0];
        assert_eq!(block.header.cells.len(), 3);
    }

    #[test]
    fn handles_crlf_chinese_and_locate_without_touching_the_delimiter() {
        let text = "| 一 | 二 |\r\n| --- | :---: |\r\n| 三 | 四 |\r\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 1);
        let block = &blocks[0];
        assert_eq!(block.range, 0..text.len());
        assert_eq!(block.alignments[1], Some(ColumnAlign::Center));
        let cell = &block.body[0].cells[0];
        assert_eq!(&text[cell.content.clone()], "三");
        assert_eq!(
            locate_cell(text, cell.content.start),
            Some(CellLocation {
                table: 0,
                row: 2,
                col: 0
            })
        );
        assert_eq!(
            locate_cell(text, block.delimiter.cells[0].content.start),
            None
        );
        assert_eq!(locate_cell(text, text.len() + 1), None);
        for byte in 0..text.len() {
            let _ = locate_cell(text, byte);
        }
    }

    #[test]
    fn empty_cells_have_a_valid_zero_width_content_range() {
        let text = "|  | a |\n| --- | --- |\n|  | b |\n";
        let block = &tables(text)[0];
        for (_, _, cell) in block.editable_cells().filter(|(_, col, _)| *col == 0) {
            assert_eq!(cell.content.start, cell.content.end);
            assert_eq!(cell.content.end, cell.range.end);
        }
    }

    #[test]
    fn escapes_only_unescaped_pipes_and_normalizes_newlines() {
        assert_eq!(
            escape_cell_input("a|b \\|c\nd\r\ne\rf"),
            "a\\|b \\|c<br>d<br>e<br>f"
        );
        assert_eq!(escape_cell_input(r"a\\|b"), r"a\\\|b");
        let once = escape_cell_input("a|b");
        assert_eq!(escape_cell_input(&once), once);
    }

    #[test]
    fn rejects_malformed_and_fenced_tables_but_keeps_ragged_body_cells() {
        let malformed = [
            "| a | b |\n| --- |\n",
            "| a | b |\n| --- | :-- x |\n",
            "```\n| a |\n| --- |\n```\n",
            "    | a |\n    | --- |\n",
        ];
        for text in malformed {
            assert!(tables(text).is_empty(), "unexpected table in {text:?}");
        }

        let text = "| a | b |\n| --- | --- |\n| c |\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].body[0].cells.len(), 1);
    }

    #[test]
    fn degenerate_pipe_rows_and_invalid_colons_never_panic() {
        for text in ["|", "||", "|||", "| |", "a||b\n---|---\n"] {
            let blocks = tables(text);
            for block in blocks {
                let rows = std::iter::once(block.header)
                    .chain(std::iter::once(block.delimiter))
                    .chain(block.body);
                for row in rows {
                    for cell in row.cells {
                        assert!(cell.content.start <= cell.content.end);
                        assert!(text.is_char_boundary(cell.content.start));
                        assert!(text.is_char_boundary(cell.content.end));
                        assert_eq!(&text[cell.content], text[cell.range].trim());
                    }
                }
            }
            for byte in 0..=text.len() {
                let _ = locate_cell(text, byte);
            }
        }
        assert!(tables("| a | b |\n| ::--- | --- |\n").is_empty());
        assert!(tables("| a | b |\n| ---:: | --- |\n").is_empty());
    }

    #[test]
    fn list_item_table_header_keeps_its_marker_outside_cells() {
        let text = "- a | b\n  | --- | --- |\n  | 1 | 2 |\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 1);
        let block = &blocks[0];
        assert_eq!(cell_values(text, &block.header), ["a", "b"]);
        assert_eq!(cell_values(text, &block.body[0]), ["1", "2"]);
        assert_eq!(&text[block.header.cells[0].range.clone()], "a ");
        assert!(block.header.cells[0].content.start >= "- ".len());
    }

    #[test]
    fn pipe_free_body_rows_are_single_cell_rows() {
        let text = "| a | b |\n| --- | --- |\nplain row\n| e | f |\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 1);
        let block = &blocks[0];
        assert_eq!(cell_values(text, &block.body[0]), ["plain row"]);
        assert_eq!(cell_values(text, &block.body[1]), ["e", "f"]);
    }

    #[test]
    fn list_item_table_accepts_deeper_body_indentation() {
        let text = "- | a | b | c | d |\n  | --- | --- | --- | --- |\n  | 1 | 2 | 3 | 4 |\n    | 5 | 6 | 7 | 8 |\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 1);
        let block = &blocks[0];
        assert_eq!(block.header.cells.len(), 4);
        assert_eq!(block.body.len(), 2);
        assert_eq!(cell_values(text, &block.body[1]), ["5", "6", "7", "8"]);
    }

    #[test]
    fn list_item_table_needs_an_indented_delimiter() {
        assert!(tables("- a | b\n| --- | --- |\n| 1 | 2 |\n").is_empty());
        assert!(!tables("- a | b\n  | --- | --- |\n  | 1 | 2 |\n").is_empty());
    }

    #[test]
    fn light_header_does_not_interrupt_a_paragraph_but_heavy_does() {
        assert!(tables("paragraph\na | b\n--- | ---\n").is_empty());
        assert_eq!(tables("paragraph\n| a | b |\n| --- | --- |\n").len(), 1);
        assert_eq!(tables("paragraph\n\na | b\n--- | ---\n").len(), 1);
    }

    #[test]
    fn heading_lines_are_never_table_headers() {
        assert!(tables("# Heading | x\n| --- | --- |\n").is_empty());
        assert!(tables("- # Heading | x\n  | --- | --- |\n").is_empty());
    }

    #[test]
    fn indexes_multiple_tables_for_block_and_cell_lookup() {
        let text = "| a |\n| --- |\n\n| b |\n| --- |\n";
        let blocks = tables(text);
        assert_eq!(blocks.len(), 2);
        let b = blocks[1].header.cells[0].content.start;
        assert_eq!(
            locate_cell(text, b),
            Some(CellLocation {
                table: 1,
                row: 0,
                col: 0
            })
        );
    }
}
