//! Asynchronous TeX Live formula rendering service and export helpers.
//!
//! One worker thread compiles formulas; finished PNGs are turned into egui
//! textures on the UI thread. Anything not ready yet falls back to the
//! built-in subset, so the editor never blocks on an external TeX process.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;

use eframe::egui::{self, Color32, Context, TextureHandle, TextureOptions};

use super::DEFAULT_PREAMBLE;
use super::document::{self, CompileOutcome};
use super::formula::{
    self, FormulaMetrics, FormulaRequest, colored_png, decode_bitmap, recolor_default_ink,
};
use super::tools::{self, TexTools};

/// User preferences that determine how TeX Live is invoked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TexConfig {
    pub enabled: bool,
    pub bin_dir: String,
    pub preamble: String,
    pub document_engine: String,
}

impl Default for TexConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bin_dir: String::new(),
            preamble: DEFAULT_PREAMBLE.to_owned(),
            document_engine: "auto".to_owned(),
        }
    }
}

/// Result of looking up one formula for the editor.
#[derive(Clone)]
pub enum FormulaLookup {
    /// A TeX Live formula artifact is ready to paint.
    Ready(FormulaAsset),
    /// A render is queued or running; callers should use the built-in subset.
    Pending,
    /// The last TeX Live attempt failed; callers should use the built-in subset.
    Failed,
    /// TeX Live is disabled or missing its formula tools.
    Unavailable,
}

/// A rendered formula texture and its measurements.
#[derive(Clone)]
pub struct FormulaAsset {
    pub texture: TextureHandle,
    pub metrics: FormulaMetrics,
}

/// Cloneable TeX configuration used by background export threads.
#[derive(Clone)]
pub struct TexExportConfig {
    pub enabled: bool,
    pub tools: TexTools,
    pub preamble: String,
    pub cache_root: PathBuf,
}

/// Rendered formula ready for HTML/PDF embedding.
#[derive(Clone, Debug)]
pub struct ExportedFormula {
    pub png: Vec<u8>,
    pub metrics: FormulaMetrics,
}

impl TexExportConfig {
    /// Renders one formula synchronously (disk cache shared with the editor).
    pub fn formula(
        &self,
        tex: &str,
        display: bool,
        rgb: [u8; 3],
    ) -> Result<ExportedFormula, String> {
        if !self.enabled {
            return Err("TeX Live formula rendering is disabled".to_owned());
        }
        if !self.tools.formula_ready() {
            return Err(format!(
                "TeX Live formula tools are missing: {}",
                self.tools.missing_formula().join(", ")
            ));
        }
        let image = formula::render_formula_blocking(&FormulaRequest {
            tex,
            display,
            preamble: &self.preamble,
            tools: &self.tools,
            cache_root: &self.cache_root,
        })?;
        let png = colored_png(&image.png, rgb)?;
        Ok(ExportedFormula {
            png,
            metrics: image.metrics,
        })
    }

    pub fn document_build_root(&self) -> PathBuf {
        self.cache_root.join("build")
    }

    /// Compiles a `.tex` document synchronously in a background worker.
    pub fn compile_document(
        &self,
        source_path: &Path,
        text: &str,
        engine_setting: &str,
        runner: Option<&dyn super::process::Runner>,
    ) -> CompileOutcome {
        let request = document::CompileRequest {
            source_path: source_path.to_path_buf(),
            text: text.to_owned(),
            engine_setting: engine_setting.to_owned(),
            build_root: self.document_build_root(),
            tools: self.tools.clone(),
        };
        match runner {
            Some(runner) => document::compile_document_with(&request, runner),
            None => document::compile_document(&request),
        }
    }
}

enum FormulaState {
    Loading {
        color: [u8; 3],
    },
    Ready {
        png: Arc<Vec<u8>>,
        metrics: FormulaMetrics,
        texture: TextureHandle,
        color: [u8; 3],
        last_used: u64,
        bytes: usize,
    },
    Failed,
}

struct WorkerRequest {
    generation: u64,
    key: String,
    tex: String,
    display: bool,
    preamble: String,
    tools: TexTools,
    cache_root: PathBuf,
    ctx: Context,
}

struct WorkerResult {
    generation: u64,
    key: String,
    result: Result<formula::FormulaImage, String>,
}

struct Worker {
    req_tx: mpsc::Sender<WorkerRequest>,
    res_rx: mpsc::Receiver<WorkerResult>,
}

