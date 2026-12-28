//! Discovery of a local TeX Live installation.
//!
//! Only executable paths and a small fingerprint are stored. The app never
//! copies or links TeX Live binaries; they are invoked as external tools.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Executables needed by the Markdown formula renderer and `.tex` compiler.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TexTools {
    pub bin_dir: Option<PathBuf>,
    pub latex: Option<PathBuf>,
    pub dvipng: Option<PathBuf>,
    pub latexmk: Option<PathBuf>,
    pub pdflatex: Option<PathBuf>,
    pub xelatex: Option<PathBuf>,
    pub lualatex: Option<PathBuf>,
    /// Cheap fingerprint of the resolved tools, folded into cache keys.
    pub fingerprint: String,
}

impl TexTools {
    /// Whether formulas can be rendered through TeX Live.
    pub fn formula_ready(&self) -> bool {
        self.latex.is_some() && self.dvipng.is_some()
    }

    /// Whether at least one PDF document engine is available.
    pub fn document_ready(&self) -> bool {
        self.latexmk.is_some()
            || self.pdflatex.is_some()
            || self.xelatex.is_some()
            || self.lualatex.is_some()
    }

    /// Names of the tools missing for formula rendering.
    pub fn missing_formula(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.latex.is_none() {
            missing.push("latex");
        }
        if self.dvipng.is_none() {
            missing.push("dvipng");
        }
        missing
    }

    /// Finds the executable for a document engine.
    pub fn engine_path(&self, engine: crate::tex::document::Engine) -> Option<&Path> {
        match engine {
            crate::tex::document::Engine::PdfLatex => self.pdflatex.as_deref(),
            crate::tex::document::Engine::XeLatex => self.xelatex.as_deref(),
            crate::tex::document::Engine::LuaLatex => self.lualatex.as_deref(),
            crate::tex::document::Engine::Auto => None,
        }
    }
}

