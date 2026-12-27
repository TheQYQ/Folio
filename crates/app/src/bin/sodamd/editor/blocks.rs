//! Spike prototype: top-level block ranges for the universal block view.
//!
//! The ranges cover the whole document in order, without gaps or overlap.
//! Gaps between parser blocks (blank lines) attach to the preceding block, and
//! front matter, tables and multi-line display math are kept whole even when
//! the Markdown parser would split them into smaller events.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser};

/// Splits `text` into ordered, gapless, non-overlapping top-level blocks.
///
/// This is the Phase 3 spike artifact; the virtual block view will consume it
/// once cross-block selection is validated.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn blocks(text: &str) -> Vec<Range<usize>> {
    if text.is_empty() {
        return Vec::new();
    }
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    let mut intervals = parser_spans(text, options);
    let tables: Vec<Range<usize>> = crate::commands::table_model::tables(text)
        .into_iter()
        .map(|table| table.range)
        .collect();
    let front_matter = front_matter_range(text);
    let math = display_math_ranges(text, front_matter.as_ref(), &tables);
    intervals.extend(tables);
    intervals.extend(front_matter);
    intervals.extend(math);
    intervals.retain(|range| range.start < range.end && range.end <= text.len());
    intervals.sort_by_key(|range| (range.start, range.end));

    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in intervals {
        if let Some(last) = merged.last_mut()
            && range.start < last.end
        {
            if range.end > last.end {
                last.end = range.end;
            }
        } else {
            merged.push(range);
        }
    }

    if let Some(first) = merged.first_mut() {
        first.start = 0;
    }

    let mut blocks: Vec<Range<usize>> = Vec::new();
    let mut cursor = 0usize;
    for range in merged {
        let start = range.start.max(cursor);
        if start >= text.len() {
            break;
        }
        let end = range.end.min(text.len());
        if start > cursor {
            if let Some(last) = blocks.last_mut() {
                last.end = start;
            } else {
                blocks.push(cursor..start);
            }
        }
        if end > start {
            blocks.push(start..end);
            cursor = end;
        }
    }
    if cursor < text.len() {
        if let Some(last) = blocks.last_mut() {
            last.end = text.len();
        } else {
            blocks.push(cursor..text.len());
        }
    }
    blocks
}

fn parser_spans(text: &str, options: Options) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(_) => {
                if depth == 0 {
                    start = Some(range.start);
                }
                depth += 1;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0
                    && let Some(block_start) = start.take()
                    && range.end > block_start
                {
                    spans.push(block_start..range.end);
                }
            }
            _ => {
                if depth == 0 && range.start < range.end {
                    spans.push(range);
                }
            }
        }
    }
    spans
}

fn front_matter_range(text: &str) -> Option<Range<usize>> {
    let first_end = text.find('\n').map_or(text.len(), |at| at + 1);
    if text[..first_end].trim_end_matches(['\r', '\n']) != "---" {
        return None;
    }
    let mut offset = first_end;
    while offset < text.len() {
        let line_end = text[offset..]
            .find('\n')
            .map_or(text.len(), |at| offset + at + 1);
        let line = text[offset..line_end].trim_end_matches(['\r', '\n']);
        offset = line_end;
        if line == "---" || line == "..." {
            return Some(0..offset);
        }
    }
    None
}

