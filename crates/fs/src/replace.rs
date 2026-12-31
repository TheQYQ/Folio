//! Whole-file search and replace with optional regex, word, case, NFC and undo
//! stack support.
//!
//! The default [`ReplaceOptions`] keeps the historical behavior: literal,
//! case-insensitive matching (every character is lowercased with
//! `char::to_lowercase`, no locale rules or Unicode normalization), non-
//! overlapping matches that always expand to whole original characters, and a
//! replacement inserted verbatim.
//!
//! With `regex` enabled the query is compiled by `regex-lite`. It is linear
//! time, supports numbered and named captures in replacements (`$1`,
//! `${name}`), and deliberately does not support look-around or
//! backreferences; invalid patterns produce [`ReplaceError::InvalidPattern`].
//! Its `\w`, `\d`, `\s` classes and case-insensitive matching are ASCII-only.
//! Regex matches may span line breaks. Empty patterns and zero-width regex
//! matches are ignored rather than inserting text at every position.
//!
//! With `whole_word` enabled a match must not be directly adjacent to a
//! Unicode word character (alphanumeric, `_`, combining marks, or the ZWNJ /
//! ZWJ join controls). With `match_case` enabled matching is case-sensitive
//! (literal matching compares the text directly, regex matching does not
//! enable ASCII case folding).
//!
//! With `preserve_case` enabled the case pattern of each matched original
//! text is mapped onto its replacement: all cased characters uppercase makes
//! the replacement uppercase; all cased characters lowercase makes it
//! lowercase; title case (first cased character uppercase, at least one
//! following cased character, all following cased characters lowercase)
//! uppercases the first cased replacement character and lowercases the rest.
//! Mixed case and matches without cased characters leave the replacement
//! unchanged. Capture expansion happens before preservation.
//!
//! With `nfc` enabled the query and the whole document view are normalized to
//! Unicode NFC before matching, so canonically equivalent forms match, and
//! the replaced replacement is NFC-normalized too. The written file therefore
//! contains NFC text even outside replaced matches. With `nfc` disabled all
//! untouched bytes and the replacement stay exactly as given. Undo always
//! restores the original bytes from the backup.
//!
//! Files are written atomically, only after the on-disk bytes still match the
//! fingerprint captured when the preview was produced. Originals are backed up
//! before the first write. Each replacement can be recorded in a layered
//! operation manifest so consecutive operations can be undone one at a time,
//! including after a restart.

use std::borrow::Cow;
use std::fs;
use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::encoding::{decode_file, encode_text, unencodable};
use crate::io::atomic_write;

static BACKUP_COUNTER: AtomicU64 = AtomicU64::new(0);
const OPERATIONS_DIR: &str = "ops";

/// Options controlling how a workspace search/replace interprets the query.
///
/// `Default` is all flags off: literal, case-insensitive matching with
/// Unicode lowercase folding and byte-for-byte untouched text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ReplaceOptions {
    /// Treat the query as a `regex-lite` regular expression.
    pub regex: bool,
    /// Match case-sensitively.
    pub match_case: bool,
    /// Require Unicode word boundaries around each match.
    pub whole_word: bool,
    /// Map the matched text's case style onto the replacement.
    pub preserve_case: bool,
    /// Normalize the query, matching view and written text to Unicode NFC.
    pub nfc: bool,
}

/// A single match as shown in the results preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchPreview {
    /// Zero-based line number of the match start.
    pub line: usize,
    /// Preview text covering the match, without a trailing line terminator.
    /// Single-line matches show their full line; multi-line matches span from
    /// the start of the first touched line through the end of the last
    /// touched line (including the match's newline when it ends on one).
    pub before: String,
    /// Byte offset of the match start within `before`.
    pub rel_start: usize,
    /// Byte offset of the match end within `before`.
    pub rel_end: usize,
    /// Replacement text that would be inserted for this match (capture
    /// expansion, NFC normalization and preserve-case already applied).
    pub replacement: String,
}

impl MatchPreview {
    /// Returns `before` with the matched span replaced by this match's
    /// computed [`replacement`](Self::replacement).
    pub fn after(&self) -> String {
        let start = self.rel_start.min(self.before.len());
        let end = self.rel_end.min(self.before.len()).max(start);
        let mut out =
            String::with_capacity(self.before.len() - (end - start) + self.replacement.len());
        out.push_str(&self.before[..start]);
        out.push_str(&self.replacement);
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

/// One replacement operation: the files replaced and written together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupOperation {
    /// Identifier generated by [`new_operation_id`].
    pub id: String,
    /// Entries in the operation, in the order they were applied.
    pub entries: Vec<BackupEntry>,
}

/// Request describing one file replacement.
#[derive(Debug)]
pub struct ReplaceRequest<'a> {
    /// Query the preview was produced with.
    pub query: &'a str,
    /// Replacement text.
    pub replacement: &'a str,
    /// Matching and replacement options used for the preview.
    pub options: &'a ReplaceOptions,
    /// Fingerprint the on-disk bytes are expected to have.
    pub expected: u128,
    /// Sorted, unique, zero-based indices into the preview's matches.
    pub selected: &'a [usize],
    /// Directory that receives the backup and operation manifest.
    pub backup_dir: &'a Path,
    /// Optional operation id; when set, this entry is appended to that
    /// operation's manifest inside `backup_dir/ops`.
    pub operation_id: Option<&'a str>,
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
    /// The regular expression is not valid `regex-lite` syntax.
    InvalidPattern(String),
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
            Self::InvalidPattern(message) => write!(f, "invalid pattern: {message}"),
        }
    }
}

impl std::error::Error for ReplaceError {}

struct FoundMatch {
    range: Range<usize>,
    replacement: String,
}

/// Validates the query without touching any file.
///
/// Literal queries are always valid. Regex queries may fail with
/// [`ReplaceError::InvalidPattern`].
pub fn validate_pattern(query: &str, options: &ReplaceOptions) -> Result<(), ReplaceError> {
    if options.regex {
        let pattern = if options.nfc {
            nfc(query)
        } else {
            query.to_owned()
        };
        build_regex(&pattern, options.match_case)?;
    }
    Ok(())
}

