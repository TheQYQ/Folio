//! Design tokens mapped onto an `egui::Style`. Widgets never carry a color or
//! size of their own: they read `ui.visuals()`, `ui.spacing()` or the text
//! styles, all of which are set here.

use eframe::egui::{
    self, Color32, FontFamily, FontId, Frame, Margin, Response, Rounding, Stroke, Style, TextStyle,
    Theme, Ui, Visuals, WidgetText,
};
use sodamd_theme::{Rgba8, Tokens};

use super::fonts::BOLD;

/// Token color as egui understands it (unmultiplied alpha).
pub fn color(c: Rgba8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// A token color blended toward another, for hover and selection fades.
pub fn blend(from: Rgba8, to: Rgba8, t: f32) -> Color32 {
    color(from.mix(to, t.clamp(0.0, 1.0)))
}

/// A token color with its alpha scaled by an animation progress.
pub fn fade(c: Rgba8, t: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r,
        c.g,
        c.b,
        (c.a as f32 * t.clamp(0.0, 1.0)).round() as u8,
    )
}

/// Paints the shared focus ring around a widget when it owns the keyboard.
pub fn focus_ring(
    ui: &Ui,
    response: &Response,
    rect: egui::Rect,
    rounding: Rounding,
    tokens: &Tokens,
) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            rounding,
            Stroke::new(
                tokens.control.focus_ring_width,
                color(tokens.colors.focus_ring),
            ),
        );
    }
}

fn finish_button(ui: &mut Ui, tokens: &Tokens, response: Response) -> Response {
    focus_ring(
        ui,
        &response,
        response.rect,
        Rounding::same(tokens.control.radius_small),
        tokens,
    );
    super::widgets::focus_scope_register(ui.ctx(), response.id);
    response
}

/// An egui color with its alpha scaled by an animation progress.
pub fn fade_color(c: Color32, t: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * t.clamp(0.0, 1.0)).round() as u8)
}

/// A smooth 0..1 hover/focus transition driven by egui's animation manager.
/// The id must be stable for the widget across frames.
pub fn motion(ctx: &egui::Context, id: egui::Id, active: bool, tokens: &Tokens) -> f32 {
    ctx.animate_bool_with_time_and_easing(
        id.with("motion"),
        active,
        tokens.motion.fast,
        egui::emath::easing::cubic_out,
    )
}

fn resolve_button_min(tokens: &Tokens, min_size: egui::Vec2) -> egui::Vec2 {
    if min_size == egui::Vec2::ZERO {
        egui::vec2(tokens.control.space_xl * 3.0, tokens.control.button_height)
    } else {
        min_size
    }
}

/// The one action a dialog or page is about. It carries the brand accent, so
/// the app's colour is where the user acts, not only where something is
/// selected; the darker `error` keeps the alert meaning to itself.
pub fn primary_button(
    ui: &mut Ui,
    tokens: &Tokens,
    text: impl Into<WidgetText>,
    min_size: egui::Vec2,
) -> Response {
    let c = &tokens.colors;
    // Swapped for this button only.
    let plain = ui.visuals().clone();
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut widgets.inactive, c.accent_fill),
        (&mut widgets.hovered, c.accent_fill_hover),
        (&mut widgets.active, c.accent_fill_active),
    ] {
        state.weak_bg_fill = color(fill);
        state.bg_fill = color(fill);
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0_f32, color(c.on_accent));
    }
    let response = ui
        .add(egui::Button::new(text).min_size(resolve_button_min(tokens, min_size)))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    *ui.visuals_mut() = plain;
    finish_button(ui, tokens, response)
}

/// A destructive confirmation button filled with the error color.
pub fn danger_button(
    ui: &mut Ui,
    tokens: &Tokens,
    text: impl Into<WidgetText>,
    min_size: egui::Vec2,
) -> Response {
    let c = &tokens.colors;
    let black = Rgba8::hex(0x000000);
    let plain = ui.visuals().clone();
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut widgets.inactive, color(c.error)),
        (&mut widgets.hovered, color(c.error.mix(black, 0.10))),
        (&mut widgets.active, color(c.error.mix(black, 0.20))),
    ] {
        state.weak_bg_fill = fill;
        state.bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0_f32, color(c.on_accent));
    }
    let response = ui
        .add(egui::Button::new(text).min_size(resolve_button_min(tokens, min_size)))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    *ui.visuals_mut() = plain;
    finish_button(ui, tokens, response)
}

