//! Compiles one Markdown formula through a local TeX Live installation.
//!
//! The wrapper uses the `standalone` class so DVI page dimensions equal the
//! formula box. Metrics are read from a `\typeout` line in the TeX log and
//! normalized to the 12pt base font size; the PNG is rendered by `dvipng`
//! at 600 DPI and cached on disk.

use std::ffi::OsString;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use image::{DynamicImage, ImageFormat, RgbaImage};

use super::CACHE_SCHEMA;
use super::cache::{self, MAX_CACHE_BYTES};
use super::process::{self, CommandSpec, ProcessOutput, Runner, SystemRunner};
use super::tools::TexTools;

/// Canonical TeX font size used for every formula render.
const BASE_FONT_PT: f32 = 12.0;
/// `standalone` class border in points; included in the stored metrics.
const BORDER_PT: f32 = 1.0;
/// `dvipng` output resolution.
const PNG_DPI: u32 = 600;
/// Maximum source size accepted for one formula.
const MAX_FORMULA_BYTES: usize = 64 * 1024;
/// Maximum preamble size accepted.
const MAX_PREAMBLE_BYTES: usize = 64 * 1024;
/// Maximum rendered PNG dimensions and total pixels.
const MAX_PNG_DIM: u32 = 8192;
const MAX_PNG_PIXELS: u64 = 33_554_432;
/// Formula compile timeout.
const FORMULA_TIMEOUT: Duration = Duration::from_secs(12);

/// Formula box measurements relative to the target font size (in em).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FormulaMetrics {
    pub width_em: f32,
    pub height_em: f32,
    pub depth_em: f32,
}

impl FormulaMetrics {
    pub fn is_valid(self) -> bool {
        self.width_em.is_finite()
            && self.height_em.is_finite()
            && self.depth_em.is_finite()
            && self.width_em > 0.0
            && self.height_em > 0.0
            && self.depth_em >= 0.0
            && self.depth_em <= self.height_em
    }

    /// Pixel dimensions at a given target font size, useful for tests.
    pub fn size_at(self, size: f32) -> (f32, f32) {
        (self.width_em * size, self.height_em * size)
    }
}

/// A rendered formula: PNG bytes plus layout metrics.
#[derive(Clone, Debug)]
pub struct FormulaImage {
    pub png: Vec<u8>,
    pub metrics: FormulaMetrics,
}

/// Inputs for one formula render.
pub struct FormulaRequest<'a> {
    pub tex: &'a str,
    pub display: bool,
    pub preamble: &'a str,
    pub tools: &'a TexTools,
    pub cache_root: &'a Path,
}

/// Deterministic cache key for a formula request.
pub fn formula_key(tex: &str, display: bool, preamble: &str, tools: &TexTools) -> String {
    cache::hash_parts(&[
        CACHE_SCHEMA.as_bytes(),
        tools.fingerprint.as_bytes(),
        preamble.as_bytes(),
        if display { b"display" } else { b"inline" },
        tex.as_bytes(),
    ])
}

/// Renders a formula, using the disk cache when possible.
pub fn render_formula_blocking(request: &FormulaRequest<'_>) -> Result<FormulaImage, String> {
    render_formula_with(request, &SystemRunner)
}

fn render_formula_with(
    request: &FormulaRequest<'_>,
    runner: &dyn Runner,
) -> Result<FormulaImage, String> {
    if request.tex.len() > MAX_FORMULA_BYTES {
        return Err("formula source is too large".to_owned());
    }
    if request.preamble.len() > MAX_PREAMBLE_BYTES {
        return Err("formula preamble is too large".to_owned());
    }
    if request.tex.trim().is_empty() {
        return Err("formula source is empty".to_owned());
    }
    if !request.tools.formula_ready() {
        let missing = request.tools.missing_formula().join(", ");
        return Err(format!("TeX Live formula tools are missing: {missing}"));
    }
    let key = formula_key(
        request.tex,
        request.display,
        request.preamble,
        request.tools,
    );
    let formulas_dir = request.cache_root.join("formulas");
    let png_path = formulas_dir.join(format!("{key}.png"));
    let meta_path = formulas_dir.join(format!("{key}.meta"));
    if let Some(image) = read_cache(&png_path, &meta_path) {
        return Ok(image);
    }

    let job = cache::temp_job_dir(&formulas_dir, "formula")
        .map_err(|error| format!("cannot create formula job directory: {error}"))?;
    let result = compile_in_job(request, runner, &job);
    let _ = fs::remove_dir_all(&job);
    let image = result?;

    let _ = fs::create_dir_all(&formulas_dir);
    sodamd_fs::atomic_write(&png_path, &image.png)
        .map_err(|error| format!("cannot write formula cache: {error}"))?;
    sodamd_fs::atomic_write(&meta_path, serialize_metrics(image.metrics).as_bytes())
        .map_err(|error| format!("cannot write formula metadata: {error}"))?;
    static PRUNE_TICK: AtomicU64 = AtomicU64::new(0);
    if PRUNE_TICK
        .fetch_add(1, Ordering::Relaxed)
        .is_multiple_of(16)
    {
        cache::prune_cache(request.cache_root, MAX_CACHE_BYTES);
    }
    Ok(image)
}