/// Finds case-insensitive literal matches of `needle` in `text`.
///
/// Both sides are folded with `char::to_lowercase` (no locale-specific rules,
/// no Unicode normalization). Returned ranges are non-overlapping byte ranges
/// into `text` and always cover whole original characters. This is the
/// historical default behavior, equivalent to
/// `find_matches_with(text, needle, &ReplaceOptions::default())`.
pub fn find_matches(text: &str, needle: &str) -> Vec<Range<usize>> {
    literal_matches_case_insensitive(text, needle)
}

/// Finds matches of `query` in `text` using `options`.
///
/// Returned ranges are non-overlapping byte ranges into `text`. With NFC
/// enabled canonical equivalents match. Invalid regular expressions return
/// [`ReplaceError::InvalidPattern`].
pub fn find_matches_with(
    text: &str,
    query: &str,
    options: &ReplaceOptions,
) -> Result<Vec<Range<usize>>, ReplaceError> {
    let view = match_view(text, options);
    let found = find_matches_in_view(&view, query, "", options)?;
    Ok(found.into_iter().map(|found| found.range).collect())
}

/// Scans one file for `query` without holding the whole file in the UI.
///
/// Returns `Ok(None)` for binary files (embedded NUL without a UTF-16 BOM).
/// At most `limit` matches are returned in the preview; `truncated` records
/// whether the file has more. `replacement` and `options` are applied when
/// computing each match's displayed replacement. An invalid regex returns
/// [`ReplaceError::InvalidPattern`] before reading the file.
pub fn scan_file(
    path: &Path,
    query: &str,
    replacement: &str,
    options: &ReplaceOptions,
    limit: usize,
) -> Result<Option<FileScan>, ReplaceError> {
    validate_pattern(query, options)?;
    let bytes = fs::read(path).map_err(ReplaceError::Io)?;
    let utf16_bom = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    if bytes.contains(&0) && !utf16_bom {
        return Ok(None);
    }
    let decoded = decode_file(&bytes);
    let view = match_view(&decoded.text, options);
    let spans = find_matches_in_view(&view, query, replacement, options)?;
    let truncated = spans.len() > limit;

    let mut matches = Vec::new();
    let mut line = 0usize;
    let mut cursor = 0usize;
    for found in spans.iter().take(limit) {
        let span = &found.range;
        line += view[cursor..span.start].matches('\n').count();
        let line_start = view[..span.start].rfind('\n').map_or(0, |idx| idx + 1);
        let raw_end = if span.end > span.start && view.as_bytes()[span.end - 1] == b'\n' {
            span.end
        } else {
            let line_end = view[span.end..]
                .find('\n')
                .map_or(view.len(), |idx| span.end + idx);
            if line_end > span.end && view.as_bytes()[line_end - 1] == b'\r' {
                line_end - 1
            } else {
                line_end
            }
        };
        let before = view[line_start..raw_end].to_owned();
        let rel_start = span.start - line_start;
        let rel_end = span.end - line_start;
        matches.push(MatchPreview {
            line,
            before,
            rel_start,
            rel_end,
            replacement: found.replacement.clone(),
        });
        line += view[span.start..span.end].matches('\n').count();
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
/// The query must be the query the preview was produced with and `selected`
/// must be sorted, unique, zero-based indices into that preview's matches.
/// The file is re-read and its fingerprint compared to `expected` before any
/// write; any mismatch returns [`ReplaceError::Conflict`] and leaves the file
/// untouched. A backup is written before the atomic replacement; if the
/// replacement write fails the backup (and any appended operation entry) is
/// rolled back and the file is unchanged.
pub fn apply_file(path: &Path, request: ReplaceRequest<'_>) -> Result<BackupEntry, ReplaceError> {
    validate_pattern(request.query, request.options)?;
    let mut chosen = request.selected.to_vec();
    chosen.sort_unstable();
    chosen.dedup();
    if chosen.is_empty() || chosen.len() != request.selected.len() {
        return Err(ReplaceError::InvalidSelection);
    }

    let bytes = fs::read(path).map_err(ReplaceError::Io)?;
    if fingerprint(&bytes) != request.expected {
        return Err(ReplaceError::Conflict);
    }
    let decoded = decode_file(&bytes);
    if encode_text(&decoded.text, decoded.encoding, decoded.had_bom) != bytes {
        return Err(ReplaceError::UnsafeEncoding);
    }
    let view = match_view(&decoded.text, request.options);
    let spans = find_matches_in_view(&view, request.query, request.replacement, request.options)?;
    if chosen.last().is_some_and(|&last| last >= spans.len()) {
        return Err(ReplaceError::InvalidSelection);
    }

    let mut new_text = String::with_capacity(view.len());
    let mut cursor = 0usize;
    for &index in &chosen {
        let span = &spans[index];
        new_text.push_str(&view[cursor..span.range.start]);
        new_text.push_str(&span.replacement);
        cursor = span.range.end;
    }
    new_text.push_str(&view[cursor..]);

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

    fs::create_dir_all(request.backup_dir).map_err(ReplaceError::Backup)?;
    let at_unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let backup_path = request.backup_dir.join(format!(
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
    let entry = BackupEntry {
        path: path.to_path_buf(),
        backup_path,
        at_unix_secs,
        original_fingerprint: original_fp,
        replaced_fingerprint: replaced_fp,
        replaced_matches: chosen.len(),
    };

    let mut manifest_rollback: Option<(PathBuf, u64)> = None;
    if let Some(operation_id) = request.operation_id {
        let ops_dir = request.backup_dir.join(OPERATIONS_DIR);
        fs::create_dir_all(&ops_dir).map_err(|error| {
            let _ = fs::remove_file(&entry.backup_path);
            ReplaceError::Backup(error)
        })?;
        let manifest_path = operation_path(&ops_dir, operation_id).map_err(|error| {
            let _ = fs::remove_file(&entry.backup_path);
            ReplaceError::Backup(error)
        })?;
        let opened = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&manifest_path)
            .and_then(|mut file| {
                let previous_len = file.metadata()?.len();
                let line = encode_entry_line(&entry);
                file.write_all(line.as_bytes())
                    .and_then(|()| file.sync_all())
                    .map(|()| previous_len)
            });
        match opened {
            Ok(previous_len) => manifest_rollback = Some((manifest_path, previous_len)),
            Err(error) => {
                rollback_manifest(&manifest_path, 0);
                let _ = fs::remove_file(&entry.backup_path);
                return Err(ReplaceError::Backup(error));
            }
        }
    }

    if let Err(error) = atomic_write(path, &new_bytes) {
        let _ = fs::remove_file(&entry.backup_path);
        if let Some((manifest_path, previous_len)) = manifest_rollback {
            rollback_manifest(&manifest_path, previous_len);
        }
        return Err(ReplaceError::Io(error));
    }

    Ok(entry)
}

/// Restores the original bytes of one replacement and removes its backup.
///
/// Fails with [`ReplaceError::Conflict`] when the file no longer matches what
/// the replacement wrote, so later edits are never overwritten. The backup is
/// kept in that case so a later retry can succeed once the conflict is gone.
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

/// Generates a sortable, unique operation id for [`ReplaceRequest::operation_id`].
///
/// The id starts with a fixed-width nanosecond timestamp so lexicographic
/// manifest order is chronological, followed by the process id and a counter
/// that breaks same-timestamp ties.
pub fn new_operation_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    format!(
        "{:020}-{:x}-{:04x}",
        nanos,
        std::process::id(),
        BACKUP_COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Loads all structurally valid undo operations from `backup_dir/ops`, oldest
/// first.
///
/// Manifests are ordered by filename (chronological operation id). A manifest
/// with a corrupt line is skipped. Entries whose backup file is missing are
/// dropped; an operation with no remaining entries is skipped. Fingerprints
/// are not compared here: [`undo_entry`] validates them and reports a conflict
/// without overwriting external changes, so callers can keep the operation for
/// a retry.
pub fn load_operations(backup_dir: &Path) -> Vec<BackupOperation> {
    let ops_dir = backup_dir.join(OPERATIONS_DIR);
    let Ok(read_dir) = fs::read_dir(&ops_dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = read_dir
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_file() && name.ends_with(".tsv") {
                Some((name, path))
            } else {
                None
            }
        })
        .collect();
    files.sort_by(|left, right| left.0.cmp(&right.0));

    let mut operations = Vec::new();
    for (name, path) in files {
        let Some(id) = name.strip_suffix(".tsv") else {
            continue;
        };
        if operation_path(&ops_dir, id).is_err() {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let mut entries = Vec::new();
        let mut valid = true;
        for line in content.lines().filter(|line| !line.trim().is_empty()) {
            match parse_entry_line(line) {
                Some(entry) if entry.backup_path.is_file() => entries.push(entry),
                Some(_) => {}
                None => {
                    valid = false;
                    break;
                }
            }
        }
        if valid && !entries.is_empty() {
            operations.push(BackupOperation {
                id: id.to_owned(),
                entries,
            });
        }
    }
    operations
}

/// Persists the remaining entries of one operation, removing its manifest when
/// `operation.entries` is empty. Other operations are left untouched.
pub fn update_operation(backup_dir: &Path, operation: &BackupOperation) -> io::Result<()> {
    let ops_dir = backup_dir.join(OPERATIONS_DIR);
    let path = operation_path(&ops_dir, &operation.id)?;
    if operation.entries.is_empty() {
        return match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        };
    }
    fs::create_dir_all(&ops_dir)?;
    let mut content = String::new();
    for entry in &operation.entries {
        content.push_str(&encode_entry_line(entry));
    }
    atomic_write(&path, content.as_bytes())
}

fn operation_path(ops_dir: &Path, id: &str) -> io::Result<PathBuf> {
    let valid = !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid operation id",
        ));
    }
    Ok(ops_dir.join(format!("{id}.tsv")))
}

