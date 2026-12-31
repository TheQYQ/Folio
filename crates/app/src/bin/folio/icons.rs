//! Unified linear vector icons drawn on a 16px / 20px grid with a consistent
//! 1.5px stroke (crisp at every DPI scale, zero external image dependencies).

use std::sync::Arc;

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Rounding, Stroke};

use crate::i18n::Strings;

/// Standard stroke width for in-app linear UI icons.
pub const STROKE: f32 = 1.5;

/// Slightly lighter stroke for frameless window control glyphs.
pub const WINDOW_STROKE: f32 = 1.25;

fn pen(color: Color32) -> Stroke {
    Stroke::new(STROKE, color)
}

fn polyline(painter: &Painter, points: &[Pos2], stroke: Stroke) {
    for pair in points.windows(2) {
        painter.line_segment([pair[0], pair[1]], stroke);
    }
}

/// Magnifier glyph on a 16px grid.
pub fn search(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    let lens = center + egui::vec2(-1.25, -1.25);
    painter.circle_stroke(lens, 4.25, stroke);
    painter.line_segment(
        [lens + egui::vec2(3.1, 3.1), center + egui::vec2(5.25, 5.25)],
        stroke,
    );
}

/// Plus glyph on a 16px grid.
pub fn plus(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    let across = egui::vec2(5.0, 0.0);
    let along = egui::vec2(0.0, 5.0);
    painter.line_segment([center - across, center + across], stroke);
    painter.line_segment([center - along, center + along], stroke);
}

/// Close cross glyph on a 16px grid.
pub fn close(painter: &Painter, center: Pos2, color: Color32) {
    close_with(painter, center, 4.0, pen(color));
}

/// Close cross glyph for the frameless window control bar.
pub fn close_window(painter: &Painter, center: Pos2, color: Color32) {
    close_with(painter, center, 4.5, Stroke::new(WINDOW_STROKE, color));
}

fn close_with(painter: &Painter, center: Pos2, half: f32, stroke: Stroke) {
    let d = egui::vec2(half, half);
    painter.line_segment([center - d, center + d], stroke);
    painter.line_segment(
        [
            center + egui::vec2(d.x, -d.y),
            center + egui::vec2(-d.x, d.y),
        ],
        stroke,
    );
}

/// Upward chevron on a 16px grid.
pub fn chevron_up(painter: &Painter, center: Pos2, color: Color32) {
    chevron_vertical(painter, center, true, pen(color));
}

/// Downward chevron on a 16px grid.
pub fn chevron_down(painter: &Painter, center: Pos2, color: Color32) {
    chevron_vertical(painter, center, false, pen(color));
}

fn chevron_vertical(painter: &Painter, center: Pos2, up: bool, stroke: Stroke) {
    let tip = if up { -1.75 } else { 1.75 };
    polyline(
        painter,
        &[
            center + egui::vec2(-3.5, -tip),
            center + egui::vec2(0.0, tip),
            center + egui::vec2(3.5, -tip),
        ],
        stroke,
    );
}

/// Folder disclosure chevron pointing right when folded, down when expanded.
pub fn chevron_disclosure(painter: &Painter, center: Pos2, expanded: bool, color: Color32) {
    let stroke = pen(color);
    if expanded {
        polyline(
            painter,
            &[
                egui::pos2(center.x - 3.0, center.y - 1.5),
                egui::pos2(center.x, center.y + 1.5),
                egui::pos2(center.x + 3.0, center.y - 1.5),
            ],
            stroke,
        );
    } else {
        polyline(
            painter,
            &[
                egui::pos2(center.x - 1.5, center.y - 3.0),
                egui::pos2(center.x + 1.5, center.y),
                egui::pos2(center.x - 1.5, center.y + 3.0),
            ],
            stroke,
        );
    }
}

