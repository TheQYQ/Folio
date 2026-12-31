//! Manual complex-document frame benchmark.
//!
//! Measures CPU-side egui frame construction through the real block editor at
//! a fixed logical viewport. It is a reproducible proxy, not a GPU swap or
//! hardware input latency measurement; see
//! `docs/benchmarks/2026-12-31-complex-doc-baseline.md`.

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use eframe::egui;
    use sodamd_theme::Tokens;

    use crate::tabs::Tab;
    use crate::tex::service::{TexConfig, TexService};

    use super::super::images::Images;
    use super::super::{Page, edit_id, show, table_grid};

    const VIEW_W: f32 = 1000.0;
    const VIEW_H: f32 = 800.0;
    const TRIALS: usize = 7;
    const FRAMES: usize = 15;
    const REFLOW_WIDTHS: [f32; 5] = [720.0, 1200.0, 860.0, 1000.0, 640.0];
    const IMAGE_COUNT: usize = 8;
    const IMAGE_BLOCKS: usize = 24;

    #[derive(Default)]
    struct Doc {
        name: &'static str,
        text: String,
        tables: usize,
        images: usize,
        inline_formulas: usize,
        display_formulas: usize,
        code_blocks: usize,
    }

    struct Harness {
        ctx: egui::Context,
        tab: Tab,
        tokens: Tokens,
        images: Images,
        tex: TexService,
        at: f64,
    }

    impl Harness {
        fn new(doc: &Doc, image_dir: &Path) -> Self {
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            let mut tab = Tab::new(0x5c0d_a000 + doc.name.len() as u64);
            tab.path = Some(image_dir.join("bench.md"));
            tab.text = doc.text.clone();
            Self {
                ctx,
                tab,
                tokens: Tokens::light(),
                images: Images::default(),
                // External TeX Live output and timing vary by machine; disable
                // it so every run uses the deterministic built-in math layout.
                tex: TexService::new(TexConfig {
                    enabled: false,
                    ..TexConfig::default()
                }),
                at: 0.0,
            }
        }

        fn frame(&mut self, width: f32, events: Vec<egui::Event>) -> egui::FullOutput {
            let input = egui::RawInput {
                time: Some(self.at),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, VIEW_H),
                )),
                events,
                ..Default::default()
            };
            self.at += 0.016;
            let page = Page {
                virtualize: true,
                ..Page::default()
            };
            self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("editor scroll", self.tab.id))
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            show(
                                ui,
                                &mut self.tab,
                                &self.tokens,
                                16.0,
                                &page,
                                &mut self.images,
                                &mut self.tex,
                            );
                        });
                });
            })
        }
    }

    fn write_images(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
        std::fs::create_dir_all(dir)?;
        for index in 0..IMAGE_COUNT as u32 {
            let image = image::RgbImage::from_fn(480, 270, |x, y| {
                let r = ((x * (index + 1) * 7 / 480 + y + index * 11) % 256) as u8;
                let g = ((y * 3 + index * 29 + x / 3) % 256) as u8;
                let b = ((x + y * 2 + index * 53) % 256) as u8;
                image::Rgb([r, g, b])
            });
            image.save(dir.join(format!("img-{index:02}.png")))?;
        }
        Ok(())
    }

    fn table_dense() -> Doc {
        let mut doc = Doc {
            name: "table-dense",
            text: String::with_capacity(270_000),
            ..Doc::default()
        };
        doc.text
            .push_str("表格密集基准：连续输入应落在此段，表格用于检验扫描、排版与重绘。\n\n");
        let mut section = 0usize;
        while doc.text.len() < 256 * 1024 {
            doc.text.push_str(&format!("## 表格组 {section}\n\n"));
            doc.text.push_str(
                "中文段落 alpha beta gamma，用于分隔相邻表格并触发换行排版。\n\n\
                 | 列 A | 列 B | 列 C | 列 D | 列 E | 列 F |\n\
                 | --- | --- | --- | --- | --- | --- |\n",
            );
            for row in 0..14 {
                doc.text.push_str(&format!(
                    "| 值 {section}-{row}-0 | alpha {row} | **粗体** {section} | `code_{row}` | 数值 {} | 备注 {} |\n",
                    section * 14 + row,
                    row % 7
                ));
            }
            doc.text.push('\n');
            doc.tables += 1;
            section += 1;
        }
        doc
    }

    fn image_dense() -> Doc {
        let mut doc = Doc {
            name: "image-dense",
            text: String::with_capacity(16_000),
            ..Doc::default()
        };
        doc.text
            .push_str("图片密集基准：连续输入应落在此段，图片使用本地生成的 PNG 文件。\n\n");
        for index in 0..IMAGE_BLOCKS {
            doc.text.push_str(&format!(
                "## 图片 {index}\n\n![图片 {index}](img-{:02}.png)\n\n",
                index % IMAGE_COUNT
            ));
            doc.text.push_str(
                "图注：本地生成的确定性格子渐变 PNG，480×270 像素，八张不同文件循环引用。\n\n",
            );
            doc.images += 1;
        }
        doc
    }

    const FORMULA_INLINE: [&str; 4] = [
        "$E = mc^2$",
        "$\\frac{a^2 + b^2}{c}$",
        "$\\sum_{i=1}^{n} x_i$",
        "$\\sqrt{x^2 + y^2}$",
    ];
    const FORMULA_DISPLAY: [&str; 4] = [
        "\\int_0^1 x^2 dx",
        "\\frac{\\sin x}{x}",
        "\\left( \\frac{1}{x} \\right)",
        "\\alpha + \\beta = \\gamma",
    ];

    fn formula_dense() -> Doc {
        let mut doc = Doc {
            name: "formula-dense",
            text: String::with_capacity(90_000),
            ..Doc::default()
        };
        doc.text
            .push_str("公式密集基准：连续输入应落在此段，公式由内置 TeX 子集排版。\n\n");
        let mut section = 0usize;
        while doc.text.len() < 80_000 {
            doc.text.push_str(&format!("## 公式组 {section}\n\n"));
            doc.text.push_str("行内公式 ");
            for (offset, formula) in FORMULA_INLINE.iter().enumerate() {
                if offset > 0 {
                    doc.text.push('、');
                }
                doc.text.push_str(formula);
                doc.inline_formulas += 1;
            }
            doc.text
                .push_str(" 与 **加粗**、`inline_code` 混排在同一段。\n\n");
            doc.text.push_str("$$\n");
            doc.text
                .push_str(FORMULA_DISPLAY[section % FORMULA_DISPLAY.len()]);
            doc.text.push_str("\n$$\n\n");
            doc.display_formulas += 1;
            doc.text.push_str(
                "说明段落：公式独占一行时居中，行内公式与正文共用基线；该段用于分隔相邻公式块。\n\n",
            );
            section += 1;
        }
        doc
    }

    fn mixed_large() -> Doc {
        let mut doc = Doc {
            name: "mixed-large",
            text: String::with_capacity(1_100_000),
            ..Doc::default()
        };
        doc.text.push_str(
            "混合大文档基准：连续输入应落在此段，下面混排表格、图片、公式、代码与列表。\n\n",
        );
        let mut section = 0usize;
        while doc.text.len() < 1_000_000 {
            doc.text.push_str(&format!("## 混合章节 {section}\n\n"));
            doc.text.push_str(
                "第 {i} 节正文：SodaMD 的块级视口虚拟化把段落、表格、代码块、公式与图片拆成独立块；\
                 输入、滚动和窗口宽度变化会触发缓存失效、排版与可见块重绘。\
                 alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu.\n\n"
                    .replace("{i}", &section.to_string())
                    .as_str(),
            );
            doc.text.push_str(&format!(
                "含行内公式 $E = mc^2$、$\\frac{{a^2 + b^2}}{{c}}$ 与 `inline_{section}`，用于触发同一段内的公式缓存重建。\n\n"
            ));
            doc.inline_formulas += 2;

            doc.text
                .push_str("| 名称 | 数值 | 状态 | 备注 |\n| --- | --- | --- | --- |\n");
            for row in 0..4 {
                doc.text.push_str(&format!(
                    "| 项 {section}-{row} | {} | 正常 | **粗体** 单元格 |\n",
                    section * 4 + row
                ));
            }
            doc.text.push('\n');
            doc.tables += 1;

            if section.is_multiple_of(2) {
                doc.text.push_str(&format!(
                    "```rust\nfn item_{section}(value: usize) -> usize {{\n    let label = \"soda-{section}\";\n    if value % 3 == 0 {{ value + label.len() }} else {{ value * 2 }}\n}}\n```\n\n"
                ));
                doc.code_blocks += 1;
            }

            if section.is_multiple_of(3) {
                doc.text.push_str("$$\n");
                doc.text
                    .push_str(FORMULA_DISPLAY[section % FORMULA_DISPLAY.len()]);
                doc.text.push_str("\n$$\n\n");
                doc.display_formulas += 1;
            }

            if section % 4 == 3 {
                doc.text.push_str(&format!(
                    "- 列表项一：中文内容 {section}\n- 列表项二：**加粗** 与 `code_{section}`\n- 列表项三：[链接](https://example.com/{section})\n\n"
                ));
            }

            if section % 6 == 5 {
                doc.text.push_str(&format!(
                    "![混合图片 {section}](img-{:02}.png)\n\n",
                    section % IMAGE_COUNT
                ));
                doc.images += 1;
            }
            section += 1;
        }
        doc
    }

    #[derive(Clone, Copy)]
    struct Summary {
        n: usize,
        median: f64,
        p95: f64,
        min: f64,
        max: f64,
    }

    fn summarize(samples: &[f64]) -> Summary {
        let mut ms = samples.to_vec();
        ms.sort_by(f64::total_cmp);
        let n = ms.len();
        let median = if n % 2 == 1 {
            ms[n / 2]
        } else {
            (ms[n / 2 - 1] + ms[n / 2]) / 2.0
        };
        let p95_index = ((n as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(n - 1);
        Summary {
            n,
            median,
            p95: ms[p95_index],
            min: ms[0],
            max: ms[n - 1],
        }
    }

    fn ms(elapsed: Duration) -> f64 {
        elapsed.as_secs_f64() * 1000.0
    }

    /// Complex-document open/first-screen, input, scroll and reflow proxy.
    ///
    /// Set `SODAMD_BENCH_COMPLEX_CSV` to a path to also write raw per-frame
    /// samples (`doc,phase,trial,sample,ms`).
    #[test]
    #[ignore = "manual release benchmark"]
    fn bench_complex_documents() {
        let image_dir = std::env::temp_dir().join(format!(
            "sodamd-bench-complex-images-{}",
            std::process::id()
        ));
        write_images(&image_dir).expect("write deterministic benchmark PNGs");

        let docs = [table_dense(), image_dense(), formula_dense(), mixed_large()];
        let mut csv_rows = vec!["doc,phase,trial,sample,ms".to_owned()];

        for doc in &docs {
            let mut open = Vec::with_capacity(TRIALS);
            let mut input = Vec::with_capacity(TRIALS * FRAMES);
            let mut scroll = Vec::with_capacity(TRIALS * FRAMES);
            let mut reflow = Vec::with_capacity(TRIALS * FRAMES);

            for trial in 0..TRIALS {
                let mut harness = Harness::new(doc, &image_dir);

                let started = Instant::now();
                let _ = std::hint::black_box(harness.frame(VIEW_W, vec![]));
                let elapsed = ms(started.elapsed());
                open.push(elapsed);
                csv_rows.push(format!("{},open,{trial},0,{elapsed:.3}", doc.name));

                for _ in 0..4 {
                    let _ = harness.frame(VIEW_W, vec![]);
                }
                let id = edit_id(harness.tab.id);
                table_grid::request_selection(&harness.ctx, id, 0..0, true);
                let _ = harness.frame(
                    VIEW_W,
                    vec![egui::Event::PointerMoved(egui::pos2(500.0, 400.0))],
                );
                // Let the pending focus request take effect so every timed
                // input frame is a real edit, not a focus-settling frame.
                let _ = harness.frame(VIEW_W, vec![]);

                let before = harness.tab.text.len();
                for sample in 0..FRAMES {
                    let previous_len = harness.tab.text.len();
                    let started = Instant::now();
                    let _ = std::hint::black_box(
                        harness.frame(VIEW_W, vec![egui::Event::Text("x".into())]),
                    );
                    let elapsed = ms(started.elapsed());
                    assert_eq!(
                        harness.tab.text.len(),
                        previous_len + 1,
                        "{}: timed input frame {sample} must insert one character",
                        doc.name
                    );
                    input.push(elapsed);
                    csv_rows.push(format!("{},input,{trial},{sample},{elapsed:.3}", doc.name));
                }
                assert!(
                    harness.tab.text.len() > before + 10,
                    "{}: typing events must reach the editor",
                    doc.name
                );

                for sample in 0..FRAMES {
                    let started = Instant::now();
                    let _ = std::hint::black_box(harness.frame(
                        VIEW_W,
                        vec![
                            egui::Event::PointerMoved(egui::pos2(500.0, 400.0)),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Line,
                                delta: egui::vec2(0.0, -5.0),
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    ));
                    let elapsed = ms(started.elapsed());
                    scroll.push(elapsed);
                    csv_rows.push(format!("{},scroll,{trial},{sample},{elapsed:.3}", doc.name));
                }

                for sample in 0..FRAMES {
                    let width = REFLOW_WIDTHS[sample % REFLOW_WIDTHS.len()];
                    let started = Instant::now();
                    let _ = std::hint::black_box(harness.frame(width, vec![]));
                    let elapsed = ms(started.elapsed());
                    reflow.push(elapsed);
                    csv_rows.push(format!("{},reflow,{trial},{sample},{elapsed:.3}", doc.name));
                }
            }

            println!(
                "complex_doc doc={} bytes={} lines={} tables={} images={} distinct_images={} inline_formulas={} display_formulas={} code_blocks={} trials={TRIALS} frames_per_phase={FRAMES}",
                doc.name,
                doc.text.len(),
                doc.text.lines().count(),
                doc.tables,
                doc.images,
                if doc.images > 0 {
                    IMAGE_COUNT.min(doc.images)
                } else {
                    0
                },
                doc.inline_formulas,
                doc.display_formulas,
                doc.code_blocks,
            );
            for (phase, samples) in [
                ("open", &open),
                ("input", &input),
                ("scroll", &scroll),
                ("reflow", &reflow),
            ] {
                let summary = summarize(samples);
                println!(
                    "complex_phase doc={} phase={phase} n={} median_ms={:.3} p95_ms={:.3} min_ms={:.3} max_ms={:.3}",
                    doc.name, summary.n, summary.median, summary.p95, summary.min, summary.max
                );
            }
        }

        let _ = std::fs::remove_dir_all(&image_dir);
        if let Ok(path) = std::env::var("SODAMD_BENCH_COMPLEX_CSV") {
            std::fs::write(&path, csv_rows.join("\n") + "\n")
                .unwrap_or_else(|error| panic!("write {path}: {error}"));
            println!("complex_csv path={path} rows={}", csv_rows.len() - 1);
        }
    }
}
