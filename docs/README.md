# Documentation

| Document | Purpose |
|---|---|
| [HANDOFF.md](HANDOFF.md) | Project status, known limitations, and technical notes for whoever picks up the work |
| [DOMAIN.md](DOMAIN.md) | Domain language, ownership boundaries, offset conventions, and core invariants (DDD-lite reference) |
| [HANDOFF_PROMPT.md](HANDOFF_PROMPT.md) | Prompt for handing the project to a new agent |
| [HANDOFF_MAINTAINABILITY.md](HANDOFF_MAINTAINABILITY.md) | Handoff for the maintainability observation and modular refactoring agent (MI baseline, workflow, next candidates) |
| [plans/2026-12-22-cicd-pipeline-design.md](plans/2026-12-22-cicd-pipeline-design.md) | CI/CD pipeline design (2026-12-22; completed and merged in PR #227) |
| [plans/2026-12-22-cicd-pipeline.md](plans/2026-12-22-cicd-pipeline.md) | CI/CD pipeline implementation plan (2026-12-22; completed and merged in PR #227) |
| [plans/2026-12-31-visual-polish.md](plans/2026-12-31-visual-polish.md) | UI visual polish plan: goals, metrics, audit and priorities (2026-12-31; branch `feat/visual-polish`) |
| [samples/sample_conflict.md](samples/sample_conflict.md) | Sample document for exercising external-change/conflict handling |
| [benchmarks/README.md](benchmarks/README.md) | Performance baseline index and measurement conventions |
| [benchmarks/2026-12-23-baseline.md](benchmarks/2026-12-23-baseline.md) | First Windows startup/memory baseline (0.3.1 / `2075f58`, debug) |
| [benchmarks/2026-12-23-release-profile.md](benchmarks/2026-12-23-release-profile.md) | Release startup profile, 5 MB memory/close root cause, and clean-close fast path |
| [benchmarks/2026-12-24-viewport-virtualization.md](benchmarks/2026-12-24-viewport-virtualization.md) | Segmented viewport virtualization: 5 MB startup, memory, clean-close A/B, and residual risks |
| [benchmarks/2026-12-24-p1-recheck.md](benchmarks/2026-12-24-p1-recheck.md) | Post-virtualization P1 frame trace recheck and remaining frame causes |
| [benchmarks/2026-12-27-plain-editor-baseline.md](benchmarks/2026-12-27-plain-editor-baseline.md) | Plain 5 MB release baseline and table-document comparison (before full-document block view) |
| [benchmarks/2026-12-27-block-view-migration.md](benchmarks/2026-12-27-block-view-migration.md) | Full-document block-view migration startup/memory/close baseline (close latency not yet met) |
| [benchmarks/2026-12-27-block-view-close-fix.md](benchmarks/2026-12-27-block-view-close-fix.md) | Block-view close-latency root cause and fix, plus 5 MB release gate recheck (49/49 valid samples) |
| [benchmarks/2026-12-31-complex-doc-baseline.md](benchmarks/2026-12-31-complex-doc-baseline.md) | Complex-document frame baseline (tables, images, formulas, mixed large): open/input/scroll/reflow medians and p95, hotspots and measurement limits |
| [benchmarks/2026-12-31-complex-doc-optimized.md](benchmarks/2026-12-31-complex-doc-optimized.md) | Complex-document optimization recheck: per-item Markdown parse cache, A/B input/scroll gains, open/reflow limits, and raw CSV evidence |
| [audits/accessibility-keyboard-2026-12-31.md](audits/accessibility-keyboard-2026-12-31.md) | Accessibility and keyboard-only path audit: custom control names/roles/states, modal focus lifecycle, shortcuts, focus rings, EN/ZH copy, and Top 5 quick wins |
| [../scripts/bench/README.md](../scripts/bench/README.md) | Corpus generator, startup measurement scripts, and safety boundaries |

## Project entry points

- [../README.md](../README.md) (Simplified Chinese) and [../README.en.md](../README.en.md) (English) - the project README in two files, each with a clickable language switcher at the top. Keep both versions in sync.
- [../AGENTS.md](../AGENTS.md) - repository-wide instructions and conventions for contributors and coding agents
- [../CONTRIBUTING.md](../CONTRIBUTING.md) - development setup and pull-request process
- [../SECURITY.md](../SECURITY.md) - security policy and reporting
- [../CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md) - community code of conduct
- [../CHANGELOG.md](../CHANGELOG.md) - notable changes
- [../assets/fonts/README.md](../assets/fonts/README.md) - embedded font inventory and licenses
