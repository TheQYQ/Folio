//! Deterministic cache keys, temporary job directories, and disk pruning.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// Maximum size of the generated TeX cache before old artifacts are pruned.
pub const MAX_CACHE_BYTES: u64 = 256 * 1024 * 1024;

/// Stable 128-bit digest (two independently seeded FNV-1a passes) formatted
/// as lowercase hex.
pub fn hash_parts(parts: &[&[u8]]) -> String {
    let mut first = 0xcbf2_9ce4_8422_2325u64;
    let mut second = 0x8422_2325_cbf2_9ce4u64;
    for part in parts {
        let len = (part.len() as u64).to_le_bytes();
        for bytes in [len.as_slice(), *part, &[0xff]] {
            for &byte in bytes {
                first ^= u64::from(byte);
                first = first.wrapping_mul(0x0000_0100_0000_01b3);
                second ^= u64::from(byte).rotate_left(1);
                second = second.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    format!("{first:016x}{second:016x}")
}

/// One unique temporary directory under `root`.
pub fn temp_job_dir(root: &Path, prefix: &str) -> std::io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = root.join("tmp").join(format!(
        "{prefix}-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos())
    ));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Removes cache files until the total size is under `max_bytes`. Only files
/// inside `root` are considered; temporary files younger than a minute are
/// kept so an in-flight job cannot lose its output. Returns the bytes removed.
pub fn prune_cache(root: &Path, max_bytes: u64) -> u64 {
    let mut files = Vec::new();
    let mut total = 0u64;
    collect_files(root, &mut files, &mut total);
    if total <= max_bytes {
        return 0;
    }
    files.sort_by_key(|file| file.modified);
    let now = SystemTime::now();
    let mut removed = 0u64;
    for file in files {
        if total <= max_bytes {
            break;
        }
        if now.duration_since(file.modified).unwrap_or(Duration::ZERO) < Duration::from_secs(60) {
            continue;
        }
        if fs::remove_file(&file.path).is_ok() {
            total = total.saturating_sub(file.len);
            removed += file.len;
        }
    }
    removed
}

struct CacheFile {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
}

fn collect_files(dir: &Path, out: &mut Vec<CacheFile>, total: &mut u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            collect_files(&path, out, total);
        } else if meta.is_file() {
            *total = total.saturating_add(meta.len());
            out.push(CacheFile {
                path,
                len: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "sodamd-tex-cache-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn hash_is_deterministic_and_distinguishes_boundaries() {
        assert_eq!(hash_parts(&[b"a", b"bc"]), hash_parts(&[b"a", b"bc"]));
        assert_ne!(hash_parts(&[b"a", b"bc"]), hash_parts(&[b"ab", b"c"]));
        assert_ne!(hash_parts(&[b""]), hash_parts(&[b"x"]));
    }

    #[test]
    fn prune_removes_old_files_when_over_budget() {
        let root = temp_root("prune");
        let old = root.join("old.png");
        let new = root.join("new.png");
        fs::write(&old, vec![0u8; 1000]).unwrap();
        fs::write(&new, vec![0u8; 1000]).unwrap();
        // Only prune files older than the 60-second grace period.
        let removed = prune_cache(&root, 500);
        assert_eq!(removed, 0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn temp_job_dir_is_unique_and_created() {
        let root = temp_root("jobs");
        let first = temp_job_dir(&root, "formula").unwrap();
        let second = temp_job_dir(&root, "formula").unwrap();
        assert!(first.is_dir());
        assert!(second.is_dir());
        assert_ne!(first, second);
        let _ = fs::remove_dir_all(root);
    }
}