/// Formula compiler service owned by `Shell` for the life of the app.
pub struct TexService {
    config: TexConfig,
    tools: TexTools,
    cache_root: PathBuf,
    generation: u64,
    epoch: u64,
    states: HashMap<String, FormulaState>,
    requested: HashSet<String>,
    worker: Option<Worker>,
    clock: u64,
}

/// Maximum number of completed formula textures kept in the service LRU.
const MAX_CACHED_FORMULAS: usize = 256;
/// Maximum estimated cache payload (texture + PNG) in bytes.
const MAX_CACHED_BYTES: usize = 128 * 1024 * 1024;

impl Default for TexService {
    fn default() -> Self {
        // Headless tests and fallback paths need a cheap disabled service
        // without scanning PATH for TeX Live.
        Self {
            config: TexConfig {
                enabled: false,
                ..TexConfig::default()
            },
            tools: TexTools::default(),
            cache_root: std::env::temp_dir(),
            generation: 0,
            epoch: 0,
            states: HashMap::new(),
            requested: HashSet::new(),
            worker: None,
            clock: 0,
        }
    }
}

impl TexService {
    /// Creates a service and discovers TeX Live from the current configuration.
    pub fn new(config: TexConfig) -> Self {
        let tools = tools::discover(&config.bin_dir);
        Self {
            config,
            tools,
            cache_root: super::cache_root(),
            generation: 0,
            epoch: 0,
            states: HashMap::new(),
            requested: HashSet::new(),
            worker: None,
            clock: 0,
        }
    }

    /// Replaces the TeX configuration. Any in-flight work from the old
    /// configuration is discarded via the generation counter.
    pub fn apply_config(&mut self, config: TexConfig) {
        if config == self.config {
            return;
        }
        let bin_changed = config.bin_dir != self.config.bin_dir;
        self.config = config;
        if bin_changed {
            self.tools = tools::discover(&self.config.bin_dir);
        }
        self.generation = self.generation.wrapping_add(1);
        self.epoch = self.epoch.wrapping_add(1);
        self.states.clear();
        self.requested.clear();
    }

    #[cfg(test)]
    pub fn config(&self) -> &TexConfig {
        &self.config
    }

