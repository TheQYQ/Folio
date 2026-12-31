//! Whole-file literal replacement with Unicode case folding.
//!
//! Matching is case-insensitive without locale rules: every character is
//! lowercased with `char::to_lowercase` and the resulting strings are compared
//! byte for byte. Matches are non-overlapping and always expand to whole
//! original characters. Replacement inserts the replacement text verbatim.
//!
//! Files are written atomically, only after the on-disk bytes still match the
//! fingerprint captured when the preview was produced. Originals are backed up
//! before the first write so a replacement can be undone.

use std::fs;
use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::encoding::{decode_file, encode_text, unencodable};
use crate::io::atomic_write;

static BACKUP_COUNTER: AtomicU64 = AtomicU64::new(0);
const MANIFEST_FILE: &str = "manifest.tsv";

/// A single match as shown in the results preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchPreview {
    /// Zero-based line number of the match start.
    pub line: usize,
    /// The full line containing the match start, without its line terminator.
    pub before: String,
    /// Byte offset of the match start within `before`.
    pub rel_start: usize,
    /// Byte offset of the match end within `before`.
    pub rel_end: usize,
}

impl MatchPreview {
    /// Returns `before` with the matched span replaced by `replacement`.
    pub fn after(&self, replacement: &str) -> String {
        let start = self.rel_start.min(self.before.len());
        let end = self.rel_end.min(self.before.len()).max(start);
        let mut out = String::with_capacity(self.before.len() - (end - start) + replacement.len());
        out.push_str(&self.before[..start]);
        out.push_str(replacement);
        out.push_str(&self.before[end..]);
        out
    }
}

/// Result of scanning one file for a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileScan {
    /// The scanned file.
    pub path: PathBuf,
    /// Fingerprint of the bytes that were scanned.
    pub fingerprint: u128,
    /// Matches in document order (at most the requested preview limit).
    pub matches: Vec<MatchPreview>,
    /// Whether more matches existed beyond the preview limit.
    pub truncated: bool,
}

/// Record of one replaced file, sufficient to undo the replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupEntry {
    /// Original file path.
    pub path: PathBuf,
    /// Backup file holding the original bytes.
    pub backup_path: PathBuf,
    /// Unix timestamp (seconds) when the replacement happened.
    pub at_unix_secs: u64,
    /// Fingerprint of the original bytes.
    pub original_fingerprint: u128,
    /// Fingerprint of the bytes written by the replacement.
    pub replaced_fingerprint: u128,
    /// Number of matches replaced.
    pub replaced_matches: usize,
}

/// Why a replacement or undo could not be performed.
#[derive(Debug)]
pub enum ReplaceError {
    /// The file changed since the scan/preview was produced.
    Conflict,
    /// The replacement text cannot be represented in the file's encoding.
    Unencodable,
    /// The original bytes do not round-trip through the detected encoding.
    UnsafeEncoding,
    /// The backup could not be written; the original file was not modified.
    Backup(io::Error),
    /// Writing, reading or removing a file failed.
    Io(io::Error),
    /// The selected match indices did not match the current scan.
    InvalidSelection,
}

impl std::fmt::Display for ReplaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Conflict => write!(f, "file changed on disk"),
            Self::Unencodable => write!(f, "replacement cannot be encoded in the file's encoding"),
            Self::UnsafeEncoding => write!(f, "file encoding does not round-trip safely"),
            Self::Backup(error) => write!(f, "backup failed: {error}"),
            Self::Io(error) => write!(f, "{error}"),
            Self::InvalidSelection => write!(f, "match selection is out of date"),
        }
    }
}

impl std::error::Error for ReplaceError {}

/// Finds case-insensitive literal matches of `needle` in `text`.
///
/// Both sides are folded with `char::to_lowercase` (no locale-specific rules,
/// no Unicode normalization). Returned ranges are non-overlapping byte ranges
/// into `text` and always cover whole original characters.
pub fn find_matches(text: &str, needle: &str) -> Vec<Range<usize>> {
    let pattern: Vec<String> = needle
        .chars()
        .map(|ch| ch.to_lowercase().collect::<String>())
        .collect();
    if pattern.is_empty() {
        return Vec::new();
    }
    let pattern_len: usize = pattern.iter().map(String::len).sum();

    let mut folded = String::with_capacity(text.len());
    let mut byte_map: Vec<(usize, usize)> = Vec::new();
    let mut char_starts: Vec<usize> = Vec::new();
    for (start, ch) in text.char_indices() {
        char_starts.push(folded.len());
        let end = start + ch.len_utf8();
        for lower in ch.to_lowercase() {
            for _ in 0..lower.len_utf8() {
                byte_map.push((start, end));
            }
            folded.push(lower);
        }
    }

    let bytes = folded.as_bytes();
    let mut matches = Vec::new();
    let mut cursor = 0usize;
    while cursor + pattern_len <= bytes.len() {
        let mut offset = cursor;
        let mut matched = true;
        for unit in &pattern {
            if !bytes[offset..].starts_with(unit.as_bytes()) {
                matched = false;
                break;
            }
            offset += unit.len();
        }
        if matched {
            matches.push(byte_map[cursor].0..byte_map[offset - 1].1);
            cursor = offset;
        } else {
            let next = char_starts.partition_point(|&start| start <= cursor);
            if next >= char_starts.len() {
                break;
            }
            cursor = char_starts[next];
        }
    }
    matches
}