/// Linear folder glyph on a 16px grid (closed or open).
pub fn folder(painter: &Painter, center: Pos2, open: bool, color: Color32) {
    let stroke = pen(color);
    let left = center.x - 6.0;
    let right = center.x + 6.0;
    let top = center.y - 4.75;
    let bottom = center.y + 4.75;
    if open {
        polyline(
            painter,
            &[
                egui::pos2(left, bottom),
                egui::pos2(left, top + 1.2),
                egui::pos2(left + 1.0, top),
                egui::pos2(left + 4.5, top),
                egui::pos2(left + 6.0, top + 1.8),
                egui::pos2(right - 1.0, top + 1.8),
                egui::pos2(right, top + 2.8),
            ],
            stroke,
        );
        polyline(
            painter,
            &[
                egui::pos2(left, bottom),
                egui::pos2(left + 1.6, top + 4.2),
                egui::pos2(right + 0.5, top + 4.2),
                egui::pos2(right - 1.1, bottom),
                egui::pos2(left, bottom),
            ],
            stroke,
        );
    } else {
        polyline(
            painter,
            &[
                egui::pos2(left, top + 1.2),
                egui::pos2(left + 1.0, top),
                egui::pos2(left + 4.5, top),
                egui::pos2(left + 6.0, top + 1.8),
                egui::pos2(right - 1.0, top + 1.8),
                egui::pos2(right, top + 2.8),
                egui::pos2(right, bottom - 1.0),
                egui::pos2(right - 1.0, bottom),
                egui::pos2(left + 1.0, bottom),
                egui::pos2(left, bottom - 1.0),
                egui::pos2(left, top + 1.2),
            ],
            stroke,
        );
    }
}

/// Empty-state folder glyph on a 20px grid.
pub fn folder_empty(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    let left = center.x - 9.0;
    let right = center.x + 9.0;
    let top = center.y - 7.0;
    let bottom = center.y + 7.0;
    polyline(
        painter,
        &[
            egui::pos2(left, top + 2.0),
            egui::pos2(left + 1.5, top),
            egui::pos2(left + 7.0, top),
            egui::pos2(left + 9.0, top + 2.5),
            egui::pos2(right - 1.5, top + 2.5),
            egui::pos2(right, top + 4.0),
            egui::pos2(right, bottom - 1.5),
            egui::pos2(right - 1.5, bottom),
            egui::pos2(left + 1.5, bottom),
            egui::pos2(left, bottom - 1.5),
            egui::pos2(left, top + 2.0),
        ],
        stroke,
    );
}

/// Empty-state outline glyph on a 20px grid (indented heading hierarchy bars).
pub fn outline_empty(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    let left = center.x - 7.5;
    painter.line_segment(
        [
            egui::pos2(left, center.y - 5.0),
            egui::pos2(center.x + 7.5, center.y - 5.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(left + 3.0, center.y),
            egui::pos2(center.x + 6.5, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(left + 6.0, center.y + 5.0),
            egui::pos2(center.x + 7.5, center.y + 5.0),
        ],
        stroke,
    );
}

/// Folded-corner document glyph on a 16px grid. When `markdown_accent` is
/// supplied, adds a crisp brand accent bottom bar echoing the `.md` icon.
pub fn file(painter: &Painter, center: Pos2, color: Color32, markdown_accent: Option<Color32>) {
    let stroke = pen(color);
    let rect = Rect::from_center_size(center, egui::vec2(10.0, 12.0));
    let (left, right, top, bottom) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    let fold = 3.5;
    polyline(
        painter,
        &[
            egui::pos2(left, top),
            egui::pos2(right - fold, top),
            egui::pos2(right, top + fold),
            egui::pos2(right, bottom),
            egui::pos2(left, bottom),
            egui::pos2(left, top),
        ],
        stroke,
    );
    polyline(
        painter,
        &[
            egui::pos2(right - fold, top),
            egui::pos2(right - fold, top + fold),
            egui::pos2(right, top + fold),
        ],
        stroke,
    );
    if let Some(accent) = markdown_accent {
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(left + 2.0, bottom - 3.2),
                egui::pos2(right - 2.0, bottom - 1.5),
            ),
            Rounding::same(0.75),
            accent,
        );
    }
}

/// Left sidebar toggle glyph on a 16px grid.
pub fn sidebar(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    let rect = Rect::from_center_size(center, egui::vec2(14.0, 12.0));
    painter.rect_stroke(rect, Rounding::same(2.0), stroke);
    painter.vline(rect.left() + 4.8, rect.y_range(), stroke);
}

/// Sun glyph (light theme switch) on a 16px grid.
pub fn sun(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    painter.circle_stroke(center, 2.75, stroke);
    for step in 0..8 {
        let angle = step as f32 * std::f32::consts::FRAC_PI_4;
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment([center + dir * 4.8, center + dir * 6.5], stroke);
    }
}

