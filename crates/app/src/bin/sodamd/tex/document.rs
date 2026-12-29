//! Compiles `.tex` documents with a local TeX Live installation.
//!
//! The current editor buffer is snapshotted into a private build directory so
//! unsaved changes compile without touching the user's document directory.
//! Commands run with the document directory as cwd, keeping relative `\input`
//! and image paths usable.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::cache::{self, MAX_CACHE_BYTES};
use super::process::{self, CommandSpec, Runner, SystemRunner};
use super::tools::TexTools;

const COMPILE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_DIAGNOSTICS: usize = 50;

/// Explicit document engine selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    Auto,
    PdfLatex,
    XeLatex,
    LuaLatex,
}

impl Engine {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "pdflatex" => Self::PdfLatex,
            "xelatex" => Self::XeLatex,
            "lualatex" => Self::LuaLatex,
            _ => Self::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::PdfLatex => "pdfLaTeX",
            Self::XeLatex => "XeLaTeX",
            Self::LuaLatex => "LuaLaTeX",
        }
    }
}

/// One compiler diagnostic extracted from the TeX log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub message: String,
}

/// Inputs for compiling one document buffer.
#[derive(Clone, Debug)]
pub struct CompileRequest {
    pub source_path: PathBuf,
    pub text: String,
    /// Preference value: `"auto"`, `"pdflatex"`, `"xelatex"` or `"lualatex"`.
    pub engine_setting: String,
    pub build_root: PathBuf,
    pub tools: TexTools,
}

/// Result of a document compile attempt.
#[derive(Clone, Debug)]
pub struct CompileOutcome {
    pub success: bool,
    pub pdf: Option<PathBuf>,
    pub log: Option<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
    pub log_tail: String,
    pub summary: String,
}

/// Compiles with the operating system process runner.
pub fn compile_document(request: &CompileRequest) -> CompileOutcome {
    compile_document_with(request, &SystemRunner)
}

/// Compiles with an injected runner (used by tests).
/// Where a document compile writes its snapshot and engine outputs.
struct BuildLayout {
    source_dir: PathBuf,
    build_dir: PathBuf,
    snapshot: PathBuf,
    stem: String,
}

impl BuildLayout {
    fn prepare(request: &CompileRequest) -> Result<Self, String> {
        let source_dir = request
            .source_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let doc_hash = cache::hash_parts(&[
            b"sodamd-document-v1",
            request.source_path.to_string_lossy().as_bytes(),
        ]);
        let build_dir = request.build_root.join(&doc_hash);
        let _ = fs::remove_dir_all(&build_dir);
        fs::create_dir_all(&build_dir)
            .map_err(|error| format!("Cannot create build directory: {error}"))?;
        let file_name = request
            .source_path
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_else(|| OsString::from("document.tex"));
        let stem = request
            .source_path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document".to_owned());
        let snapshot = build_dir.join(&file_name);
        fs::write(&snapshot, request.text.as_bytes())
            .map_err(|error| format!("Cannot write document snapshot: {error}"))?;
        Ok(Self {
            source_dir,
            build_dir,
            snapshot,
            stem,
        })
    }

    fn log_path(&self) -> PathBuf {
        self.build_dir.join(format!("{}.log", self.stem))
    }

    fn pdf_path(&self) -> PathBuf {
        self.build_dir.join(format!("{}.pdf", self.stem))
    }
}

/// Runs the compile command selected by the request: latexmk when present,
/// otherwise the chosen engine twice at most when the log asks for a rerun.
fn run_compile(
    request: &CompileRequest,
    runner: &dyn Runner,
    layout: &BuildLayout,
    engine: Engine,
) -> Result<process::ProcessOutput, String> {
    let env = [(OsString::from("max_print_line"), OsString::from("1000"))];
    if let Some(latexmk) = &request.tools.latexmk {
        let args = latexmk_args(&layout.snapshot, &layout.build_dir, engine);
        return Ok(runner.run(&CommandSpec {
            program: latexmk,
            args: &args,
            cwd: &layout.source_dir,
            env: &env,
            timeout: COMPILE_TIMEOUT,
        }));
    }
    let Some(program) = request.tools.engine_path(engine).map(Path::to_path_buf) else {
        return Err(format!("TeX engine {} is not installed.", engine.label()));
    };
    let mut runs = 0;
    loop {
        runs += 1;
        let args = engine_args(&layout.snapshot, &layout.build_dir);
        let output = runner.run(&CommandSpec {
            program: &program,
            args: &args,
            cwd: &layout.source_dir,
            env: &env,
            timeout: COMPILE_TIMEOUT,
        });
        if !output.success() || runs >= 2 {
            return Ok(output);
        }
        let text = process::read_tail(&layout.log_path(), process::MAX_LOG_TAIL_BYTES);
        if !needs_rerun(&text) {
            return Ok(output);
        }
    }
}