fn display_math_ranges(
    text: &str,
    front_matter: Option<&Range<usize>>,
    tables: &[Range<usize>],
) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut offset = 0;
    while offset < text.len() {
        let end = text[offset..]
            .find('\n')
            .map_or(text.len(), |at| offset + at + 1);
        lines.push((offset, end, &text[offset..end]));
        offset = end;
    }
    let protected = |at: usize| {
        front_matter.is_some_and(|range| range.contains(&at))
            || tables.iter().any(|range| range.contains(&at))
    };
    let mut ranges = Vec::new();
    let mut in_fence: Option<char> = None;
    let mut index = 0;
    while index < lines.len() {
        let (start, _end, line) = lines[index];
        let line = line.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim_start();
        if protected(start) {
            index += 1;
            continue;
        }
        if let Some(fence) = in_fence {
            if trimmed.starts_with(&fence.to_string().repeat(3)) {
                in_fence = None;
            }
            index += 1;
            continue;
        }
        if trimmed.starts_with("```") {
            in_fence = Some('`');
            index += 1;
            continue;
        }
        if trimmed.starts_with("~~~") {
            in_fence = Some('~');
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("$$")
            && rest.trim_end().is_empty()
        {
            let mut close = index + 1;
            while close < lines.len() {
                let (close_start, close_end, close_line) = lines[close];
                if protected(close_start) {
                    close += 1;
                    continue;
                }
                if close_line.trim().starts_with("$$") {
                    ranges.push(start..close_end.min(text.len()));
                    index = close;
                    break;
                }
                close += 1;
            }
        }
        index += 1;
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::blocks;
    use std::ops::Range;

    fn assert_cover(text: &str, blocks: &[Range<usize>]) {
        if text.is_empty() {
            assert!(blocks.is_empty());
            return;
        }
        let mut at = 0;
        for range in blocks {
            assert_eq!(range.start, at, "gap or overlap in {blocks:?} for {text:?}");
            assert!(range.end > range.start, "empty block in {blocks:?}");
            at = range.end;
        }
        assert_eq!(at, text.len(), "blocks do not cover {text:?}: {blocks:?}");
    }

    fn contains_boundary(blocks: &[Range<usize>], range: &Range<usize>) -> bool {
        blocks
            .iter()
            .any(|block| block.start > range.start && block.start < range.end)
    }

    #[test]
    fn empty_and_crlf_documents_are_covered() {
        assert!(blocks("").is_empty());
        let whitespace = " \n\n";
        let ranges = blocks(whitespace);
        assert_cover(whitespace, &ranges);
        assert_eq!(ranges, vec![0..whitespace.len()]);

        let crlf = "first\r\n\r\nsecond\r\n";
        let ranges = blocks(crlf);
        assert_cover(crlf, &ranges);
        assert_eq!(ranges.len(), 2, "{ranges:?}");
    }

    #[test]
    fn paragraphs_are_separate_blocks_without_gaps() {
        let text = "first\n\nsecond\n\nthird\n";
        let blocks = blocks(text);
        assert_cover(text, &blocks);
        assert_eq!(blocks.len(), 3, "{blocks:?}");
    }

    #[test]
    fn fenced_code_stays_one_block() {
        let text = "before\n\n```rust\nfn main() {}\n\n// still code\n```\n\nafter\n";
        let blocks = blocks(text);
        assert_cover(text, &blocks);
        let code_start = text.find("```rust").unwrap();
        let code_end = text.rfind("```").unwrap() + 3;
        assert!(
            !contains_boundary(&blocks, &(code_start..code_end)),
            "{blocks:?}"
        );
    }

    #[test]
    fn front_matter_stays_one_block() {
        let text = "---\ntitle: Demo\n---\n\n# Heading\n\nbody\n";
        let blocks = blocks(text);
        assert_cover(text, &blocks);
        assert!(
            !contains_boundary(&blocks, &(0..text.find("# Heading").unwrap())),
            "{blocks:?}"
        );
    }

    #[test]
    fn table_and_surrounding_paragraphs_stay_whole() {
        let text = "intro\n\n| A | B |\n| - | - |\n| 1 | 2 |\n\noutro\n";
        let blocks = blocks(text);
        assert_cover(text, &blocks);
        let table_start = text.find("| A").unwrap();
        let table_end = text.find("\n\noutro").unwrap();
        assert!(
            !contains_boundary(&blocks, &(table_start..table_end)),
            "{blocks:?}"
        );
    }

    #[test]
    fn multiline_math_with_blank_lines_stays_one_block() {
        let text = "alpha\n\n$$\nx = 1\n\ny = 2\n$$\n\nbeta\n";
        let blocks = blocks(text);
        assert_cover(text, &blocks);
        let math_start = text.find("$$").unwrap();
        let math_end = text.find("$$\n\nbeta").unwrap() + 2;
        assert!(
            !contains_boundary(&blocks, &(math_start..math_end)),
            "{blocks:?}"
        );
    }

    #[test]
    fn lists_stay_one_block_and_following_paragraph_is_separate() {
        let text = "- one\n- two\n\nparagraph\n";
        let blocks = blocks(text);
        assert_cover(text, &blocks);
        let list_end = text.find("paragraph").unwrap();
        assert!(!contains_boundary(&blocks, &(0..list_end)), "{blocks:?}");
    }
}