fn compile_in_job(
    request: &FormulaRequest<'_>,
    runner: &dyn Runner,
    job: &Path,
) -> Result<FormulaImage, String> {
    let latex = request
        .tools
        .latex
        .as_ref()
        .ok_or_else(|| "latex executable is missing".to_owned())?;
    let dvipng = request
        .tools
        .dvipng
        .as_ref()
        .ok_or_else(|| "dvipng executable is missing".to_owned())?;
    let source_path = job.join("formula.tex");
    let source = build_formula_source(request.tex, request.display, request.preamble);
    fs::write(&source_path, source)
        .map_err(|error| format!("cannot write formula source: {error}"))?;
    let log_path = job.join("formula.log");
    let png_path = job.join("formula.png");
    let env = [
        (OsString::from("max_print_line"), OsString::from("1000")),
        (OsString::from("openin_any"), OsString::from("p")),
        (OsString::from("openout_any"), OsString::from("p")),
        (OsString::from("shell_escape"), OsString::from("f")),
    ];

    let latex_args = vec![
        OsString::from("-no-shell-escape"),
        OsString::from("-interaction=nonstopmode"),
        OsString::from("-halt-on-error"),
        OsString::from("-file-line-error"),
        OsString::from("formula.tex"),
    ];
    let output = runner.run(&CommandSpec {
        program: latex,
        args: &latex_args,
        cwd: job,
        env: &env,
        timeout: FORMULA_TIMEOUT,
    });
    if !output.success() {
        let log = process::read_tail(&log_path, process::MAX_LOG_TAIL_BYTES);
        return Err(format_formula_error("latex", &output, &log));
    }
    let log = process::read_tail(&log_path, process::MAX_LOG_TAIL_BYTES);
    let metrics = parse_metrics_log(&log).ok_or_else(|| {
        format!(
            "formula metrics missing from TeX log\n{}",
            tail_lines(&log, 6)
        )
    })?;

    let png_arg = OsString::from("-o");
    let dvipng_args = vec![
        OsString::from("-D"),
        OsString::from(PNG_DPI.to_string()),
        OsString::from("-bg"),
        OsString::from("Transparent"),
        OsString::from("-fg"),
        OsString::from("Black"),
        png_arg,
        OsString::from("formula.png"),
        OsString::from("formula.dvi"),
    ];
    let output = runner.run(&CommandSpec {
        program: dvipng,
        args: &dvipng_args,
        cwd: job,
        env: &env,
        timeout: FORMULA_TIMEOUT,
    });
    if !output.success() {
        return Err(format_formula_error("dvipng", &output, &output.stderr));
    }
    let png = fs::read(&png_path).map_err(|error| format!("cannot read formula PNG: {error}"))?;
    validate_png(&png)?;
    Ok(FormulaImage { png, metrics })
}

/// Builds the standalone LaTeX wrapper around one formula.
pub fn build_formula_source(tex: &str, display: bool, preamble: &str) -> String {
    let style = if display { "\\displaystyle " } else { "" };
    let mut out = String::new();
    out.push_str("\\documentclass[12pt,border=1pt]{standalone}\n");
    let preamble = preamble.trim();
    if !preamble.is_empty() {
        out.push_str(preamble);
        out.push('\n');
    }
    out.push_str("\\newsavebox{\\sodamdformulabox}\n");
    out.push_str("\\begin{document}\n");
    out.push_str("\\sbox{\\sodamdformulabox}{$");
    out.push_str(style);
    out.push_str(tex);
    out.push_str("$}\n");
    out.push_str(
        "\\typeout{SODAMD-METRICS: wd=\\the\\wd\\sodamdformulabox; \
         ht=\\the\\ht\\sodamdformulabox; dp=\\the\\dp\\sodamdformulabox}\n",
    );
    out.push_str("\\usebox{\\sodamdformulabox}\n");
    out.push_str("\\end{document}\n");
    out
}