fn encode_entry_line(entry: &BackupEntry) -> String {
    format!(
        "{}\t{}\t{}\t{:032x}\t{:032x}\t{}\n",
        entry.backup_path.display(),
        entry.path.display(),
        entry.at_unix_secs,
        entry.original_fingerprint,
        entry.replaced_fingerprint,
        entry.replaced_matches
    )
}

fn parse_entry_line(line: &str) -> Option<BackupEntry> {
    let mut fields = line.split('\t');
    let backup_path = PathBuf::from(fields.next()?);
    let path = PathBuf::from(fields.next()?);
    let at_unix_secs = fields.next()?.parse::<u64>().ok()?;
    let original_fingerprint = u128::from_str_radix(fields.next()?, 16).ok()?;
    let replaced_fingerprint = u128::from_str_radix(fields.next()?, 16).ok()?;
    let replaced_matches = fields.next()?.parse::<usize>().ok()?;
    if fields.next().is_some() {
        return None;
    }
    Some(BackupEntry {
        path,
        backup_path,
        at_unix_secs,
        original_fingerprint,
        replaced_fingerprint,
        replaced_matches,
    })
}

fn rollback_manifest(manifest_path: &Path, previous_len: u64) {
    if previous_len == 0 {
        let _ = fs::remove_file(manifest_path);
        return;
    }
    if let Ok(file) = OpenOptions::new().write(true).open(manifest_path) {
        let _ = file.set_len(previous_len);
        let _ = file.sync_all();
    }
}

fn match_view<'a>(text: &'a str, options: &ReplaceOptions) -> Cow<'a, str> {
    if options.nfc {
        Cow::Owned(nfc(text))
    } else {
        Cow::Borrowed(text)
    }
}

fn nfc(text: &str) -> String {
    text.nfc().collect()
}