/// Scans one file for `query` without holding the whole file in the UI.
///
/// Returns `Ok(None)` for binary files (embedded NUL without a UTF-16 BOM).
/// At most `limit` matches are returned in the preview; `truncated` records
/// whether the file has more.
pub fn scan_file(path: &Path, query: &str, limit: usize) -> io::Result<Option<FileScan>> {
    let bytes = fs::read(path)?;
    let utf16_bom = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    if bytes.contains(&0) && !utf16_bom {
        return Ok(None);
    }
    let decoded = decode_file(&bytes);
    let spans = find_matches(&decoded.text, query);
    let truncated = spans.len() > limit;

    let mut matches = Vec::new();
    let mut line = 0usize;
    let mut cursor = 0usize;
    for span in spans.iter().take(limit) {
        line += decoded.text[cursor..span.start].matches('\n').count();
        let line_start = decoded.text[..span.start]
            .rfind('\n')
            .map_or(0, |idx| idx + 1);
        let line_end = decoded.text[span.start..]
            .find('\n')
            .map_or(decoded.text.len(), |idx| span.start + idx);
        let line_text = &decoded.text[line_start..line_end];
        let before = line_text.strip_suffix('\r').unwrap_or(line_text).to_owned();
        let rel_start = (span.start - line_start).min(before.len());
        let rel_end = span
            .end
            .saturating_sub(line_start)
            .min(before.len())
            .max(rel_start);
        matches.push(MatchPreview {
            line,
            before,
            rel_start,
            rel_end,
        });
        line += decoded.text[span.start..span.end].matches('\n').count();
        cursor = span.end;
    }

    Ok(Some(FileScan {
        path: path.to_path_buf(),
        fingerprint: fingerprint(&bytes),
        matches,
        truncated,
    }))
}