/// Crescent moon glyph (dark theme switch) on a 16px grid.
pub fn moon(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    // Exact circle-circle intersection in local coords, tilted -35 deg so the
    // crescent opens gracefully toward the top-right (Lucide moon geometry).
    let (r_out, r_in, d) = (5.5_f32, 4.4_f32, 3.0_f32);
    let u = (r_out * r_out - r_in * r_in + d * d) / (2.0 * d);
    let a_out = (r_out * r_out - u * u).max(0.0).sqrt().atan2(u);
    let a_in = (r_out * r_out - u * u).max(0.0).sqrt().atan2(u - d);
    let (sin_t, cos_t) = (-35.0_f32).to_radians().sin_cos();
    let place = |x: f32, y: f32| center + egui::vec2(x * cos_t - y * sin_t, x * sin_t + y * cos_t);

    let mut pts = Vec::with_capacity(34);
    for i in 0..=18 {
        // Outer arc: from -a_out counter-clockwise around the left to +a_out.
        let t = i as f32 / 18.0;
        let angle = -a_out - (std::f32::consts::TAU - 2.0 * a_out) * t;
        pts.push(place(angle.cos() * r_out, angle.sin() * r_out));
    }
    for i in 1..=14 {
        // Inner arc: from +a_in clockwise back to -a_in (via left side of cutout).
        let t = i as f32 / 14.0;
        let angle = a_in + (std::f32::consts::TAU - 2.0 * a_in) * t;
        pts.push(place(d + angle.cos() * r_in, angle.sin() * r_in));
    }
    polyline(painter, &pts, stroke);
}

/// Checkmark glyph for selected menu entries.
pub fn check(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = pen(color);
    polyline(
        painter,
        &[
            center + egui::vec2(-4.0, 0.2),
            center + egui::vec2(-1.2, 3.2),
            center + egui::vec2(4.2, -3.2),
        ],
        stroke,
    );
}

/// Minimize line for the frameless window control bar.
pub fn minimize(painter: &Painter, center: Pos2, color: Color32) {
    let across = egui::vec2(5.0, 0.0);
    painter.line_segment(
        [center - across, center + across],
        Stroke::new(WINDOW_STROKE, color),
    );
}

/// Maximize square for the frameless window control bar.
pub fn maximize(painter: &Painter, center: Pos2, color: Color32) {
    painter.rect_stroke(
        Rect::from_center_size(center, egui::vec2(9.5, 9.5)),
        Rounding::same(1.5),
        Stroke::new(WINDOW_STROKE, color),
    );
}

/// Restore double-square for the frameless window control bar.
pub fn restore(painter: &Painter, center: Pos2, color: Color32, fill: Color32) {
    let stroke = Stroke::new(WINDOW_STROKE, color);
    let size = egui::vec2(8.0, 8.0);
    let off = egui::vec2(1.8, -1.8);
    painter.rect_stroke(
        Rect::from_center_size(center + off, size),
        Rounding::same(1.5),
        stroke,
    );
    let front = Rect::from_center_size(center - off, size);
    painter.rect_filled(front, Rounding::same(1.5), fill);
    painter.rect_stroke(front, Rounding::same(1.5), stroke);
}

/// Color palette for rendering a Folio folded-page icon variant as vector geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppIconPalette {
    pub tile: Color32,
    pub border: Option<Color32>,
    pub front: Color32,
    pub mid: Color32,
    pub back: Color32,
}

/// User-selectable Folio application icon styles (P1–P8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppIcon {
    Obsidian,
    #[default]
    Paper,
    Forest,
    Crimson,
    Espresso,
    Indigo,
    Teal,
    Linen,
}

impl AppIcon {
    /// All icon styles in picker display order (2×4 grid: P1–P4, P5–P8).
    pub const ALL: [Self; 8] = [
        Self::Obsidian,
        Self::Paper,
        Self::Forest,
        Self::Crimson,
        Self::Espresso,
        Self::Indigo,
        Self::Teal,
        Self::Linen,
    ];