/// A button that only answers with its label: the way out of a dialog, and
/// the other half of a pair that has one primary action. It stays quiet at
/// rest, takes a tinted well on hover and deepens on press.
pub fn ghost_button(
    ui: &mut Ui,
    tokens: &Tokens,
    text: impl Into<WidgetText>,
    min_size: egui::Vec2,
) -> Response {
    let c = &tokens.colors;
    let plain = ui.visuals().clone();
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut widgets.inactive, None),
        (&mut widgets.hovered, Some(inset(tokens))),
        (&mut widgets.active, Some(color(press_fill(tokens, true)))),
    ] {
        let fill = fill.unwrap_or(Color32::TRANSPARENT);
        state.weak_bg_fill = fill;
        state.bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0_f32, color(c.text));
    }
    let response = ui
        .add(egui::Button::new(text).min_size(resolve_button_min(tokens, min_size)))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    *ui.visuals_mut() = plain;
    finish_button(ui, tokens, response)
}

/// A button beside the primary one: a filled well with an outline, so it
/// reads as an action without competing for the eye. Hover sharpens the
/// outline and press deepens the well.
pub fn secondary_button(
    ui: &mut Ui,
    tokens: &Tokens,
    text: impl Into<WidgetText>,
    min_size: egui::Vec2,
) -> Response {
    let c = &tokens.colors;
    let plain = ui.visuals().clone();
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill, stroke) in [
        (&mut widgets.inactive, color(c.overlay), color(c.border)),
        (
            &mut widgets.hovered,
            color(hover_fill(tokens, true)),
            color(c.border_strong),
        ),
        (
            &mut widgets.active,
            color(press_fill(tokens, true)),
            color(c.border_strong),
        ),
    ] {
        state.weak_bg_fill = fill;
        state.bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0_f32, stroke);
        state.fg_stroke = Stroke::new(1.0_f32, color(c.text));
    }
    let response = ui
        .add(egui::Button::new(text).min_size(resolve_button_min(tokens, min_size)))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    *ui.visuals_mut() = plain;
    finish_button(ui, tokens, response)
}

/// Fill for a field, track or hovered row sitting on a floating surface. In
/// the dark palette `surface_alt` and `overlay` are almost the same, so the
/// next neutral step (`border`) keeps wells readable without adding a token.
pub fn inset(tokens: &Tokens) -> Color32 {
    color(hover_fill(tokens, true))
}

/// Hover backdrop color for a control on either a floating overlay or chrome.
pub fn hover_fill(tokens: &Tokens, on_overlay: bool) -> Rgba8 {
    let c = &tokens.colors;
    if on_overlay && c.bg.luminance() < 0.5 {
        c.border
    } else {
        c.surface_alt
    }
}

/// Pressed backdrop color for a control on either a floating overlay or chrome.
pub fn press_fill(tokens: &Tokens, on_overlay: bool) -> Rgba8 {
    let c = &tokens.colors;
    if c.bg.luminance() < 0.5 {
        if on_overlay {
            c.border_strong
        } else {
            c.border
        }
    } else {
        c.border.mix(c.border_strong, 0.45)
    }
}

/// Unified hover/press backdrop fill for custom interactive rows and buttons.
pub fn interactive_fill(
    tokens: &Tokens,
    hover_t: f32,
    pressed: bool,
    on_overlay: bool,
) -> Option<Color32> {
    if pressed {
        Some(color(press_fill(tokens, on_overlay)))
    } else if hover_t > 0.0 {
        Some(fade(hover_fill(tokens, on_overlay), hover_t))
    } else {
        None
    }
}

/// Mode that turns off idle repaints and transitions for a CPU renderer.
///
/// On a software rasterizer (for example the WARP adapter a Windows cloud VM
/// exposes) every frame costs tens to hundreds of milliseconds of CPU. A
/// blinking caret then keeps the window repainting at idle, and hover fades
/// add extra full-window frames for no visible benefit, so both are disabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Motion {
    /// Disable the caret blink and the shared animation duration.
    pub reduced: bool,
}

impl Motion {
    /// Motion policy for a freshly started app whose adapter is known to be
    /// software-only.
    pub const REDUCED: Self = Self { reduced: true };
}