/// Replaces the selected matches in one file and records a backup.
///
/// `query` must be the query the preview was produced with and `selected`
/// must be sorted, unique, zero-based indices into that preview's matches.
/// The file is re-read and its fingerprint compared to `expected` before any
/// write; any mismatch returns [`ReplaceError::Conflict`] and leaves the file
/// untouched. A backup is written before the atomic replacement; if the
/// replacement write fails the backup is removed and the file is unchanged.
pub fn apply_file(
    path: &Path,
    query: &str,
    replacement: &str,
    expected: u128,
    selected: &[usize],
    backup_dir: &Path,
) -> Result<BackupEntry, ReplaceError> {
    let mut chosen = selected.to_vec();
    chosen.sort_unstable();
    chosen.dedup();
    if chosen.is_empty() || chosen.len() != selected.len() {
        return Err(ReplaceError::InvalidSelection);
    }

    let bytes = fs::read(path).map_err(ReplaceError::Io)?;
    if fingerprint(&bytes) != expected {
        return Err(ReplaceError::Conflict);
    }
    let decoded = decode_file(&bytes);
    if encode_text(&decoded.text, decoded.encoding, decoded.had_bom) != bytes {
        return Err(ReplaceError::UnsafeEncoding);
    }
    let spans = find_matches(&decoded.text, query);
    if chosen.last().is_some_and(|&last| last >= spans.len()) {
        return Err(ReplaceError::InvalidSelection);
    }

    let mut new_text = String::with_capacity(decoded.text.len());
    let mut cursor = 0usize;
    for &index in &chosen {
        let span = &spans[index];
        new_text.push_str(&decoded.text[cursor..span.start]);
        new_text.push_str(replacement);
        cursor = span.end;
    }
    new_text.push_str(&decoded.text[cursor..]);

    let mut encoding = decoded.encoding;
    let had_bom = decoded.had_bom;
    if unencodable(&new_text, encoding) {
        // A pure-ASCII file has no meaningful legacy encoding; treating it as
        // UTF-8 lets a replacement introduce characters the detector's
        // windows-1252 guess cannot represent. BOM-carrying and non-ASCII
        // files keep their encoding or are rejected below.
        if !had_bom && bytes.is_ascii() {
            encoding = encoding_rs::UTF_8;
        } else {
            return Err(ReplaceError::Unencodable);
        }
    }
    let new_bytes = encode_text(&new_text, encoding, had_bom);

    fs::create_dir_all(backup_dir).map_err(ReplaceError::Backup)?;
    let at_unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let backup_path = backup_dir.join(format!(
        "{:032x}-{:x}-{}.bak",
        fingerprint(path_key(path).as_bytes()),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos()),
        BACKUP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    atomic_write(&backup_path, &bytes).map_err(ReplaceError::Backup)?;
    let original_fp = fingerprint(&bytes);
    let replaced_fp = fingerprint(&new_bytes);
    let manifest = format!(
        "{}\t{}\t{}\t{:032x}\t{:032x}\t{}\n",
        backup_path.display(),
        path.display(),
        at_unix_secs,
        original_fp,
        replaced_fp,
        chosen.len()
    );
    let recorded = OpenOptions::new()
        .create(true)
        .append(true)
        .open(backup_dir.join(MANIFEST_FILE))
        .and_then(|mut file| {
            file.write_all(manifest.as_bytes())
                .and_then(|()| file.sync_all())
        });
    if let Err(error) = recorded {
        let _ = fs::remove_file(&backup_path);
        return Err(ReplaceError::Backup(error));
    }

    if let Err(error) = atomic_write(path, &new_bytes) {
        let _ = fs::remove_file(&backup_path);
        return Err(ReplaceError::Io(error));
    }

    Ok(BackupEntry {
        path: path.to_path_buf(),
        backup_path,
        at_unix_secs,
        original_fingerprint: original_fp,
        replaced_fingerprint: replaced_fp,
        replaced_matches: chosen.len(),
    })
}

/// Restores the original bytes of one replacement and removes its backup.
///
/// Fails with [`ReplaceError::Conflict`] when the file no longer matches what
/// the replacement wrote, so later edits are never overwritten.
pub fn undo_entry(entry: &BackupEntry) -> Result<(), ReplaceError> {
    let current = fs::read(&entry.path).map_err(ReplaceError::Io)?;
    if fingerprint(&current) != entry.replaced_fingerprint {
        return Err(ReplaceError::Conflict);
    }
    let original = fs::read(&entry.backup_path).map_err(ReplaceError::Io)?;
    if fingerprint(&original) != entry.original_fingerprint {
        return Err(ReplaceError::Io(io::Error::other(
            "backup contents do not match the recorded fingerprint",
        )));
    }
    atomic_write(&entry.path, &original).map_err(ReplaceError::Io)?;
    let _ = fs::remove_file(&entry.backup_path);
    Ok(())
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn fingerprint(bytes: &[u8]) -> u128 {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let mut hash = OFFSET ^ (bytes.len() as u128);
    for &byte in bytes {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sodamd-replace-test-{}-{}-{}",
            std::process::id(),
            name,
            TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn scan_one(path: &Path, query: &str, limit: usize) -> FileScan {
        scan_file(path, query, limit).unwrap().unwrap()
    }

    #[test]
    fn unicode_lowercase_matching_and_spans() {
        let text = "Straße STRASSE İstanbul i\u{307}stanbul Istanbul café CAFÉ ﬃ ffi";
        // Matching lowercases with char::to_lowercase; it is not full case
        // folding: "ß" stays "ß" and does not match "ss".
        let sharp_s = find_matches(text, "straße");
        assert_eq!(sharp_s.len(), 1);
        assert_eq!(&text[sharp_s[0].clone()], "Straße");
        let strasse = find_matches(text, "strasse");
        assert_eq!(strasse.len(), 1);
        assert_eq!(&text[strasse[0].clone()], "STRASSE");

        // U+0130 lowercases to "i" + combining dot, so the dotted query
        // matches both variants while plain "istanbul" only matches ASCII
        // "Istanbul" (no normalization is applied).
        let dotted = find_matches(text, "i\u{307}stanbul");
        assert_eq!(dotted.len(), 2);
        assert_eq!(&text[dotted[0].clone()], "İstanbul");
        assert_eq!(&text[dotted[1].clone()], "i\u{307}stanbul");
        let plain = find_matches(text, "istanbul");
        assert_eq!(plain.len(), 1);
        assert_eq!(&text[plain[0].clone()], "Istanbul");

        let cafe = find_matches(text, "café");
        assert_eq!(cafe.len(), 2);
        assert_eq!(&text[cafe[0].clone()], "café");
        assert_eq!(&text[cafe[1].clone()], "CAFÉ");

        // A ligature is its own lowercase character; no NFKC folding.
        let ffi = find_matches(text, "ffi");
        assert_eq!(ffi.len(), 1);
        assert_eq!(&text[ffi[0].clone()], "ffi");

        // Non-overlapping, left to right.
        let runs: Vec<Range<usize>> = find_matches("aaaa", "aa");
        assert_eq!(runs, vec![0..2, 2..4]);
        assert!(find_matches("abc", "").is_empty());
    }

    #[test]
    fn scan_lines_truncation_and_after_preview() {
        let dir = test_dir("scan");
        let path = dir.join("doc.md");
        fs::write(&path, "a\r\nfoo\r\nb foo\r\n").unwrap();
        let scan = scan_one(&path, "FOO", 10);
        assert_eq!(scan.matches.len(), 2);
        assert_eq!(scan.matches[0].line, 1);
        assert_eq!(scan.matches[0].before, "foo");
        assert_eq!(scan.matches[0].after("bar"), "bar");
        assert_eq!(scan.matches[1].line, 2);
        assert_eq!(scan.matches[1].before, "b foo");
        assert_eq!(scan.matches[1].rel_start, 2);
        assert_eq!(scan.matches[1].after("bar"), "b bar");
        assert!(!scan.truncated);

        let limited = scan_one(&path, "foo", 1);
        assert_eq!(limited.matches.len(), 1);
        assert!(limited.truncated);

        // Binary files are skipped, including NUL bytes without a UTF-16 BOM.
        let binary = dir.join("bin.md");
        fs::write(&binary, b"foo\0bar").unwrap();
        assert!(scan_file(&binary, "foo", 10).unwrap().is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_selection_preserves_utf8_bom_and_crlf_then_undo_restores_bytes() {
        let dir = test_dir("utf8bom");
        let path = dir.join("bom.md");
        let original = "\u{feff}# 标题\r\nHello World\r\nsecond hello\r\n"
            .as_bytes()
            .to_vec();
        fs::write(&path, &original).unwrap();
        let backups = dir.join("backups");

        let scan = scan_one(&path, "hello", 10);
        assert_eq!(scan.matches.len(), 2);
        assert_eq!(scan.matches[0].before, "Hello World");

        let entry = apply_file(&path, "hello", "你好", scan.fingerprint, &[0], &backups).unwrap();
        assert_eq!(entry.replaced_matches, 1);
        assert_eq!(fs::read(&entry.backup_path).unwrap(), original);
        assert!(entry.at_unix_secs > 1_600_000_000);
        let after = fs::read(&path).unwrap();
        assert!(after.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(
            String::from_utf8(after).unwrap(),
            "\u{feff}# 标题\r\n你好 World\r\nsecond hello\r\n"
        );

        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!entry.backup_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_preserves_gbk_and_utf16_encodings() {
        let dir = test_dir("legacy");
        let backups = dir.join("backups");

        let gbk_path = dir.join("gbk.md");
        let gbk_original = encode_text("你好 hello\r\n第二行\r\n", encoding_rs::GBK, false);
        fs::write(&gbk_path, &gbk_original).unwrap();
        let scan = scan_one(&gbk_path, "hello", 10);
        let entry =
            apply_file(&gbk_path, "hello", "世界", scan.fingerprint, &[0], &backups).unwrap();
        let gbk_after = fs::read(&gbk_path).unwrap();
        assert_eq!(
            gbk_after,
            encode_text("你好 世界\r\n第二行\r\n", encoding_rs::GBK, false)
        );
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&gbk_path).unwrap(), gbk_original);

        let utf16_path = dir.join("utf16.md");
        let utf16_original = encode_text("hi hello\r\nnext\r\n", encoding_rs::UTF_16LE, true);
        fs::write(&utf16_path, &utf16_original).unwrap();
        let scan = scan_one(&utf16_path, "hello", 10);
        let entry = apply_file(
            &utf16_path,
            "hello",
            "世界",
            scan.fingerprint,
            &[0],
            &backups,
        )
        .unwrap();
        let utf16_after = fs::read(&utf16_path).unwrap();
        assert!(utf16_after.starts_with(&[0xFF, 0xFE]));
        assert_eq!(
            utf16_after,
            encode_text("hi 世界\r\nnext\r\n", encoding_rs::UTF_16LE, true)
        );
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&utf16_path).unwrap(), utf16_original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ascii_file_can_receive_unicode_replacement() {
        let dir = test_dir("ascii");
        let path = dir.join("ascii.md");
        fs::write(&path, b"hello world\r\nsecond hello\r\n").unwrap();
        let scan = scan_one(&path, "hello", 10);
        let entry = apply_file(
            &path,
            "hello",
            "你好",
            scan.fingerprint,
            &[1],
            &dir.join("backups"),
        )
        .unwrap();
        let after = fs::read(&path).unwrap();
        assert_eq!(
            std::str::from_utf8(&after).unwrap(),
            "hello world\r\nsecond 你好\r\n"
        );
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"hello world\r\nsecond hello\r\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn selection_replaces_only_chosen_matches() {
        let dir = test_dir("selection");
        let path = dir.join("doc.md");
        fs::write(&path, "foo Foo FOO foo\n").unwrap();
        let backups = dir.join("backups");
        let scan = scan_one(&path, "foo", 10);
        assert_eq!(scan.matches.len(), 4);

        assert!(matches!(
            apply_file(&path, "foo", "bar", scan.fingerprint, &[0, 99], &backups),
            Err(ReplaceError::InvalidSelection)
        ));
        assert!(matches!(
            apply_file(&path, "foo", "bar", scan.fingerprint, &[], &backups),
            Err(ReplaceError::InvalidSelection)
        ));
        assert!(matches!(
            apply_file(&path, "foo", "bar", scan.fingerprint, &[1, 1], &backups),
            Err(ReplaceError::InvalidSelection)
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "foo Foo FOO foo\n");

        let entry = apply_file(&path, "foo", "bar", scan.fingerprint, &[1, 3], &backups).unwrap();
        assert_eq!(entry.replaced_matches, 2);
        assert_eq!(fs::read_to_string(&path).unwrap(), "foo bar FOO bar\n");
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "foo Foo FOO foo\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn conflict_with_external_change_skips_write_and_undo() {
        let dir = test_dir("conflict");
        let path = dir.join("doc.md");
        fs::write(&path, "hello\n").unwrap();
        let backups = dir.join("backups");
        let scan = scan_one(&path, "hello", 10);

        fs::write(&path, "hello from another editor\n").unwrap();
        assert!(matches!(
            apply_file(&path, "hello", "bye", scan.fingerprint, &[0], &backups),
            Err(ReplaceError::Conflict)
        ));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "hello from another editor\n"
        );
        assert!(!backups.exists());

        // Apply again from the fresh state, then edit externally before undo.
        let fresh = scan_one(&path, "hello", 10);
        let entry = apply_file(&path, "hello", "bye", fresh.fingerprint, &[0], &backups).unwrap();
        fs::write(&path, "later manual edit\n").unwrap();
        assert!(matches!(undo_entry(&entry), Err(ReplaceError::Conflict)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "later manual edit\n");
        assert!(entry.backup_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unencodable_and_unsafe_encoding_leave_file_untouched() {
        let dir = test_dir("encoding-errors");
        let backups = dir.join("backups");

        let gbk_path = dir.join("gbk.md");
        let original = encode_text("你好 hello\r\n", encoding_rs::GBK, false);
        fs::write(&gbk_path, &original).unwrap();
        let scan = scan_one(&gbk_path, "hello", 10);
        assert!(matches!(
            apply_file(&gbk_path, "hello", "😀", scan.fingerprint, &[0], &backups),
            Err(ReplaceError::Unencodable)
        ));
        assert_eq!(fs::read(&gbk_path).unwrap(), original);
        assert!(!backups.exists());

        let bad_path = dir.join("bad.md");
        let mut bad = vec![0xEF, 0xBB, 0xBF];
        bad.extend_from_slice(b"hello ");
        bad.push(0xFF);
        fs::write(&bad_path, &bad).unwrap();
        let scan = scan_one(&bad_path, "hello", 10);
        assert!(matches!(
            apply_file(&bad_path, "hello", "bye", scan.fingerprint, &[0], &backups),
            Err(ReplaceError::UnsafeEncoding)
        ));
        assert_eq!(fs::read(&bad_path).unwrap(), bad);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_failure_does_not_modify_original() {
        let dir = test_dir("backup-failure");
        let path = dir.join("doc.md");
        fs::write(&path, "hello\n").unwrap();
        let scan = scan_one(&path, "hello", 10);
        let not_a_dir = dir.join("backups");
        fs::write(&not_a_dir, "file in the way").unwrap();
        assert!(matches!(
            apply_file(&path, "hello", "bye", scan.fingerprint, &[0], &not_a_dir),
            Err(ReplaceError::Backup(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello\n");
        let _ = fs::remove_dir_all(&dir);
    }
}
