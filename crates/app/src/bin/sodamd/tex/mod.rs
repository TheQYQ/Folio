//! Optional TeX Live integration: formula rendering and `.tex` compilation.
//!
//! TeX Live is an external, user-installed runtime. Nothing from TeX Live is
//! bundled or linked into SodaMD; when the tools are missing or fail, callers
//! keep the built-in TeX subset and source fallback. Formula rendering uses
//! `latex` + `dvipng` (DVI -> transparent PNG), while `.tex` documents use
//! `latexmk` when present and otherwise the selected engine directly.

pub mod cache;
pub mod document;
pub mod formula;
pub mod process;
pub mod service;
pub mod tools;

use std::path::PathBuf;

/// Default preamble available to Markdown formulas. Users can edit it in the
/// settings panel to load additional TeX Live packages or define macros.
pub const DEFAULT_PREAMBLE: &str = sodamd_config::DEFAULT_LATEX_PREAMBLE;

/// Cache schema version; bump whenever the generated wrapper or artifact
/// format changes so stale files are ignored.
pub const CACHE_SCHEMA: &str = "sodamd-tex-1";

/// Root directory for TeX caches and build snapshots.
pub fn cache_root() -> PathBuf {
    sodamd_config::config_path()
        .and_then(|path| path.parent().map(|dir| dir.join("latex-cache")))
        .unwrap_or_else(|| std::env::temp_dir().join("sodamd-latex-cache"))
}