fn build_regex(pattern: &str, match_case: bool) -> Result<regex_lite::Regex, ReplaceError> {
    regex_lite::RegexBuilder::new(pattern)
        .case_insensitive(!match_case)
        .build()
        .map_err(|error| ReplaceError::InvalidPattern(error.to_string()))
}

fn find_matches_in_view(
    view: &str,
    query: &str,
    replacement: &str,
    options: &ReplaceOptions,
) -> Result<Vec<FoundMatch>, ReplaceError> {
    let pattern = if options.nfc {
        nfc(query)
    } else {
        query.to_owned()
    };
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    if options.regex {
        let regex = build_regex(&pattern, options.match_case)?;
        for captures in regex.captures_iter(view) {
            let Some(whole) = captures.get(0) else {
                continue;
            };
            let range = whole.start()..whole.end();
            if range.is_empty() || !whole_word_ok(view, &range, options.whole_word) {
                continue;
            }
            let mut expanded = String::new();
            captures.expand(replacement, &mut expanded);
            let replacement = finalize_replacement(&expanded, &view[range.clone()], options);
            found.push(FoundMatch { range, replacement });
        }
    } else {
        let ranges = if options.match_case {
            literal_matches_case_sensitive(view, &pattern)
        } else {
            literal_matches_case_insensitive(view, &pattern)
        };
        for range in ranges {
            if !whole_word_ok(view, &range, options.whole_word) {
                continue;
            }
            let replacement = finalize_replacement(replacement, &view[range.clone()], options);
            found.push(FoundMatch { range, replacement });
        }
    }
    Ok(found)
}

fn literal_matches_case_sensitive(text: &str, needle: &str) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return Vec::new();
    }
    text.match_indices(needle)
        .map(|(start, found)| start..start + found.len())
        .collect()
}