    /// Stable preference ID stored in `preferences.json`.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Obsidian => "obsidian",
            Self::Paper => "paper",
            Self::Forest => "forest",
            Self::Crimson => "crimson",
            Self::Espresso => "espresso",
            Self::Indigo => "indigo",
            Self::Teal => "teal",
            Self::Linen => "linen",
        }
    }

    /// Maps a stored ID back to an icon style, defaulting to [`Self::Paper`].
    pub fn from_id(id: &str) -> Self {
        match id {
            "obsidian" => Self::Obsidian,
            "paper" => Self::Paper,
            "forest" => Self::Forest,
            "crimson" => Self::Crimson,
            "espresso" => Self::Espresso,
            "indigo" => Self::Indigo,
            "teal" => Self::Teal,
            "linen" => Self::Linen,
            _ => Self::default(),
        }
    }

    /// Localized short name shown in the Settings icon picker.
    pub const fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Obsidian => s.icon_obsidian,
            Self::Paper => s.icon_paper,
            Self::Forest => s.icon_forest,
            Self::Crimson => s.icon_crimson,
            Self::Espresso => s.icon_espresso,
            Self::Indigo => s.icon_indigo,
            Self::Teal => s.icon_teal,
            Self::Linen => s.icon_linen,
        }
    }

    /// Vector colors matching the corresponding SVG / PNG asset.
    pub const fn palette(self) -> AppIconPalette {
        match self {
            Self::Obsidian => AppIconPalette {
                tile: Color32::from_rgb(0x18, 0x1A, 0x1F),
                border: None,
                front: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                mid: Color32::from_rgb(0xA8, 0xB0, 0xBC),
                back: Color32::from_rgb(0x52, 0x5A, 0x66),
            },
            Self::Paper => AppIconPalette {
                tile: Color32::from_rgb(0xF7, 0xF8, 0xFA),
                border: Some(Color32::from_rgb(0xD4, 0xDA, 0xE3)),
                front: Color32::from_rgb(0x19, 0x1C, 0x22),
                mid: Color32::from_rgb(0x5C, 0x66, 0x75),
                back: Color32::from_rgb(0xB8, 0xC1, 0xCE),
            },
            Self::Forest => AppIconPalette {
                tile: Color32::from_rgb(0x15, 0x36, 0x2B),
                border: None,
                front: Color32::from_rgb(0xF7, 0xFA, 0xF8),
                mid: Color32::from_rgb(0x7B, 0xC4, 0xA4),
                back: Color32::from_rgb(0x2D, 0x6E, 0x57),
            },
            Self::Crimson => AppIconPalette {
                tile: Color32::from_rgb(0x8C, 0x2B, 0x27),
                border: None,
                front: Color32::from_rgb(0xFF, 0xFD, 0xFB),
                mid: Color32::from_rgb(0xF2, 0xA7, 0x94),
                back: Color32::from_rgb(0xBF, 0x56, 0x4B),
            },
            Self::Espresso => AppIconPalette {
                tile: Color32::from_rgb(0x22, 0x1D, 0x19),
                border: None,
                front: Color32::from_rgb(0xFF, 0xFB, 0xF2),
                mid: Color32::from_rgb(0xE8, 0xA8, 0x4B),
                back: Color32::from_rgb(0x8F, 0x60, 0x27),
            },
            Self::Indigo => AppIconPalette {
                tile: Color32::from_rgb(0x26, 0x1B, 0x47),
                border: None,
                front: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                mid: Color32::from_rgb(0xB4, 0x9C, 0xF8),
                back: Color32::from_rgb(0x5E, 0x48, 0xA3),
            },
            Self::Teal => AppIconPalette {
                tile: Color32::from_rgb(0x12, 0x38, 0x42),
                border: None,
                front: Color32::from_rgb(0xF7, 0xFC, 0xFC),
                mid: Color32::from_rgb(0x6B, 0xC7, 0xCF),
                back: Color32::from_rgb(0x2A, 0x6C, 0x79),
            },
            Self::Linen => AppIconPalette {
                tile: Color32::from_rgb(0xEF, 0xEC, 0xE5),
                border: Some(Color32::from_rgb(0xD5, 0xCF, 0xC4)),
                front: Color32::from_rgb(0x1F, 0x21, 0x24),
                mid: Color32::from_rgb(0xD9, 0x5B, 0x2B),
                back: Color32::from_rgb(0xA3, 0x9C, 0x90),
            },
        }
    }

    fn png_bytes(self) -> &'static [u8] {
        match self {
            Self::Paper => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/icon.png"
            )),
            Self::Obsidian => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/variants/obsidian.png"
            )),
            Self::Forest => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/variants/forest.png"
            )),
            Self::Crimson => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/variants/crimson.png"
            )),
            Self::Espresso => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/variants/espresso.png"
            )),
            Self::Indigo => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/variants/indigo.png"
            )),
            Self::Teal => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/variants/teal.png"
            )),
            Self::Linen => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/icons/variants/linen.png"
            )),
        }
    }

    /// Decoded window/taskbar icon for this style.
    pub fn icon_data(self) -> Arc<egui::IconData> {
        eframe::icon_data::from_png_bytes(self.png_bytes())
            .unwrap_or_else(|e| panic!("embedded icon '{}' failed to decode: {e}", self.id()))
            .into()
    }
}