/// Installs both appearances so switching is a single `ctx.set_theme`.
///
/// Tests construct contexts directly without `eframe`, so the default
/// (non-software) appearance is installed through this helper.
#[cfg(test)]
pub fn install(ctx: &egui::Context) {
    install_with(ctx, Motion::default());
}

/// Installs both appearances with a motion policy.
pub fn install_with(ctx: &egui::Context, motion: Motion) {
    ctx.set_style_of(Theme::Light, style_with(&Tokens::light(), motion));
    ctx.set_style_of(Theme::Dark, style_with(&Tokens::dark(), motion));
}

/// The egui style for one appearance with a motion policy.
pub fn style_with(tokens: &Tokens, motion: Motion) -> Style {
    let mut style = Style {
        visuals: if tokens.colors.bg.luminance() < 0.5 {
            Visuals::dark()
        } else {
            Visuals::light()
        },
        ..Style::default()
    };
    apply_text_styles(&mut style, tokens);
    apply_spacing(&mut style, tokens, motion);
    apply_visuals(&mut style, tokens, motion);
    apply_widgets(&mut style, tokens);
    style
}

fn apply_text_styles(style: &mut Style, tokens: &Tokens) {
    let t = &tokens.typography;
    let bold = FontFamily::Name(BOLD.into());
    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new(t.caption, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(t.ui, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(t.ui, FontFamily::Proportional),
        ),
        (TextStyle::Heading, FontId::new(t.title, bold.clone())),
        (
            TextStyle::Monospace,
            FontId::new(t.code, FontFamily::Monospace),
        ),
        (TextStyle::Name("Strong".into()), FontId::new(t.ui, bold)),
    ]
    .into_iter()
    .collect();
}

fn apply_spacing(style: &mut Style, tokens: &Tokens, motion: Motion) {
    let k = &tokens.control;
    style.spacing.item_spacing = egui::vec2(k.space_sm, k.space_sm);
    style.spacing.button_padding = egui::vec2(k.space_md, k.space_xs);
    // Also the minimum height of buttons, menu entries and inputs.
    style.spacing.interact_size = egui::vec2(k.hit_min, k.menu_item_height);
    style.spacing.menu_margin = Margin::same(k.space_xs);
    style.spacing.window_margin = Margin::same(k.space_lg);
    // Area fade-in and built-in widget animations share the motion token.
    // A software renderer skips them: a transition there costs whole frames.
    style.animation_time = if motion.reduced {
        0.0
    } else {
        tokens.motion.normal
    };
    // A thin floating bar in the text color instead of egui's solid gray one.
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: true,
        bar_width: k.space_sm,
        bar_inner_margin: k.space_xs,
        foreground_color: true,
        ..egui::style::ScrollStyle::floating()
    };
}

fn apply_visuals(style: &mut Style, tokens: &Tokens, motion: Motion) {
    let c = &tokens.colors;
    let k = &tokens.control;
    let border = || Stroke::new(k.border_width, color(c.border));
    let v = &mut style.visuals;
    // Let widget states choose their own ink; labels still fall back to `text`.
    v.override_text_color = None;
    v.panel_fill = color(c.surface);
    v.window_fill = color(c.overlay);
    v.window_stroke = border();
    v.window_rounding = Rounding::same(k.radius_large);
    v.menu_rounding = Rounding::same(k.radius_medium);
    v.faint_bg_color = color(c.surface_alt);
    v.extreme_bg_color = color(c.surface_alt);
    v.code_bg_color = color(c.code_bg);
    v.hyperlink_color = color(c.accent_text);
    v.warn_fg_color = color(c.warning_text);
    v.error_fg_color = color(c.error_text);
    v.selection.bg_fill = color(c.selection);
    v.selection.stroke = Stroke::NONE;
    v.window_shadow = shadow(tokens);
    v.popup_shadow = shadow(tokens);
    v.text_cursor.stroke = Stroke::new(k.caret_width, color(c.accent));
    v.text_cursor.on_duration = 0.55;
    v.text_cursor.off_duration = 0.45;
    // A blinking caret schedules a repaint every half second even at idle;
    // a CPU rasterizer cannot afford that, so the caret stays solid.
    v.text_cursor.blink = !motion.reduced;
}