/// Discovers TeX Live executables from the configured directory, `PATH`,
/// and common Windows TeX Live locations.
pub fn discover(override_dir: &str) -> TexTools {
    let mut dirs = Vec::new();
    let trimmed = override_dir.trim();
    if !trimmed.is_empty() {
        dirs.push(PathBuf::from(trimmed));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    #[cfg(windows)]
    {
        for root in [r"C:\texlive", r"D:\texlive", r"C:\Program Files\texlive"] {
            if let Ok(years) = fs::read_dir(root) {
                let mut years: Vec<PathBuf> = years
                    .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                    .filter(|path| path.is_dir())
                    .collect();
                years.sort();
                years.reverse();
                for year in years {
                    dirs.push(year.join("bin").join("windows"));
                }
            }
        }
    }
    dedup_paths(&mut dirs);

    let latex = find_tool(&dirs, "latex");
    let dvipng = find_tool(&dirs, "dvipng");
    let latexmk = find_tool(&dirs, "latexmk");
    let pdflatex = find_tool(&dirs, "pdflatex");
    let xelatex = find_tool(&dirs, "xelatex");
    let lualatex = find_tool(&dirs, "lualatex");
    let bin_dir = [&latex, &dvipng, &latexmk, &pdflatex, &xelatex, &lualatex]
        .into_iter()
        .flatten()
        .filter_map(|path| path.parent().map(Path::to_path_buf))
        .next();
    let fingerprint = fingerprint(&latex, &dvipng, &latexmk, &pdflatex, &xelatex, &lualatex);
    TexTools {
        bin_dir,
        latex,
        dvipng,
        latexmk,
        pdflatex,
        xelatex,
        lualatex,
        fingerprint,
    }
}

fn dedup_paths(paths: &mut Vec<PathBuf>) {
    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
}

fn find_tool(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    for dir in dirs {
        for candidate in tool_names(name) {
            let path = dir.join(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(windows)]
fn tool_names(name: &str) -> Vec<OsString> {
    let mut names: Vec<OsString> = [".exe", ".cmd", ".bat"]
        .into_iter()
        .map(|suffix| OsString::from(format!("{name}{suffix}")))
        .collect();
    names.push(OsString::from(name));
    names
}

#[cfg(not(windows))]
fn tool_names(name: &str) -> Vec<OsString> {
    vec![OsString::from(name)]
}

#[allow(clippy::too_many_arguments)]
fn fingerprint(
    latex: &Option<PathBuf>,
    dvipng: &Option<PathBuf>,
    latexmk: &Option<PathBuf>,
    pdflatex: &Option<PathBuf>,
    xelatex: &Option<PathBuf>,
    lualatex: &Option<PathBuf>,
) -> String {
    let mut out = String::new();
    for path in [latex, dvipng, latexmk, pdflatex, xelatex, lualatex]
        .into_iter()
        .flatten()
    {
        out.push_str(&path.to_string_lossy());
        out.push('|');
        if let Ok(meta) = fs::metadata(path) {
            out.push_str(&meta.len().to_string());
            out.push('|');
            if let Ok(modified) = meta.modified()
                && let Ok(time) = modified.duration_since(UNIX_EPOCH)
            {
                out.push_str(&time.as_secs().to_string());
            }
        }
        out.push(';');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "sodamd-tex-tools-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fake_tool(dir: &Path, name: &str) {
        fs::write(
            dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
            b"fake",
        )
        .unwrap();
    }

    #[test]
    fn custom_directory_is_searched_before_fallback() {
        let temp = TempDir::new("override");
        fake_tool(&temp.0, "latex");
        fake_tool(&temp.0, "dvipng");
        let tools = discover(temp.0.to_str().unwrap());
        assert!(tools.formula_ready());
        assert!(tools.latex.as_ref().is_some_and(|p| p.starts_with(&temp.0)));
        assert!(
            tools
                .dvipng
                .as_ref()
                .is_some_and(|p| p.starts_with(&temp.0))
        );
        assert_eq!(tools.missing_formula(), Vec::<&str>::new());
    }

    #[test]
    fn missing_formula_tools_are_reported() {
        let empty = TexTools::default();
        assert!(!empty.formula_ready());
        assert!(!empty.document_ready());
        assert_eq!(empty.missing_formula(), vec!["latex", "dvipng"]);
        let only_latex = TexTools {
            latex: Some(PathBuf::from("latex")),
            ..TexTools::default()
        };
        assert_eq!(only_latex.missing_formula(), vec!["dvipng"]);
    }

    #[test]
    fn document_engine_lookup_matches_fields() {
        let tools = TexTools {
            latexmk: Some(PathBuf::from("latexmk")),
            pdflatex: Some(PathBuf::from("pdflatex")),
            xelatex: Some(PathBuf::from("xelatex")),
            ..TexTools::default()
        };
        use crate::tex::document::Engine;
        assert!(tools.document_ready());
        assert_eq!(
            tools.engine_path(Engine::PdfLatex),
            Some(Path::new("pdflatex"))
        );
        assert_eq!(
            tools.engine_path(Engine::XeLatex),
            Some(Path::new("xelatex"))
        );
        assert_eq!(tools.engine_path(Engine::LuaLatex), None);
        assert_eq!(tools.engine_path(Engine::Auto), None);
    }

    #[test]
    fn fingerprint_changes_when_tool_file_changes() {
        let temp = TempDir::new("fingerprint");
        fake_tool(&temp.0, "latex");
        fake_tool(&temp.0, "dvipng");
        let first = discover(temp.0.to_str().unwrap()).fingerprint;
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(
            temp.0
                .join(format!("latex{}", std::env::consts::EXE_SUFFIX)),
            b"different",
        )
        .unwrap();
        let second = discover(temp.0.to_str().unwrap()).fingerprint;
        assert_ne!(first, second);
        assert!(!first.is_empty());
    }
}