/// Rewrites diagnostics that name the temporary snapshot back to the source
/// path the user opened.
fn remap_diagnostic_files(
    diagnostics: &mut [super::document::Diagnostic],
    snapshot: &Path,
    source_path: &Path,
) {
    let snapshot_text = snapshot.to_string_lossy().into_owned();
    let source_text = source_path.to_string_lossy().into_owned();
    for diagnostic in diagnostics {
        if let Some(file) = &mut diagnostic.file
            && (file.eq_ignore_ascii_case(&snapshot_text)
                || file
                    .replace('/', "\\")
                    .eq_ignore_ascii_case(&snapshot_text.replace('/', "\\")))
        {
            *file = source_text.clone();
        }
    }
}

/// Picks the human-readable summary shown in the compile dialog.
fn compile_summary(
    output: &process::ProcessOutput,
    diagnostics: &[Diagnostic],
    success: bool,
) -> String {
    if success {
        return "Document compiled successfully.".to_owned();
    }
    if output.timed_out {
        return "TeX compilation timed out.".to_owned();
    }
    if let Some(error) = &output.io_error {
        return error.clone();
    }
    if !output.success() {
        return diagnostics
            .first()
            .map(|diagnostic| diagnostic.message.clone())
            .or_else(|| {
                output
                    .stderr
                    .lines()
                    .chain(output.stdout.lines())
                    .find(|line| !line.trim().is_empty())
                    .map(str::trim)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| format!("TeX compilation failed ({}).", output.summary()));
    }
    "TeX finished but no PDF was produced.".to_owned()
}

pub fn compile_document_with(request: &CompileRequest, runner: &dyn Runner) -> CompileOutcome {
    if request.tools.latexmk.is_none()
        && request
            .tools
            .engine_path(resolve_engine(&request.text, &request.engine_setting))
            .is_none()
    {
        return stale_failure(
            "No TeX Live PDF engine was found. Install TeX Live or set its bin directory in Settings.".to_owned(),
        );
    }
    let layout = match BuildLayout::prepare(request) {
        Ok(layout) => layout,
        Err(error) => return stale_failure(error),
    };
    let engine = resolve_engine(&request.text, &request.engine_setting);
    let output = match run_compile(request, runner, &layout, engine) {
        Ok(output) => output,
        Err(error) => return stale_failure(error),
    };
    let log_path = layout.log_path();
    let pdf_path = layout.pdf_path();
    let log_tail = process::read_tail(&log_path, process::MAX_LOG_TAIL_BYTES);
    let mut diagnostics = parse_diagnostics(&log_tail);
    remap_diagnostic_files(&mut diagnostics, &layout.snapshot, &request.source_path);
    let pdf_ok = pdf_path.metadata().is_ok_and(|meta| meta.len() > 0);
    let success = output.success() && pdf_ok;
    let summary = compile_summary(&output, &diagnostics, success);
    let outcome = CompileOutcome {
        success,
        pdf: (success || pdf_ok).then_some(pdf_path),
        log: log_path.exists().then_some(log_path),
        diagnostics,
        log_tail: process::tail_lines(&log_tail, 80),
        summary,
    };
    let _ = cache::prune_cache(&request.build_root, MAX_CACHE_BYTES);
    outcome
}

fn stale_failure(summary: String) -> CompileOutcome {
    CompileOutcome {
        success: false,
        pdf: None,
        log: None,
        diagnostics: Vec::new(),
        log_tail: String::new(),
        summary,
    }
}

/// Chooses the explicit engine from magic comments, the preference, or the
/// document's preamble.
pub fn resolve_engine(text: &str, setting: &str) -> Engine {
    if let Some(engine) = magic_engine(text) {
        return engine;
    }
    let configured = Engine::parse(setting);
    if configured != Engine::Auto {
        return configured;
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("\\usepackage{fontspec}")
        || lower.contains("\\usepackage[") && lower.contains("fontspec}")
        || lower.contains("fontspec")
        || lower.contains("ctex")
        || lower.contains("xecjk")
        || lower.contains("unicode-math")
    {
        Engine::XeLatex
    } else {
        Engine::PdfLatex
    }
}

fn magic_engine(text: &str) -> Option<Engine> {
    for line in text.lines().take(40) {
        let trimmed = line.trim();
        if !trimmed.starts_with('%') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let Some(position) = lower.find("!tex") else {
            continue;
        };
        let rest = trimmed[position + 4..].trim_start();
        let lower_rest = rest.to_ascii_lowercase();
        let after_program = if lower_rest.starts_with("program") {
            rest.get("program".len()..)
        } else if lower_rest.starts_with("ts-program") {
            rest.get("ts-program".len()..)
        } else {
            None
        }?;
        let value = after_program.trim_start().strip_prefix('=')?.trim();
        let word = value
            .split(|character: char| character.is_whitespace() || character == '-')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match word.as_str() {
            "pdflatex" => return Some(Engine::PdfLatex),
            "xelatex" => return Some(Engine::XeLatex),
            "lualatex" => return Some(Engine::LuaLatex),
            _ => {}
        }
    }
    None
}

fn engine_flag(engine: Engine) -> &'static str {
    match engine {
        Engine::PdfLatex | Engine::Auto => "-pdf",
        Engine::XeLatex => "-xelatex",
        Engine::LuaLatex => "-lualatex",
    }
}

fn latexmk_args(snapshot: &Path, build_dir: &Path, engine: Engine) -> Vec<OsString> {
    vec![
        OsString::from(engine_flag(engine)),
        OsString::from("-interaction=nonstopmode"),
        OsString::from("-halt-on-error"),
        OsString::from("-file-line-error"),
        OsString::from(format!("-outdir={}", build_dir.display())),
        OsString::from("-latexoption=-no-shell-escape"),
        snapshot.as_os_str().to_os_string(),
    ]
}

fn engine_args(snapshot: &Path, build_dir: &Path) -> Vec<OsString> {
    vec![
        OsString::from("-no-shell-escape"),
        OsString::from("-interaction=nonstopmode"),
        OsString::from("-halt-on-error"),
        OsString::from("-file-line-error"),
        OsString::from(format!("-output-directory={}", build_dir.display())),
        snapshot.as_os_str().to_os_string(),
    ]
}

fn needs_rerun(log: &str) -> bool {
    log.contains("Rerun to get")
        || log.contains("Label(s) may have changed")
        || log.contains("There were undefined references")
}

/// Parses `-file-line-error` and classic `! ...` diagnostics from a TeX log.
pub fn parse_diagnostics(log: &str) -> Vec<Diagnostic> {
    let lines: Vec<&str> = log.lines().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < lines.len() && out.len() < MAX_DIAGNOSTICS {
        let line = lines[index].trim_end_matches('\r');
        if let Some(diagnostic) = parse_file_line(line) {
            if !out.contains(&diagnostic) {
                out.push(diagnostic);
            }
            index += 1;
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with('!') {
            let message = trimmed
                .trim_start_matches('!')
                .trim()
                .chars()
                .take(500)
                .collect::<String>();
            let mut diagnostic = Diagnostic {
                file: None,
                line: None,
                message,
            };
            for look in lines.iter().skip(index + 1).take(6) {
                let candidate = look.trim();
                if let Some(rest) = candidate.strip_prefix("l.") {
                    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                    if let Ok(line_no) = digits.parse::<u32>() {
                        diagnostic.line = Some(line_no);
                        break;
                    }
                }
            }
            if !out.contains(&diagnostic) {
                out.push(diagnostic);
            }
        }
        index += 1;
    }
    out
}

fn parse_file_line(line: &str) -> Option<Diagnostic> {
    if line.trim_start().starts_with('!') {
        return None;
    }
    for (index, _) in line.match_indices(':') {
        let rest = &line[index + 1..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            continue;
        }
        let after_digits = &rest[digits.len()..];
        if !after_digits.starts_with(':') {
            continue;
        }
        let file = line[..index].trim();
        if file.is_empty() || file.len() > 500 {
            continue;
        }
        let line_no = digits.parse::<u32>().ok();
        let message = after_digits[1..].trim();
        if message.is_empty() {
            continue;
        }
        return Some(Diagnostic {
            file: Some(file.to_owned()),
            line: line_no,
            message: message.chars().take(500).collect(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tex::process::ProcessOutput;
    use std::sync::Mutex;

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(tag: &str) -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "sodamd-doc-test-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ready_tools() -> TexTools {
        TexTools {
            latexmk: Some(PathBuf::from("latexmk")),
            pdflatex: Some(PathBuf::from("pdflatex")),
            xelatex: Some(PathBuf::from("xelatex")),
            lualatex: Some(PathBuf::from("lualatex")),
            fingerprint: "tools".to_owned(),
            ..TexTools::default()
        }
    }

    struct MockCompileRunner {
        success: bool,
        calls: Mutex<Vec<Vec<String>>>,
    }

    impl Runner for MockCompileRunner {
        fn run(&self, spec: &CommandSpec<'_>) -> ProcessOutput {
            let args: Vec<String> = spec
                .args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            self.calls.lock().unwrap().push(args.clone());
            let outdir = args
                .iter()
                .find_map(|arg| arg.strip_prefix("-outdir="))
                .or_else(|| {
                    args.iter()
                        .find_map(|arg| arg.strip_prefix("-output-directory="))
                })
                .map(PathBuf::from)
                .unwrap_or_default();
            let source = args
                .iter()
                .find(|arg| arg.ends_with(".tex"))
                .map(PathBuf::from);
            let stem = source
                .as_ref()
                .and_then(|path| path.file_stem())
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "document".to_owned());
            let log = outdir.join(format!("{stem}.log"));
            let pdf = outdir.join(format!("{stem}.pdf"));
            if self.success {
                let _ = fs::write(&log, "Output written on document.pdf\n");
                let _ = fs::write(&pdf, b"%PDF-1.3\n");
                ProcessOutput {
                    code: Some(0),
                    ..Default::default()
                }
            } else {
                let _ = fs::write(
                    &log,
                    "./document.tex:12: Undefined control sequence.\nl.12 \\bad\n",
                );
                ProcessOutput {
                    code: Some(1),
                    stderr: "error".to_owned(),
                    ..Default::default()
                }
            }
        }
    }

    #[test]
    fn magic_comment_wins_over_setting_and_auto_detects_fontspec() {
        let text = "% !TEX program = xelatex\n\\documentclass{article}\n";
        assert_eq!(resolve_engine(text, "pdflatex"), Engine::XeLatex);
        assert_eq!(
            resolve_engine("\\usepackage{fontspec}\n", "auto"),
            Engine::XeLatex
        );
        assert_eq!(
            resolve_engine("\\documentclass{article}\n", "auto"),
            Engine::PdfLatex
        );
        assert_eq!(
            resolve_engine("\\documentclass{article}\n", "lualatex"),
            Engine::LuaLatex
        );
        assert_eq!(Engine::parse("bogus"), Engine::Auto);
    }

    #[test]
    fn diagnostics_parse_windows_and_classic_errors() {
        let log = "C:\\work\\doc.tex:7: Undefined control sequence.\r\n\
                   ! LaTeX Error: File `missing.sty' not found.\n\
                   l.4 \\usepackage{missing}\n";
        let diagnostics = parse_diagnostics(log);
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(diagnostics[0].file.as_deref(), Some("C:\\work\\doc.tex"));
        assert_eq!(diagnostics[0].line, Some(7));
        assert!(diagnostics[1].message.contains("missing.sty"));
        assert_eq!(diagnostics[1].line, Some(4));
    }

    #[test]
    fn compiles_successfully_and_writes_snapshot_to_build_dir() {
        let root = TempRoot::new("success");
        let doc_dir = root.0.join("doc");
        fs::create_dir_all(&doc_dir).unwrap();
        let source = doc_dir.join("main.tex");
        let runner = MockCompileRunner {
            success: true,
            calls: Mutex::new(Vec::new()),
        };
        let request = CompileRequest {
            source_path: source.clone(),
            text: "% !TEX program = xelatex\n\\documentclass{article}".to_owned(),
            engine_setting: "auto".to_owned(),
            build_root: root.0.join("build"),
            tools: ready_tools(),
        };
        let outcome = compile_document_with(&request, &runner);
        assert!(outcome.success, "{}", outcome.summary);
        assert!(outcome.pdf.is_some());
        assert!(outcome.log.is_some());
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].iter().any(|arg| arg == "-xelatex"));
        assert!(
            calls[0]
                .iter()
                .any(|arg| arg == "-latexoption=-no-shell-escape")
        );
        assert!(calls[0].iter().any(|arg| arg.contains("main.tex")));
    }

    #[test]
    fn failure_surfaces_diagnostics() {
        let root = TempRoot::new("failure");
        let doc_dir = root.0.join("doc");
        fs::create_dir_all(&doc_dir).unwrap();
        let runner = MockCompileRunner {
            success: false,
            calls: Mutex::new(Vec::new()),
        };
        let request = CompileRequest {
            source_path: doc_dir.join("main.tex"),
            text: "\\documentclass{article}".to_owned(),
            engine_setting: "auto".to_owned(),
            build_root: root.0.join("build"),
            tools: ready_tools(),
        };
        let outcome = compile_document_with(&request, &runner);
        assert!(!outcome.success);
        assert_eq!(outcome.diagnostics[0].line, Some(12));
        assert!(outcome.summary.contains("Undefined control sequence"));
    }

    #[test]
    fn missing_engines_report_clear_error() {
        let root = TempRoot::new("missing");
        let doc_dir = root.0.join("doc");
        fs::create_dir_all(&doc_dir).unwrap();
        let request = CompileRequest {
            source_path: doc_dir.join("main.tex"),
            text: String::new(),
            engine_setting: "auto".to_owned(),
            build_root: root.0.join("build"),
            tools: TexTools::default(),
        };
        let outcome = compile_document_with(
            &request,
            &MockCompileRunner {
                success: true,
                calls: Mutex::new(Vec::new()),
            },
        );
        assert!(!outcome.success);
        assert!(outcome.summary.contains("TeX Live"));
    }

    #[test]
    #[ignore = "requires local TeX Live"]
    fn real_tex_document_smoke() {
        let root = TempRoot::new("real-doc");
        let doc_dir = root.0.join("doc");
        fs::create_dir_all(&doc_dir).unwrap();
        let source = doc_dir.join("main.tex");
        fs::write(&source, "placeholder").unwrap();
        fs::write(
            doc_dir.join("section.tex"),
            r"\section{Included}From input.",
        )
        .unwrap();
        let tools = super::super::tools::discover("");
        assert!(
            tools.document_ready(),
            "TeX Live not discovered on PATH: {:?}",
            tools
        );
        let text = r"\documentclass{article}
\begin{document}
\input{section}
$E = mc^2$
\end{document}
";
        let request = CompileRequest {
            source_path: source,
            text: text.to_owned(),
            engine_setting: "auto".to_owned(),
            build_root: root.0.join("build"),
            tools,
        };
        let outcome = compile_document(&request);
        assert!(
            outcome.success,
            "summary={} log={}",
            outcome.summary, outcome.log_tail
        );
        let pdf = outcome.pdf.unwrap();
        assert_eq!(&fs::read(&pdf).unwrap()[..4], b"%PDF");
        assert!(fs::metadata(&pdf).unwrap().len() > 1000);
        let log = fs::read_to_string(outcome.log.unwrap()).unwrap();
        assert!(
            log.contains("Output written") || log.contains("main.pdf"),
            "{log}"
        );
    }

    #[test]
    fn direct_engine_runs_at_most_twice_when_rerun_requested() {
        let root = TempRoot::new("rerun");
        let doc_dir = root.0.join("doc");
        fs::create_dir_all(&doc_dir).unwrap();
        struct RerunRunner {
            calls: Mutex<usize>,
        }
        impl Runner for RerunRunner {
            fn run(&self, spec: &CommandSpec<'_>) -> ProcessOutput {
                let mut calls = self.calls.lock().unwrap();
                *calls += 1;
                let args: Vec<String> = spec
                    .args
                    .iter()
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .collect();
                let outdir = args
                    .iter()
                    .find_map(|arg| arg.strip_prefix("-output-directory="))
                    .map(PathBuf::from)
                    .unwrap();
                let source = args.iter().find(|arg| arg.ends_with(".tex")).unwrap();
                let stem = Path::new(source).file_stem().unwrap().to_string_lossy();
                let log = outdir.join(format!("{stem}.log"));
                if *calls == 1 {
                    fs::write(&log, "LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right.").unwrap();
                } else {
                    fs::write(&log, "Output written").unwrap();
                    fs::write(outdir.join(format!("{stem}.pdf")), b"%PDF").unwrap();
                }
                ProcessOutput {
                    code: Some(0),
                    ..Default::default()
                }
            }
        }
        let runner = RerunRunner {
            calls: Mutex::new(0),
        };
        let tools = TexTools {
            latexmk: None,
            pdflatex: Some(PathBuf::from("pdflatex")),
            ..ready_tools()
        };
        let request = CompileRequest {
            source_path: doc_dir.join("main.tex"),
            text: "\\documentclass{article}".to_owned(),
            engine_setting: "auto".to_owned(),
            build_root: root.0.join("build"),
            tools,
        };
        let outcome = compile_document_with(&request, &runner);
        assert!(outcome.success, "{}", outcome.summary);
        assert_eq!(*runner.calls.lock().unwrap(), 2);
    }
}