/// Parses the `SODAMD-METRICS` line from a TeX log.
pub fn parse_metrics_log(log: &str) -> Option<FormulaMetrics> {
    let line = log
        .lines()
        .rev()
        .find(|line| line.contains("SODAMD-METRICS:"))?;
    let rest = line.split_once("SODAMD-METRICS:")?.1.trim();
    let mut wd = None;
    let mut ht = None;
    let mut dp = None;
    for part in rest.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_end_matches("pt").trim();
        let parsed = value.parse::<f32>().ok()?;
        match key.trim() {
            "wd" => wd = Some(parsed),
            "ht" => ht = Some(parsed),
            "dp" => dp = Some(parsed),
            _ => {}
        }
    }
    metrics_from_box(wd?, ht?, dp?)
}

/// Converts TeX box dimensions in points to em-relative metrics including
/// the standalone border.
pub fn metrics_from_box(wd: f32, ht: f32, dp: f32) -> Option<FormulaMetrics> {
    if !wd.is_finite() || !ht.is_finite() || !dp.is_finite() || wd <= 0.0 || ht + dp <= 0.0 {
        return None;
    }
    let metrics = FormulaMetrics {
        width_em: (wd + 2.0 * BORDER_PT) / BASE_FONT_PT,
        height_em: (ht + dp + 2.0 * BORDER_PT) / BASE_FONT_PT,
        depth_em: (dp + BORDER_PT) / BASE_FONT_PT,
    };
    metrics.is_valid().then_some(metrics)
}

fn serialize_metrics(metrics: FormulaMetrics) -> String {
    format!(
        "sodamd-formula-v1\nwidth_em={}\nheight_em={}\ndepth_em={}\n",
        metrics.width_em, metrics.height_em, metrics.depth_em
    )
}

fn parse_metrics_meta(text: &str) -> Option<FormulaMetrics> {
    let mut lines = text.lines();
    if lines.next()? != "sodamd-formula-v1" {
        return None;
    }
    let mut width = None;
    let mut height = None;
    let mut depth = None;
    for line in lines {
        let (key, value) = line.split_once('=')?;
        let value = value.parse::<f32>().ok()?;
        match key {
            "width_em" => width = Some(value),
            "height_em" => height = Some(value),
            "depth_em" => depth = Some(value),
            _ => {}
        }
    }
    let metrics = FormulaMetrics {
        width_em: width?,
        height_em: height?,
        depth_em: depth?,
    };
    metrics.is_valid().then_some(metrics)
}

fn read_cache(png_path: &Path, meta_path: &Path) -> Option<FormulaImage> {
    let meta = fs::read_to_string(meta_path).ok()?;
    let metrics = parse_metrics_meta(&meta)?;
    let png = fs::read(png_path).ok()?;
    validate_png(&png).ok()?;
    Some(FormulaImage { png, metrics })
}

fn validate_png(bytes: &[u8]) -> Result<(), String> {
    let image =
        image::load_from_memory(bytes).map_err(|error| format!("invalid formula PNG: {error}"))?;
    let (width, height) = (image.width(), image.height());
    if width == 0
        || height == 0
        || width > MAX_PNG_DIM
        || height > MAX_PNG_DIM
        || u64::from(width) * u64::from(height) > MAX_PNG_PIXELS
    {
        return Err(format!(
            "formula PNG dimensions are out of bounds: {width}x{height}"
        ));
    }
    Ok(())
}

fn format_formula_error(tool: &str, output: &ProcessOutput, log: &str) -> String {
    let detail = first_error_line(log).or_else(|| {
        let stderr = output.stderr.trim();
        (!stderr.is_empty()).then(|| stderr.lines().next().unwrap_or(stderr).to_owned())
    });
    match detail {
        Some(detail) => format!("{tool} failed ({}): {detail}", output.summary()),
        None => format!("{tool} failed ({})", output.summary()),
    }
}

pub(crate) fn first_error_line(log: &str) -> Option<String> {
    log.lines()
        .find(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with('!') || trimmed.starts_with("error:")
        })
        .map(|line| line.trim().chars().take(240).collect())
}

pub(crate) fn tail_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].join("\n")
}

/// Decodes a formula PNG into straight-alpha RGBA.
pub fn decode_bitmap(png: &[u8]) -> Result<RgbaImage, String> {
    let image =
        image::load_from_memory(png).map_err(|error| format!("invalid formula PNG: {error}"))?;
    Ok(image.to_rgba8())
}