fn literal_matches_case_insensitive(text: &str, needle: &str) -> Vec<Range<usize>> {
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

fn finalize_replacement(raw: &str, matched: &str, options: &ReplaceOptions) -> String {
    let mut out = if options.nfc {
        nfc(raw)
    } else {
        raw.to_owned()
    };
    if options.preserve_case {
        out = preserve_case(matched, &out);
    }
    if options.nfc { nfc(&out) } else { out }
}

fn preserve_case(matched: &str, replacement: &str) -> String {
    let cased: Vec<char> = matched
        .chars()
        .filter(|ch| ch.is_uppercase() || ch.is_lowercase())
        .collect();
    let Some(&first) = cased.first() else {
        return replacement.to_owned();
    };
    if cased.iter().all(|ch| ch.is_uppercase()) {
        return replacement.to_uppercase();
    }
    if cased.iter().all(|ch| ch.is_lowercase()) {
        return replacement.to_lowercase();
    }
    let title = first.is_uppercase() && cased[1..].iter().all(|ch| ch.is_lowercase());
    if !title {
        return replacement.to_owned();
    }
    let mut out = String::with_capacity(replacement.len());
    let mut first_cased = true;
    for ch in replacement.chars() {
        if ch.is_uppercase() || ch.is_lowercase() {
            if first_cased {
                out.extend(ch.to_uppercase());
                first_cased = false;
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn whole_word_ok(view: &str, range: &Range<usize>, enabled: bool) -> bool {
    if !enabled {
        return true;
    }
    let before = view[..range.start].chars().next_back();
    let after = view[range.end..].chars().next();
    !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric()
        || ch == '_'
        || is_combining_mark(ch)
        || matches!(ch, '\u{200C}' | '\u{200D}')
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

    fn scan_one(
        path: &Path,
        query: &str,
        replacement: &str,
        options: &ReplaceOptions,
        limit: usize,
    ) -> FileScan {
        scan_file(path, query, replacement, options, limit)
            .unwrap()
            .unwrap()
    }

    fn request<'a>(
        query: &'a str,
        replacement: &'a str,
        options: &'a ReplaceOptions,
        expected: u128,
        selected: &'a [usize],
        backup_dir: &'a Path,
        operation_id: Option<&'a str>,
    ) -> ReplaceRequest<'a> {
        ReplaceRequest {
            query,
            replacement,
            options,
            expected,
            selected,
            backup_dir,
            operation_id,
        }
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

        // The default options reproduce the historical literal behavior.
        let defaults = ReplaceOptions::default();
        assert!(
            !defaults.regex
                && !defaults.match_case
                && !defaults.whole_word
                && !defaults.preserve_case
                && !defaults.nfc
        );
        assert_eq!(
            find_matches_with(text, "café", &defaults).unwrap(),
            find_matches(text, "café")
        );
    }

    #[test]
    fn scan_lines_truncation_and_after_preview() {
        let dir = test_dir("scan");
        let path = dir.join("doc.md");
        fs::write(&path, "a\r\nfoo\r\nb foo\r\n").unwrap();
        let options = ReplaceOptions::default();
        let scan = scan_one(&path, "FOO", "bar", &options, 10);
        assert_eq!(scan.matches.len(), 2);
        assert_eq!(scan.matches[0].line, 1);
        assert_eq!(scan.matches[0].before, "foo");
        assert_eq!(scan.matches[0].after(), "bar");
        assert_eq!(scan.matches[1].line, 2);
        assert_eq!(scan.matches[1].before, "b foo");
        assert_eq!(scan.matches[1].rel_start, 2);
        assert_eq!(scan.matches[1].after(), "b bar");
        assert!(!scan.truncated);

        let limited = scan_one(&path, "foo", "bar", &options, 1);
        assert_eq!(limited.matches.len(), 1);
        assert!(limited.truncated);

        // Binary files are skipped, including NUL bytes without a UTF-16 BOM.
        let binary = dir.join("bin.md");
        fs::write(&binary, b"foo\0bar").unwrap();
        assert!(
            scan_file(&binary, "foo", "bar", &options, 10)
                .unwrap()
                .is_none()
        );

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
        let options = ReplaceOptions::default();

        let scan = scan_one(&path, "hello", "你好", &options, 10);
        assert_eq!(scan.matches.len(), 2);
        assert_eq!(scan.matches[0].before, "Hello World");

        let entry = apply_file(
            &path,
            request(
                "hello",
                "你好",
                &options,
                scan.fingerprint,
                &[0],
                &backups,
                None,
            ),
        )
        .unwrap();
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
        let options = ReplaceOptions::default();

        let gbk_path = dir.join("gbk.md");
        let gbk_original = encode_text("你好 hello\r\n第二行\r\n", encoding_rs::GBK, false);
        fs::write(&gbk_path, &gbk_original).unwrap();
        let scan = scan_one(&gbk_path, "hello", "世界", &options, 10);
        let entry = apply_file(
            &gbk_path,
            request(
                "hello",
                "世界",
                &options,
                scan.fingerprint,
                &[0],
                &backups,
                None,
            ),
        )
        .unwrap();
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
        let scan = scan_one(&utf16_path, "hello", "世界", &options, 10);
        let entry = apply_file(
            &utf16_path,
            request(
                "hello",
                "世界",
                &options,
                scan.fingerprint,
                &[0],
                &backups,
                None,
            ),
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
        let options = ReplaceOptions::default();
        let scan = scan_one(&path, "hello", "你好", &options, 10);
        let entry = apply_file(
            &path,
            request(
                "hello",
                "你好",
                &options,
                scan.fingerprint,
                &[1],
                &dir.join("backups"),
                None,
            ),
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
        let options = ReplaceOptions::default();
        let scan = scan_one(&path, "foo", "bar", &options, 10);
        assert_eq!(scan.matches.len(), 4);

        assert!(matches!(
            apply_file(
                &path,
                request(
                    "foo",
                    "bar",
                    &options,
                    scan.fingerprint,
                    &[0, 99],
                    &backups,
                    None
                )
            ),
            Err(ReplaceError::InvalidSelection)
        ));
        assert!(matches!(
            apply_file(
                &path,
                request(
                    "foo",
                    "bar",
                    &options,
                    scan.fingerprint,
                    &[],
                    &backups,
                    None
                )
            ),
            Err(ReplaceError::InvalidSelection)
        ));
        assert!(matches!(
            apply_file(
                &path,
                request(
                    "foo",
                    "bar",
                    &options,
                    scan.fingerprint,
                    &[1, 1],
                    &backups,
                    None
                )
            ),
            Err(ReplaceError::InvalidSelection)
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "foo Foo FOO foo\n");

        let entry = apply_file(
            &path,
            request(
                "foo",
                "bar",
                &options,
                scan.fingerprint,
                &[1, 3],
                &backups,
                None,
            ),
        )
        .unwrap();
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
        let options = ReplaceOptions::default();
        let scan = scan_one(&path, "hello", "bye", &options, 10);

        fs::write(&path, "hello from another editor\n").unwrap();
        assert!(matches!(
            apply_file(
                &path,
                request(
                    "hello",
                    "bye",
                    &options,
                    scan.fingerprint,
                    &[0],
                    &backups,
                    None
                )
            ),
            Err(ReplaceError::Conflict)
        ));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "hello from another editor\n"
        );
        assert!(!backups.exists());

        // Apply again from the fresh state, then edit externally before undo.
        let fresh = scan_one(&path, "hello", "bye", &options, 10);
        let entry = apply_file(
            &path,
            request(
                "hello",
                "bye",
                &options,
                fresh.fingerprint,
                &[0],
                &backups,
                None,
            ),
        )
        .unwrap();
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
        let options = ReplaceOptions::default();

        let gbk_path = dir.join("gbk.md");
        let original = encode_text("你好 hello\r\n", encoding_rs::GBK, false);
        fs::write(&gbk_path, &original).unwrap();
        let scan = scan_one(&gbk_path, "hello", "😀", &options, 10);
        assert!(matches!(
            apply_file(
                &gbk_path,
                request(
                    "hello",
                    "😀",
                    &options,
                    scan.fingerprint,
                    &[0],
                    &backups,
                    None
                )
            ),
            Err(ReplaceError::Unencodable)
        ));
        assert_eq!(fs::read(&gbk_path).unwrap(), original);
        assert!(!backups.exists());

        let bad_path = dir.join("bad.md");
        let mut bad = vec![0xEF, 0xBB, 0xBF];
        bad.extend_from_slice(b"hello ");
        bad.push(0xFF);
        fs::write(&bad_path, &bad).unwrap();
        let scan = scan_one(&bad_path, "hello", "bye", &options, 10);
        assert!(matches!(
            apply_file(
                &bad_path,
                request(
                    "hello",
                    "bye",
                    &options,
                    scan.fingerprint,
                    &[0],
                    &backups,
                    None
                )
            ),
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
        let options = ReplaceOptions::default();
        let scan = scan_one(&path, "hello", "bye", &options, 10);
        let not_a_dir = dir.join("backups");
        fs::write(&not_a_dir, "file in the way").unwrap();
        assert!(matches!(
            apply_file(
                &path,
                request(
                    "hello",
                    "bye",
                    &options,
                    scan.fingerprint,
                    &[0],
                    &not_a_dir,
                    None
                )
            ),
            Err(ReplaceError::Backup(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn match_case_toggle_applies_to_literal_and_regex() {
        let text = "foo Foo FOO CAFÉ café";
        let case_sensitive = ReplaceOptions {
            match_case: true,
            ..ReplaceOptions::default()
        };
        assert_eq!(
            find_matches_with(text, "foo", &case_sensitive).unwrap(),
            vec![0..3]
        );
        assert_eq!(
            find_matches_with(text, "café", &case_sensitive).unwrap(),
            vec![18..23]
        );
        let insensitive = ReplaceOptions::default();
        assert_eq!(
            find_matches_with(text, "foo", &insensitive).unwrap().len(),
            3
        );
        assert_eq!(
            find_matches_with(text, "café", &insensitive).unwrap().len(),
            2
        );

        let regex_insensitive = ReplaceOptions {
            regex: true,
            ..ReplaceOptions::default()
        };
        assert_eq!(
            find_matches_with("foo FOO", "foo", &regex_insensitive).unwrap(),
            vec![0..3, 4..7]
        );
        let regex_sensitive = ReplaceOptions {
            regex: true,
            match_case: true,
            ..ReplaceOptions::default()
        };
        assert_eq!(
            find_matches_with("foo FOO", "foo", &regex_sensitive).unwrap(),
            vec![0..3]
        );
    }

    #[test]
    fn whole_word_uses_unicode_word_boundaries() {
        let word = ReplaceOptions {
            whole_word: true,
            ..ReplaceOptions::default()
        };
        let text = "cat scatter cat_ _cat cat2 (cat)";
        let spans = find_matches_with(text, "cat", &word).unwrap();
        let matched: Vec<&str> = spans.iter().map(|span| &text[span.clone()]).collect();
        assert_eq!(matched, vec!["cat", "cat"]);

        let unicode = "café cafés cafe\u{301} 世界 世界人 привет, приветик";
        let spans = find_matches_with(unicode, "café", &word).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(&unicode[spans[0].clone()], "café");
        // A combining mark is a word character, so "cafe" is not whole in
        // the decomposed "cafe\u{301}" without NFC.
        assert!(
            find_matches_with("cafe\u{301}", "cafe", &word)
                .unwrap()
                .is_empty()
        );
        let spans = find_matches_with(unicode, "世界", &word).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(&unicode[spans[0].clone()], "世界");
        let spans = find_matches_with(unicode, "привет", &word).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(&unicode[spans[0].clone()], "привет");

        // Queries without word characters only need non-word neighbours.
        let punctuation = "a !! b !!";
        let spans = find_matches_with(punctuation, "!!", &word).unwrap();
        assert_eq!(spans.len(), 2);
    }

    #[test]
    fn regex_captures_replacements_and_errors() {
        let dir = test_dir("regex");
        let path = dir.join("doc.md");
        fs::write(&path, "alice@example.com\n").unwrap();
        let regex = ReplaceOptions {
            regex: true,
            ..ReplaceOptions::default()
        };
        let scan = scan_one(&path, r"(\w+)@(\w+)\.com", "$2:$1", &regex, 10);
        assert_eq!(scan.matches.len(), 1);
        assert_eq!(scan.matches[0].replacement, "example:alice");
        assert_eq!(scan.matches[0].after(), "example:alice");
        let entry = apply_file(
            &path,
            request(
                r"(\w+)@(\w+)\.com",
                "$2:$1",
                &regex,
                scan.fingerprint,
                &[0],
                &dir.join("backups"),
                None,
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "example:alice\n");
        undo_entry(&entry).unwrap();

        let named = ReplaceOptions {
            regex: true,
            ..ReplaceOptions::default()
        };
        let scan = scan_one(
            &path,
            r"(?<user>\w+)@(?<host>\w+)",
            "${host} ${user}",
            &named,
            10,
        );
        assert_eq!(scan.matches[0].replacement, "example alice");

        // Invalid regex: explicit error, no file read/write and no backup.
        let original = fs::read(&path).unwrap();
        let untouched_backups = dir.join("invalid-backups");
        let invalid = ReplaceOptions {
            regex: true,
            ..ReplaceOptions::default()
        };
        let error = scan_file(&path, "(", "x", &invalid, 10).unwrap_err();
        assert!(matches!(error, ReplaceError::InvalidPattern(_)));
        assert!(error.to_string().contains("invalid pattern"));
        assert!(matches!(
            apply_file(
                &path,
                request(
                    "(",
                    "x",
                    &invalid,
                    fingerprint(&original),
                    &[0],
                    &untouched_backups,
                    None
                )
            ),
            Err(ReplaceError::InvalidPattern(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!untouched_backups.exists());
        assert!(matches!(
            validate_pattern("(", &invalid),
            Err(ReplaceError::InvalidPattern(_))
        ));

        // Look-around and backreferences are honestly rejected by regex-lite.
        assert!(matches!(
            validate_pattern("(?=foo)", &invalid),
            Err(ReplaceError::InvalidPattern(message)) if message.contains("look-around")
        ));
        assert!(matches!(
            validate_pattern(r"(a)\1", &invalid),
            Err(ReplaceError::InvalidPattern(message)) if message.contains("backreference")
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn multiline_regex_preview_apply_and_undo() {
        let dir = test_dir("multiline-regex");
        let path = dir.join("doc.md");
        let original = "before\nfoo\nbar\nafter\n";
        fs::write(&path, original).unwrap();
        let options = ReplaceOptions {
            regex: true,
            ..ReplaceOptions::default()
        };
        let backups = dir.join("backups");

        let scan = scan_one(&path, r"foo\nbar", "baz", &options, 10);
        assert_eq!(scan.matches.len(), 1);
        let preview = &scan.matches[0];
        assert_eq!(preview.line, 1);
        assert_eq!(preview.before, "foo\nbar");
        assert_eq!((preview.rel_start, preview.rel_end), (0, 7));
        assert_eq!(preview.after(), "baz");

        let entry = apply_file(
            &path,
            request(
                r"foo\nbar",
                "baz",
                &options,
                scan.fingerprint,
                &[0],
                &backups,
                None,
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "before\nbaz\nafter\n");
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        // A match ending on a newline keeps that newline in the preview so the
        // highlighted span still covers every removed byte.
        let scan = scan_one(&path, r"foo\n", "joined ", &options, 10);
        assert_eq!(scan.matches[0].before, "foo\n");
        assert_eq!(scan.matches[0].after(), "joined ");

        // Zero-width regex matches are skipped instead of producing no-op
        // (or exploding) replacement counts.
        assert!(scan_one(&path, "^", "x", &options, 10).matches.is_empty());
        assert!(scan_one(&path, r"z*", "x", &options, 10).matches.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preserve_case_rules_map_matched_style_onto_replacement() {
        assert_eq!(preserve_case("HELLO", "world"), "WORLD");
        assert_eq!(preserve_case("Hello", "world"), "World");
        assert_eq!(preserve_case("hello", "WORLD"), "world");
        assert_eq!(preserve_case("Hello", "FOO BAR"), "Foo bar");
        assert_eq!(preserve_case("Hello", "foo bar"), "Foo bar");
        assert_eq!(preserve_case("Hello", "123abc"), "123Abc");
        assert_eq!(preserve_case("HeLLo", "world"), "world");
        assert_eq!(preserve_case("123", "world"), "world");
        assert_eq!(preserve_case("A", "world"), "WORLD");
        assert_eq!(preserve_case("a", "WORLD"), "world");
        assert_eq!(preserve_case("ÉCOLE", "école"), "ÉCOLE");
        assert_eq!(preserve_case("Straße", "STRASSE"), "Strasse");
        assert_eq!(preserve_case("straße", "STRASSE"), "strasse");
        assert_eq!(preserve_case("STRASSE", "straße"), "STRASSE");

        let dir = test_dir("preserve-case");
        let path = dir.join("doc.md");
        let original = "hello Hello HELLO hELLO\n";
        fs::write(&path, original).unwrap();
        let options = ReplaceOptions {
            preserve_case: true,
            ..ReplaceOptions::default()
        };
        let backups = dir.join("backups");
        let scan = scan_one(&path, "hello", "world", &options, 10);
        assert_eq!(scan.matches.len(), 4);
        assert_eq!(scan.matches[0].replacement, "world");
        assert_eq!(scan.matches[1].replacement, "World");
        assert_eq!(scan.matches[2].replacement, "WORLD");
        assert_eq!(scan.matches[3].replacement, "world");
        let entry = apply_file(
            &path,
            request(
                "hello",
                "world",
                &options,
                scan.fingerprint,
                &[0, 1, 2, 3],
                &backups,
                None,
            ),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "world World WORLD world\n"
        );
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        // Capture expansion happens before case preservation.
        let regex_preserve = ReplaceOptions {
            regex: true,
            preserve_case: true,
            ..ReplaceOptions::default()
        };
        let regex_path = dir.join("regex.md");
        fs::write(&regex_path, "hello\nHello\nHELLO\nhELLO\n").unwrap();
        let scan = scan_file(&regex_path, r"(?m)^(h\w+).*$", "$1-x", &regex_preserve, 10)
            .unwrap()
            .unwrap();
        assert_eq!(scan.matches[0].replacement, "hello-x");
        assert_eq!(scan.matches[1].replacement, "Hello-x");
        assert_eq!(scan.matches[2].replacement, "HELLO-X");
        assert_eq!(scan.matches[3].replacement, "hELLO-x");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nfc_matches_canonical_equivalents_and_restores_original_bytes_on_undo() {
        let dir = test_dir("nfc");
        let path = dir.join("doc.md");
        let original = "cafe\u{301} and café\n".as_bytes().to_vec();
        fs::write(&path, &original).unwrap();
        let backups = dir.join("backups");
        let defaults = ReplaceOptions::default();
        // Without NFC only the already composed spelling matches.
        let scan = scan_one(&path, "café", "tea", &defaults, 10);
        assert_eq!(scan.matches.len(), 1);
        assert_eq!(scan.matches[0].before, "cafe\u{301} and café");

        let nfc_options = ReplaceOptions {
            nfc: true,
            ..ReplaceOptions::default()
        };
        let scan = scan_one(&path, "café", "tea", &nfc_options, 10);
        assert_eq!(scan.matches.len(), 2);
        assert_eq!(scan.matches[0].before, "café and café");
        assert_eq!(scan.matches[0].after(), "tea and café");
        // A decomposed query also matches both forms when NFC is on.
        let decomposed_query = "cafe\u{301}";
        assert_eq!(
            find_matches_with("café", decomposed_query, &nfc_options).unwrap(),
            vec![0..5]
        );
        assert!(
            find_matches_with("café", decomposed_query, &defaults)
                .unwrap()
                .is_empty()
        );

        // Whole untouched text is written NFC when the option is enabled;
        // undo restores the exact original (decomposed) bytes.
        let entry = apply_file(
            &path,
            request(
                "café",
                "tea",
                &nfc_options,
                scan.fingerprint,
                &[0],
                &backups,
                None,
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "tea and café\n");
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);

        // Replacement itself is NFC-normalized when the option is enabled,
        // and untouched when it is disabled.
        let scan = scan_one(&path, "and", "cafe\u{301}!", &nfc_options, 10);
        let entry = apply_file(
            &path,
            request(
                "and",
                "cafe\u{301}!",
                &nfc_options,
                scan.fingerprint,
                &[0],
                &backups,
                None,
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "café café! café\n");
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);

        let scan = scan_one(&path, "and", "cafe\u{301}!", &defaults, 10);
        let entry = apply_file(
            &path,
            request(
                "and",
                "cafe\u{301}!",
                &defaults,
                scan.fingerprint,
                &[0],
                &backups,
                None,
            ),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "cafe\u{301} cafe\u{301}! café\n"
        );
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nfc_whole_word_and_regex_on_decomposed_text() {
        let nfc_word = ReplaceOptions {
            nfc: true,
            whole_word: true,
            ..ReplaceOptions::default()
        };
        let text = "cafe\u{301} cafés";
        let spans = find_matches_with(text, "café", &nfc_word).unwrap();
        assert_eq!(spans, vec![0..5]);
        let regex_nfc = ReplaceOptions {
            regex: true,
            nfc: true,
            ..ReplaceOptions::default()
        };
        let spans = find_matches_with(text, "^café", &regex_nfc).unwrap();
        assert_eq!(spans, vec![0..5]);
    }

    #[test]
    fn regex_preserves_bom_and_crlf_then_undo_restores_bytes() {
        let dir = test_dir("regex-bom");
        let path = dir.join("bom.md");
        let original = "\u{feff}# 标题\r\nHello World\r\nsecond hello\r\n"
            .as_bytes()
            .to_vec();
        fs::write(&path, &original).unwrap();
        let backups = dir.join("backups");
        let options = ReplaceOptions {
            regex: true,
            ..ReplaceOptions::default()
        };
        let scan = scan_one(&path, "hello", "你好", &options, 10);
        assert_eq!(scan.matches.len(), 2);
        let entry = apply_file(
            &path,
            request(
                "hello",
                "你好",
                &options,
                scan.fingerprint,
                &[0, 1],
                &backups,
                None,
            ),
        )
        .unwrap();
        let after = fs::read(&path).unwrap();
        assert!(after.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(
            String::from_utf8(after).unwrap(),
            "\u{feff}# 标题\r\n你好 World\r\nsecond 你好\r\n"
        );
        undo_entry(&entry).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn multi_step_undo_stack_survives_restart_and_keeps_conflicts_for_retry() {
        let dir = test_dir("undo-stack");
        let a = dir.join("a.md");
        let b = dir.join("b.md");
        fs::write(&a, "one foo two foo\n").unwrap();
        fs::write(&b, "foo b\n").unwrap();
        let backups = dir.join("backups");
        let options = ReplaceOptions::default();

        // Operation 1: replace all matches in a.
        let op1 = new_operation_id();
        let scan = scan_one(&a, "foo", "bar", &options, 10);
        let a1 = apply_file(
            &a,
            request(
                "foo",
                "bar",
                &options,
                scan.fingerprint,
                &[0, 1],
                &backups,
                Some(&op1),
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "one bar two bar\n");

        // Operation 2: replace a and b together.
        let op2 = new_operation_id();
        assert_ne!(op1, op2);
        let scan_a = scan_one(&a, "bar", "baz", &options, 10);
        let scan_b = scan_one(&b, "foo", "baz", &options, 10);
        let a2 = apply_file(
            &a,
            request(
                "bar",
                "baz",
                &options,
                scan_a.fingerprint,
                &[0, 1],
                &backups,
                Some(&op2),
            ),
        )
        .unwrap();
        let b2 = apply_file(
            &b,
            request(
                "foo",
                "baz",
                &options,
                scan_b.fingerprint,
                &[0],
                &backups,
                Some(&op2),
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "one baz two baz\n");
        assert_eq!(fs::read_to_string(&b).unwrap(), "baz b\n");
        assert_eq!(fs::read(&a1.backup_path).unwrap(), b"one foo two foo\n");
        assert_eq!(fs::read(&a2.backup_path).unwrap(), b"one bar two bar\n");
        assert_eq!(fs::read(&b2.backup_path).unwrap(), b"foo b\n");

        // Simulated restart: load operations from disk, newest first for undo.
        let loaded = load_operations(&backups);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, op1);
        assert_eq!(loaded[0].entries, vec![a1.clone()]);
        assert_eq!(loaded[1].id, op2);
        assert_eq!(loaded[1].entries, vec![a2.clone(), b2.clone()]);

        // Undo op2 file by file; a conflict on a keeps that entry and stops
        // older operations from being exposed until it is resolved.
        let mut remaining = loaded[1].entries.clone();
        undo_entry(&remaining[0]).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "one bar two bar\n");
        remaining.remove(0);
        update_operation(
            &backups,
            &BackupOperation {
                id: op2.clone(),
                entries: remaining.clone(),
            },
        )
        .unwrap();
        let loaded = load_operations(&backups);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[1].id, op2);
        assert_eq!(loaded[1].entries, vec![b2.clone()]);

        // Make b conflict with external edits.
        fs::write(&b, "external edit\n").unwrap();
        assert!(matches!(undo_entry(&b2), Err(ReplaceError::Conflict)));
        assert!(b2.backup_path.exists());
        assert_eq!(fs::read_to_string(&b).unwrap(), "external edit\n");

        // Retry after the external change is reverted to the replaced bytes.
        fs::write(&b, "baz b\n").unwrap();
        undo_entry(&loaded[1].entries[0]).unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "foo b\n");
        update_operation(
            &backups,
            &BackupOperation {
                id: op2.clone(),
                entries: Vec::new(),
            },
        )
        .unwrap();
        let loaded = load_operations(&backups);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, op1);

        // Next undo reaches op1 (earlier operation is still available).
        undo_entry(&loaded[0].entries[0]).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "one foo two foo\n");
        update_operation(
            &backups,
            &BackupOperation {
                id: op1.clone(),
                entries: Vec::new(),
            },
        )
        .unwrap();
        assert!(load_operations(&backups).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_operation_id_and_failed_write_roll_back_manifest() {
        let dir = test_dir("manifest-rollback");
        let path = dir.join("doc.md");
        fs::write(&path, "hello\n").unwrap();
        let backups = dir.join("backups");
        let options = ReplaceOptions::default();
        let scan = scan_one(&path, "hello", "bye", &options, 10);
        assert!(matches!(
            apply_file(
                &path,
                request(
                    "hello",
                    "bye",
                    &options,
                    scan.fingerprint,
                    &[0],
                    &backups,
                    Some("../escape")
                )
            ),
            Err(ReplaceError::Backup(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello\n");
        assert!(!backups.join(OPERATIONS_DIR).join("../escape.tsv").exists());
        assert!(load_operations(&backups).is_empty());

        // Corrupt manifest lines are skipped by the loader; missing backup
        // files drop only their own entries.
        let op = new_operation_id();
        let scan = scan_one(&path, "hello", "bye", &options, 10);
        let entry = apply_file(
            &path,
            request(
                "hello",
                "bye",
                &options,
                scan.fingerprint,
                &[0],
                &backups,
                Some(&op),
            ),
        )
        .unwrap();
        fs::write(
            backups.join(OPERATIONS_DIR).join("zzzz-bad.tsv"),
            "broken\n",
        )
        .unwrap();
        let loaded = load_operations(&backups);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].entries, vec![entry.clone()]);
        fs::remove_file(&entry.backup_path).unwrap();
        assert!(load_operations(&backups).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