fn apply_widgets(style: &mut Style, tokens: &Tokens) {
    let c = &tokens.colors;
    let k = &tokens.control;
    let control_rounding = Rounding::same(k.radius_small);
    let v = &mut style.visuals;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = color(c.surface);
    w.noninteractive.weak_bg_fill = color(c.surface);
    // egui draws the seam between two panels with this stroke, so it is the
    // hairline that separates the chrome from the canvas.
    w.noninteractive.bg_stroke = Stroke::new(k.border_width, color(c.divider));
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, color(c.text));
    w.noninteractive.rounding = control_rounding;
    w.inactive.bg_fill = color(c.surface_alt);
    w.inactive.weak_bg_fill = color(c.surface_alt);
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0_f32, color(c.text));
    w.inactive.rounding = control_rounding;
    let hovered = color(hover_fill(tokens, true));
    let active = color(press_fill(tokens, true));
    w.hovered.weak_bg_fill = hovered;
    w.hovered.bg_fill = hovered;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.0_f32, color(c.text));
    w.hovered.rounding = control_rounding;
    w.active.weak_bg_fill = active;
    w.active.bg_fill = active;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.0_f32, color(c.text));
    w.active.rounding = control_rounding;
    w.open = w.hovered;
}

/// Soft, warm elevation shared by popups and dialogs.
pub fn shadow(tokens: &Tokens) -> egui::Shadow {
    let c = &tokens.colors;
    let mut shadow = egui::Shadow::NONE;
    shadow.offset = egui::vec2(0.0, c.shadow_offset);
    shadow.blur = c.shadow_blur;
    shadow.color = color(c.shadow);
    shadow
}

/// Ultra-light ambient shadow for the floating document sheet.
pub fn paper_shadow(tokens: &Tokens) -> egui::Shadow {
    let dark = tokens.colors.bg.luminance() < 0.5;
    let tint = if dark {
        Rgba8::hex_alpha(0x000000, 56)
    } else {
        Rgba8::hex_alpha(0x1F2328, 10)
    };
    egui::Shadow {
        offset: egui::vec2(0.0, 1.0),
        blur: if dark { 12.0 } else { 6.0 },
        spread: 0.0,
        color: color(tint),
    }
}

/// The one floating surface used by dialogs, the command palette and the
/// find bar. `padding` lets compact bars sit closer to their edges while
/// dialogs keep the same generous inset.
pub fn overlay_frame(tokens: &Tokens, padding: f32) -> Frame {
    let control = &tokens.control;
    Frame::none()
        .fill(color(tokens.colors.overlay))
        .stroke(Stroke::new(
            control.border_width,
            color(tokens.colors.border),
        ))
        .rounding(Rounding::same(control.radius_large))
        .inner_margin(Margin::same(padding))
        .shadow(shadow(tokens))
}

/// Floating popup frame for menus, context menus and the slash picker,
/// matching `visuals.menu_rounding`.
pub fn menu_frame(tokens: &Tokens) -> Frame {
    let control = &tokens.control;
    Frame::none()
        .fill(color(tokens.colors.overlay))
        .stroke(Stroke::new(
            control.border_width,
            color(tokens.colors.border),
        ))
        .rounding(Rounding::same(control.radius_medium))
        .inner_margin(Margin::same(control.space_xs))
        .shadow(shadow(tokens))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_disables_caret_blink_and_transitions() {
        let tokens = Tokens::light();
        let normal = style_with(&tokens, Motion::default());
        assert!(normal.visuals.text_cursor.blink);
        assert_eq!(normal.animation_time, tokens.motion.normal);
        assert_eq!(
            normal.visuals.text_cursor.stroke.color,
            color(tokens.colors.accent)
        );

        let reduced = style_with(&tokens, Motion::REDUCED);
        assert!(!reduced.visuals.text_cursor.blink);
        assert_eq!(reduced.animation_time, 0.0);
        // The caret keeps its width and colour; only the blink stops.
        assert_eq!(
            reduced.visuals.text_cursor.stroke,
            normal.visuals.text_cursor.stroke
        );

        let dark = Tokens::dark();
        let dark_style = style_with(&dark, Motion::default());
        assert_ne!(
            dark_style.visuals.widgets.hovered.weak_bg_fill,
            color(dark.colors.overlay)
        );
        assert_ne!(
            dark_style.visuals.widgets.active.weak_bg_fill,
            dark_style.visuals.widgets.hovered.weak_bg_fill
        );
    }
}