/// Recolors neutral (default black/gray) ink to `color`, preserving explicit
/// colors from the formula. Alpha coverage is left untouched.
pub fn recolor_default_ink(bitmap: &mut RgbaImage, color: [u8; 3]) {
    for pixel in bitmap.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        if a > 0 && r == g && g == b && r < 255 {
            pixel.0 = [color[0], color[1], color[2], a];
        }
    }
}

/// Encodes an RGBA bitmap as PNG.
pub fn encode_png(bitmap: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(bitmap.clone())
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|error| format!("cannot encode formula PNG: {error}"))?;
    Ok(out)
}

/// Decodes and recolors a formula PNG into a PNG ready for HTML/PDF export.
pub fn colored_png(png: &[u8], color: [u8; 3]) -> Result<Vec<u8>, String> {
    let mut bitmap = decode_bitmap(png)?;
    recolor_default_ink(&mut bitmap, color);
    encode_png(&bitmap)
}

#[cfg(test)]
pub(crate) fn tiny_test_png() -> Vec<u8> {
    let mut image = RgbaImage::new(1, 1);
    image.put_pixel(0, 0, image::Rgba([255, 255, 255, 255]));
    encode_png(&image).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::path::PathBuf;
    use std::sync::Mutex;

    fn tiny_png() -> Vec<u8> {
        let mut image = RgbaImage::new(2, 2);
        image.put_pixel(0, 0, Rgba([0, 0, 0, 255]));
        image.put_pixel(1, 0, Rgba([255, 0, 0, 255]));
        encode_png(&image).unwrap()
    }

    fn formula_tools() -> TexTools {
        TexTools {
            latex: Some(PathBuf::from("latex")),
            dvipng: Some(PathBuf::from("dvipng")),
            fingerprint: "fake-tools".to_owned(),
            ..TexTools::default()
        }
    }

    struct FakeRunner {
        calls: Mutex<Vec<String>>,
        png: Vec<u8>,
        fail_latex: bool,
    }

    impl FakeRunner {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                png: tiny_png(),
                fail_latex: false,
            }
        }
    }

    impl Runner for FakeRunner {
        fn run(&self, spec: &CommandSpec<'_>) -> ProcessOutput {
            self.calls
                .lock()
                .unwrap()
                .push(spec.program.display().to_string());
            let args: Vec<String> = spec
                .args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            if spec.program.ends_with("latex") || spec.program.to_string_lossy().contains("latex") {
                let dir = spec.cwd.to_path_buf();
                let log = if self.fail_latex {
                    "! Undefined control sequence.\nl.3 \\bad\n"
                } else {
                    "SODAMD-METRICS: wd=24.0000pt; ht=9.0000pt; dp=3.0000pt\n"
                };
                fs::write(dir.join("formula.log"), log).unwrap();
                ProcessOutput {
                    code: if self.fail_latex { Some(1) } else { Some(0) },
                    stdout: String::new(),
                    stderr: if self.fail_latex {
                        "latex error".to_owned()
                    } else {
                        String::new()
                    },
                    ..Default::default()
                }
            } else {
                let out = args
                    .windows(2)
                    .find(|window| window[0] == "-o")
                    .map(|window| spec.cwd.join(&window[1]));
                if let Some(out) = out {
                    fs::write(out, &self.png).unwrap();
                }
                ProcessOutput {
                    code: Some(0),
                    ..Default::default()
                }
            }
        }
    }

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "sodamd-formula-test-{tag}-{}-{}",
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

    #[test]
    fn wrapper_contains_preamble_and_metrics_marker() {
        let source = build_formula_source("\\frac{a}{b}", true, "\\usepackage{bm}");
        assert!(source.contains("\\documentclass[12pt,border=1pt]{standalone}"));
        assert!(source.contains("\\usepackage{bm}"));
        assert!(source.contains("$\\displaystyle \\frac{a}{b}$"));
        assert!(source.contains("SODAMD-METRICS:"));
    }

    #[test]
    fn parses_metrics_from_log_and_normalizes_border() {
        let log = "SODAMD-METRICS: wd=24.0000pt; ht=9.0000pt; dp=3.0000pt\n";
        let metrics = parse_metrics_log(log).unwrap();
        assert!((metrics.width_em - (24.0 + 2.0) / 12.0).abs() < 1e-5);
        assert!((metrics.height_em - (9.0 + 3.0 + 2.0) / 12.0).abs() < 1e-5);
        assert!((metrics.depth_em - (3.0 + 1.0) / 12.0).abs() < 1e-5);
        assert!(parse_metrics_log("no metrics").is_none());
        assert!(metrics_from_box(0.0, 1.0, 1.0).is_none());
    }

    #[test]
    fn recolors_neutral_ink_and_preserves_colors() {
        let mut bitmap = RgbaImage::new(2, 1);
        bitmap.put_pixel(0, 0, Rgba([0, 0, 0, 200]));
        bitmap.put_pixel(1, 0, Rgba([255, 0, 0, 255]));
        recolor_default_ink(&mut bitmap, [12, 34, 56]);
        assert_eq!(bitmap.get_pixel(0, 0).0, [12, 34, 56, 200]);
        assert_eq!(bitmap.get_pixel(1, 0).0, [255, 0, 0, 255]);
    }

    #[test]
    fn compiles_then_hits_cache_without_rerunning_tools() {
        let root = TempRoot::new("cache");
        let tools = formula_tools();
        let runner = FakeRunner::new();
        let request = FormulaRequest {
            tex: "x^2",
            display: false,
            preamble: "",
            tools: &tools,
            cache_root: &root.0,
        };
        let first = render_formula_with(&request, &runner).unwrap();
        assert_eq!(first.png, tiny_png());
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
        let second = render_formula_with(&request, &runner).unwrap();
        assert_eq!(second.metrics, first.metrics);
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn latex_failure_is_reported_as_error() {
        let root = TempRoot::new("fail");
        let tools = formula_tools();
        let mut runner = FakeRunner::new();
        runner.fail_latex = true;
        let request = FormulaRequest {
            tex: "\\bad",
            display: true,
            preamble: "",
            tools: &tools,
            cache_root: &root.0,
        };
        let error = render_formula_with(&request, &runner).unwrap_err();
        assert!(error.contains("Undefined control sequence"), "{error}");
    }

    #[test]
    fn rejects_missing_tools_and_oversized_input() {
        let root = TempRoot::new("reject");
        let tools = TexTools::default();
        let request = FormulaRequest {
            tex: "x",
            display: false,
            preamble: "",
            tools: &tools,
            cache_root: &root.0,
        };
        assert!(
            render_formula_blocking(&request)
                .unwrap_err()
                .contains("missing")
        );
        let tools = formula_tools();
        let big = "x".repeat(MAX_FORMULA_BYTES + 1);
        let request = FormulaRequest {
            tex: &big,
            display: false,
            preamble: "",
            tools: &tools,
            cache_root: &root.0,
        };
        assert!(
            render_formula_with(&request, &FakeRunner::new())
                .unwrap_err()
                .contains("too large")
        );
    }

    #[test]
    fn cache_key_changes_with_display_preamble_and_tools() {
        let base = TexTools::default();
        let changed = TexTools {
            fingerprint: "other".to_owned(),
            ..TexTools::default()
        };
        let key = formula_key("x", false, "p", &base);
        assert_ne!(key, formula_key("x", true, "p", &base));
        assert_ne!(key, formula_key("x", false, "q", &base));
        assert_ne!(key, formula_key("x", false, "p", &changed));
        assert_eq!(key.len(), 32);
    }

    #[test]
    #[ignore = "requires local TeX Live"]
    fn real_tex_formula_smoke() {
        let tools = super::super::tools::discover("");
        assert!(
            tools.formula_ready(),
            "TeX Live not discovered on PATH: {:?}",
            tools
        );
        let root = TempRoot::new("real");
        let request = FormulaRequest {
            tex: r"\begin{pmatrix}a&b\\c&d\end{pmatrix}",
            display: true,
            preamble: super::super::DEFAULT_PREAMBLE,
            tools: &tools,
            cache_root: &root.0,
        };
        let image = render_formula_blocking(&request).expect("real TeX Live render");
        eprintln!("metrics={:?} png_bytes={}", image.metrics, image.png.len());
        let bitmap = decode_bitmap(&image.png).unwrap();
        let mut opaque = 0usize;
        let mut gray = 0usize;
        for pixel in bitmap.pixels() {
            if pixel.0[3] > 0 {
                opaque += 1;
                if pixel.0[0] == pixel.0[1] && pixel.0[1] == pixel.0[2] {
                    gray += 1;
                }
            }
        }
        assert!(opaque > 0);
        assert!(gray > 0);
        assert!(bitmap.width() > 10 && bitmap.height() > 10);
        assert!(image.metrics.width_em > 0.5);
    }

    #[test]
    fn colored_png_recolors_black_and_keeps_red() {
        let png = colored_png(&tiny_png(), [10, 20, 30]).unwrap();
        let bitmap = decode_bitmap(&png).unwrap();
        assert_eq!(bitmap.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(bitmap.get_pixel(1, 0).0, [255, 0, 0, 255]);
    }
}