    pub fn tools(&self) -> &TexTools {
        &self.tools
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn formula_enabled(&self) -> bool {
        self.config.enabled && self.tools.formula_ready()
    }

    pub fn document_enabled(&self) -> bool {
        self.config.enabled && self.tools.document_ready()
    }

    pub fn engine_setting(&self) -> &str {
        &self.config.document_engine
    }

    pub fn export_config(&self) -> TexExportConfig {
        TexExportConfig {
            enabled: self.config.enabled,
            tools: self.tools.clone(),
            preamble: self.config.preamble.clone(),
            cache_root: self.cache_root.clone(),
        }
    }

    /// Starts the single background formula worker.
    pub fn enable_async(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let (req_tx, req_rx) = mpsc::channel::<WorkerRequest>();
        let (res_tx, res_rx) = mpsc::channel::<WorkerResult>();
        let spawned = std::thread::Builder::new()
            .name("sodamd-tex-render".into())
            .spawn(move || {
                while let Ok(request) = req_rx.recv() {
                    let result = formula::render_formula_blocking(&FormulaRequest {
                        tex: &request.tex,
                        display: request.display,
                        preamble: &request.preamble,
                        tools: &request.tools,
                        cache_root: &request.cache_root,
                    });
                    let _ = res_tx.send(WorkerResult {
                        generation: request.generation,
                        key: request.key,
                        result,
                    });
                    request.ctx.request_repaint();
                }
            });
        if spawned.is_ok() {
            self.worker = Some(Worker { req_tx, res_rx });
        }
    }

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    /// Drains finished worker jobs and uploads their textures.
    pub fn poll(&mut self, ctx: &Context) {
        let results: Vec<WorkerResult> = match &self.worker {
            Some(worker) => {
                let mut batch = Vec::new();
                while let Ok(result) = worker.res_rx.try_recv() {
                    batch.push(result);
                }
                batch
            }
            None => return,
        };
        for result in results {
            self.apply_worker_result(ctx, result);
        }
    }

    fn apply_worker_result(&mut self, ctx: &Context, result: WorkerResult) -> bool {
        if result.generation != self.generation {
            return false;
        }
        let Some(state) = self.states.get(&result.key) else {
            return false;
        };
        let color = match state {
            FormulaState::Loading { color, .. } => *color,
            _ => return false,
        };
        match result.result {
            Ok(image) => {
                let png = Arc::new(image.png);
                let Some(texture) = upload_formula(ctx, &result.key, &png, color) else {
                    self.states.insert(result.key, FormulaState::Failed);
                    return false;
                };
                let bytes = png.len();
                let last_used = self.tick();
                self.states.insert(
                    result.key.clone(),
                    FormulaState::Ready {
                        png,
                        metrics: image.metrics,
                        texture,
                        color,
                        last_used,
                        bytes,
                    },
                );
                self.evict_ready();
                self.epoch = self.epoch.wrapping_add(1);
                true
            }
            Err(_) => {
                self.states.insert(result.key, FormulaState::Failed);
                false
            }
        }
    }

    /// Resolves a formula, queuing a TeX Live render on first use.
    pub fn resolve(
        &mut self,
        ctx: &Context,
        tex: &str,
        display: bool,
        color: Color32,
    ) -> FormulaLookup {
        if !self.formula_enabled() {
            return FormulaLookup::Unavailable;
        }
        let key = formula::formula_key(tex, display, &self.config.preamble, &self.tools);
        let rgb = [color.r(), color.g(), color.b()];
        let now = self.tick();
        if let Some(state) = self.states.get_mut(&key) {
            match state {
                FormulaState::Ready {
                    png,
                    metrics,
                    texture,
                    color: texture_color,
                    last_used,
                    bytes: _,
                } => {
                    *last_used = now;
                    if *texture_color != rgb
                        && let Some(new_texture) = upload_formula(ctx, &key, png, rgb)
                    {
                        *texture = new_texture;
                        *texture_color = rgb;
                    }
                    let asset = FormulaAsset {
                        texture: texture.clone(),
                        metrics: *metrics,
                    };
                    return FormulaLookup::Ready(asset);
                }
                FormulaState::Loading { color: desired, .. } => {
                    *desired = rgb;
                    return FormulaLookup::Pending;
                }
                FormulaState::Failed => return FormulaLookup::Failed,
            }
        }
        self.states
            .insert(key.clone(), FormulaState::Loading { color: rgb });
        if let Some(worker) = &self.worker
            && self.requested.insert(key.clone())
        {
            let _ = worker.req_tx.send(WorkerRequest {
                generation: self.generation,
                key,
                tex: tex.to_owned(),
                display,
                preamble: self.config.preamble.clone(),
                tools: self.tools.clone(),
                cache_root: self.cache_root.clone(),
                ctx: ctx.clone(),
            });
        }
        FormulaLookup::Pending
    }

    fn evict_ready(&mut self) {
        let mut ready: Vec<(String, u64, usize)> = self
            .states
            .iter()
            .filter_map(|(key, state)| match state {
                FormulaState::Ready {
                    last_used, bytes, ..
                } => Some((key.clone(), *last_used, *bytes)),
                _ => None,
            })
            .collect();
        let mut total_bytes: usize = ready.iter().map(|(_, _, bytes)| *bytes).sum();
        if ready.len() <= MAX_CACHED_FORMULAS && total_bytes <= MAX_CACHED_BYTES {
            return;
        }
        ready.sort_by_key(|(_, last_used, _)| *last_used);
        for (key, _, bytes) in ready {
            if self.states.len() <= MAX_CACHED_FORMULAS && total_bytes <= MAX_CACHED_BYTES {
                break;
            }
            self.states.remove(&key);
            self.requested.remove(&key);
            total_bytes = total_bytes.saturating_sub(bytes);
        }
    }

    /// Installs a pre-rendered asset for deterministic editor tests.
    #[cfg(test)]
    pub fn install_ready_for_test(
        &mut self,
        ctx: &Context,
        tex: &str,
        display: bool,
        color: Color32,
        metrics: FormulaMetrics,
    ) {
        let key = formula::formula_key(tex, display, &self.config.preamble, &self.tools);
        let png = crate::tex::formula::tiny_test_png();
        let texture = upload_formula(ctx, &key, &png, [color.r(), color.g(), color.b()]).unwrap();
        let last_used = self.tick();
        self.states.insert(
            key,
            FormulaState::Ready {
                png: Arc::new(png),
                metrics,
                texture,
                color: [color.r(), color.g(), color.b()],
                last_used,
                bytes: 4,
            },
        );
    }

    #[cfg(test)]
    pub fn test_ready(preamble: &str) -> Self {
        let tools = TexTools {
            latex: Some(PathBuf::from("latex")),
            dvipng: Some(PathBuf::from("dvipng")),
            fingerprint: "test".to_owned(),
            ..TexTools::default()
        };
        let config = TexConfig {
            enabled: true,
            bin_dir: String::new(),
            preamble: preamble.to_owned(),
            document_engine: "auto".to_owned(),
        };
        Self {
            config,
            tools,
            cache_root: std::env::temp_dir().join("sodamd-tex-test-cache"),
            generation: 0,
            epoch: 0,
            states: HashMap::new(),
            requested: HashSet::new(),
            worker: None,
            clock: 0,
        }
    }
}

fn upload_formula(ctx: &Context, key: &str, png: &[u8], color: [u8; 3]) -> Option<TextureHandle> {
    let mut bitmap = decode_bitmap(png).ok()?;
    recolor_default_ink(&mut bitmap, color);
    let (width, height) = bitmap.dimensions();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        bitmap.as_raw(),
    );
    Some(ctx.load_texture(
        format!("tex-formula-{key}-{color:02x?}"),
        image,
        TextureOptions::LINEAR,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_or_missing_tools_are_unavailable() {
        let ctx = Context::default();
        let mut service = TexService::new(TexConfig {
            enabled: false,
            ..TexConfig::default()
        });
        let lookup = service.resolve(&ctx, "x^2", false, Color32::WHITE);
        assert!(matches!(lookup, FormulaLookup::Unavailable));

        let mut service = TexService::test_ready("");
        service.tools.latex = None;
        let lookup = service.resolve(&ctx, "x^2", false, Color32::WHITE);
        assert!(matches!(lookup, FormulaLookup::Unavailable));
    }

    #[test]
    fn config_change_bumps_generation_and_epoch() {
        let mut service = TexService::test_ready("a");
        let (generation, epoch) = (service.generation, service.epoch);
        let same = service.config().clone();
        service.apply_config(same);
        assert_eq!(service.generation, generation);
        let changed = TexConfig {
            preamble: "b".to_owned(),
            ..service.config().clone()
        };
        service.apply_config(changed);
        assert_eq!(service.generation, generation + 1);
        assert_eq!(service.epoch, epoch + 1);
    }

    #[test]
    fn missing_worker_stays_pending_without_duplicate_requests() {
        let ctx = Context::default();
        let mut service = TexService::test_ready("");
        let lookup = service.resolve(&ctx, "x^2", false, Color32::WHITE);
        assert!(matches!(lookup, FormulaLookup::Pending));
        assert_eq!(service.states.len(), 1);
        let second = service.resolve(&ctx, "x^2", false, Color32::WHITE);
        assert!(matches!(second, FormulaLookup::Pending));
        assert_eq!(service.states.len(), 1);
    }

    #[test]
    fn ready_asset_is_returned_with_metrics() {
        let ctx = Context::default();
        let mut service = TexService::test_ready("");
        let metrics = FormulaMetrics {
            width_em: 2.0,
            height_em: 1.5,
            depth_em: 0.5,
        };
        service.install_ready_for_test(&ctx, "x^2", false, Color32::WHITE, metrics);
        let lookup = service.resolve(&ctx, "x^2", false, Color32::WHITE);
        let FormulaLookup::Ready(asset) = lookup else {
            panic!("expected ready formula");
        };
        assert_eq!(asset.metrics, metrics);
        let (width, height) = metrics.size_at(20.0);
        assert_eq!((width, height), (40.0, 30.0));
    }

    #[test]
    fn worker_result_uploads_texture_and_bumps_epoch() {
        let _ctx = Context::default();
        let mut service = TexService::test_ready("");
        let key = formula::formula_key("x", false, &service.config.preamble, &service.tools);
        service.states.insert(
            key.clone(),
            FormulaState::Loading {
                color: [10, 20, 30],
            },
        );
        let result = WorkerResult {
            generation: service.generation,
            key: key.clone(),
            result: Ok(formula::FormulaImage {
                png: crate::tex::formula::tiny_test_png(),
                metrics: FormulaMetrics {
                    width_em: 1.0,
                    height_em: 1.0,
                    depth_em: 0.0,
                },
            }),
        };
        let epoch = service.epoch;
        assert!(service.apply_worker_result(&Context::default(), result));
        assert_eq!(service.epoch, epoch + 1);
        assert!(matches!(
            service.states.get(&key),
            Some(FormulaState::Ready { .. })
        ));
    }

    #[test]
    fn failed_worker_result_is_remembered() {
        let _ctx = Context::default();
        let mut service = TexService::test_ready("");
        let key = formula::formula_key("bad", false, &service.config.preamble, &service.tools);
        service
            .states
            .insert(key.clone(), FormulaState::Loading { color: [0, 0, 0] });
        let result = WorkerResult {
            generation: service.generation,
            key: key.clone(),
            result: Err("bad".to_owned()),
        };
        assert!(!service.apply_worker_result(&Context::default(), result));
        assert!(matches!(
            service.states.get(&key),
            Some(FormulaState::Failed)
        ));
        assert!(matches!(
            service.resolve(&Context::default(), "bad", false, Color32::WHITE),
            FormulaLookup::Failed
        ));
    }

    #[test]
    #[ignore = "requires local TeX Live"]
    fn real_tex_worker_renders_ready_texture() {
        let ctx = Context::default();
        let mut service = TexService::new(TexConfig {
            enabled: true,
            bin_dir: String::new(),
            preamble: DEFAULT_PREAMBLE.to_owned(),
            document_engine: "auto".to_owned(),
        });
        assert!(
            service.formula_enabled(),
            "TeX Live formula tools not detected: {:?}",
            service.tools()
        );
        service.enable_async();
        let color = Color32::from_rgb(10, 20, 30);
        let first = service.resolve(&ctx, r"\frac{1}{2}", false, color);
        assert!(matches!(first, FormulaLookup::Pending));
        let started = std::time::Instant::now();
        let mut ready = None;
        while started.elapsed() < std::time::Duration::from_secs(15) {
            service.poll(&ctx);
            if let FormulaLookup::Ready(asset) = service.resolve(&ctx, r"\frac{1}{2}", false, color)
            {
                ready = Some(asset);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let asset = ready.expect("worker should finish rendering");
        assert!(asset.metrics.width_em > 0.1 && asset.metrics.height_em > 0.1);
        let epoch = service.epoch();
        // A second lookup uses the in-memory texture without another bump.
        let again = service.resolve(&ctx, r"\frac{1}{2}", false, color);
        assert!(matches!(again, FormulaLookup::Ready(_)));
        assert_eq!(service.epoch(), epoch);
    }

    #[test]
    #[ignore = "requires local TeX Live"]
    fn real_tex_html_formula_smoke() {
        let tools = tools::discover("");
        assert!(tools.formula_ready(), "TeX Live not discovered: {tools:?}");
        let cache =
            std::env::temp_dir().join(format!("sodamd-html-real-math-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let config = TexExportConfig {
            enabled: true,
            tools,
            preamble: DEFAULT_PREAMBLE.to_owned(),
            cache_root: cache.clone(),
        };
        let mut render = |tex: &str, display: bool| {
            let exported = config.formula(tex, display, [10, 20, 30]).ok()?;
            Some(sodamd_markdown::export::HtmlMathImage {
                png: exported.png,
                width_em: exported.metrics.width_em,
                height_em: exported.metrics.height_em,
                depth_em: exported.metrics.depth_em,
            })
        };
        let options = sodamd_markdown::export::HtmlExportOptions::default();
        let (html, report) =
            sodamd_markdown::export::to_html_document_with_local_images_options_and_math(
                "Inline $x^2$ and\n\n$$y=1$$",
                "Math",
                None,
                &options,
                &mut render,
            );
        assert_eq!(report.math_rendered, 2, "{html}");
        assert!(report.math_fallbacks.is_empty());
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("math-display"));
        let _ = std::fs::remove_dir_all(cache);
    }

    #[test]
    fn export_config_rejects_disabled_and_missing_tools() {
        let service = TexService::new(TexConfig {
            enabled: false,
            ..TexConfig::default()
        });
        let export = service.export_config();
        assert!(
            export
                .formula("x", false, [0, 0, 0])
                .unwrap_err()
                .contains("disabled")
        );
        let export = TexExportConfig {
            enabled: true,
            tools: TexTools::default(),
            preamble: String::new(),
            cache_root: std::env::temp_dir(),
        };
        assert!(
            export
                .formula("x", false, [0, 0, 0])
                .unwrap_err()
                .contains("missing")
        );
    }
}