/// Folio folded-page brand mark matching `assets/icons/app.svg` and its
/// selectable P1–P8 palettes. Polygons are split into strictly convex parts
/// because egui's `convex_polygon` fills via a triangle fan.
pub fn brand_mark(painter: &Painter, rect: Rect, icon: AppIcon) {
    let s = rect.width().min(rect.height());
    let tile_rect = Rect::from_min_size(
        rect.min + egui::vec2(14.0, 14.0) * (s / 256.0),
        egui::vec2(228.0, 228.0) * (s / 256.0),
    );
    let rounding = Rounding::same(s * (52.0 / 256.0));
    let palette = icon.palette();

    painter.rect_filled(tile_rect, rounding, palette.tile);
    if let Some(border) = palette.border {
        painter.rect_stroke(
            tile_rect,
            rounding,
            Stroke::new((s * (2.5 / 256.0)).max(1.0), border),
        );
    }

    let map = |x: f32, y: f32| egui::pos2(rect.left() + x * s / 256.0, rect.top() + y * s / 256.0);
    let fill = |pts: &[(f32, f32)], color: Color32| {
        let mapped = pts.iter().map(|&(x, y)| map(x, y)).collect();
        painter.add(egui::Shape::convex_polygon(mapped, color, Stroke::NONE));
    };

    // Back facet (concave pentagon split into 1 triangle + 1 convex quad).
    fill(
        &[(59.0, 174.0), (100.3, 159.8), (96.6, 174.0)],
        palette.back,
    );
    fill(
        &[(59.0, 174.0), (96.6, 174.0), (143.2, 180.0), (132.7, 206.8)],
        palette.back,
    );

    // Mid facet (concave hexagon split into 2 convex quads).
    fill(
        &[(160.6, 80.4), (203.9, 85.7), (163.4, 176.0), (154.9, 139.9)],
        palette.mid,
    );
    fill(
        &[
            (154.9, 139.9),
            (163.4, 176.0),
            (103.1, 168.7),
            (107.5, 157.0),
        ],
        palette.mid,
    );

    // Front facet (convex quad).
    fill(
        &[(157.4, 49.6), (84.5, 75.6), (52.1, 170.3), (149.3, 135.5)],
        palette.front,
    );
}

#[cfg(test)]
mod tests {
    const EXPECTED_ICO_SIZES: [u16; 7] = [16, 24, 32, 48, 64, 128, 256];

    fn ico_sizes(bytes: &[u8]) -> Vec<u16> {
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        (0..count)
            .map(|i| {
                let w = bytes[6 + i * 16];
                if w == 0 { 256 } else { u16::from(w) }
            })
            .collect()
    }

    #[test]
    fn embedded_png_icons_decode_at_256px() {
        for (name, bytes) in [
            (
                "icon.png",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/icons/icon.png"
                ))
                .as_slice(),
            ),
            (
                "document.png",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/icons/document.png"
                ))
                .as_slice(),
            ),
        ] {
            let img = image::load_from_memory(bytes)
                .unwrap_or_else(|e| panic!("{name} failed to decode: {e}"));
            assert_eq!((img.width(), img.height()), (256, 256), "{name}");
        }
    }

    #[test]
    fn all_app_icon_variants_decode_and_roundtrip() {
        assert_eq!(super::AppIcon::default(), super::AppIcon::Paper);
        assert_eq!(super::AppIcon::from_id("unknown"), super::AppIcon::Paper);
        for icon in super::AppIcon::ALL {
            assert_eq!(super::AppIcon::from_id(icon.id()), icon);
            let data = icon.icon_data();
            let expected = if icon == super::AppIcon::Paper {
                [256, 256]
            } else {
                [128, 128]
            };
            assert_eq!([data.width, data.height], expected, "{}", icon.id());
        }
    }

    #[test]
    fn ico_files_contain_all_seven_standard_sizes() {
        for (name, bytes) in [
            (
                "icon.ico",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/icons/icon.ico"
                ))
                .as_slice(),
            ),
            (
                "document.ico",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/icons/document.ico"
                ))
                .as_slice(),
            ),
        ] {
            assert_eq!(ico_sizes(bytes), EXPECTED_ICO_SIZES, "{name}");
        }
    }
}
