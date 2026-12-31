//! Stateless egui widgets and layout helpers shared by the shell and dialogs.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align, Align2, Color32, FontFamily, FontId, Layout, Painter, Pos2, Rect, Response,
    RichText, Rounding, Sense, Stroke, TextFormat, Ui, UiBuilder, ViewportCommand,
};
use folio_document::outline::Heading;
use folio_theme::{Rgba8, Tokens};

use super::{fonts, icons, style, tabs::TreeEntry};

/// A document tab's parts: the whole tab and its close button.
pub(crate) struct Chip {
    pub(crate) response: Response,
    pub(crate) close: Option<Response>,
}

/// Keyboard focus order and opener of the modal foreground surface.
#[derive(Clone, Default)]
struct FocusScope {
    owner: Option<egui::Id>,
    order: Vec<egui::Id>,
    preferred: Option<egui::Id>,
    opener: Option<egui::Id>,
    registering: bool,
}

fn focus_scope_key() -> egui::Id {
    egui::Id::new("folio-focus-scope")
}

fn with_focus_scope<R>(ctx: &egui::Context, f: impl FnOnce(&mut FocusScope) -> R) -> R {
    ctx.data_mut(|data| f(data.get_temp_mut_or_default::<FocusScope>(focus_scope_key())))
}

/// Starts (or restarts) the focus order of a foreground surface. The widget
/// that owned focus before the surface opened is remembered for restoration.
pub(crate) fn focus_scope_begin(ctx: &egui::Context, key: egui::Id) {
    let focused = ctx.memory(|memory| memory.focused());
    with_focus_scope(ctx, |scope| {
        if scope.owner != Some(key) {
            scope.owner = Some(key);
            scope.opener = focused;
        }
        scope.order.clear();
        scope.preferred = None;
        scope.registering = true;
    });
}

/// Adds one focusable widget to the foreground surface's tab order.
pub(crate) fn focus_scope_register(ctx: &egui::Context, id: egui::Id) {
    with_focus_scope(ctx, |scope| {
        if scope.registering && !scope.order.contains(&id) {
            scope.order.push(id);
        }
    });
}

/// Picks the widget that receives the initial focus in the foreground scope.
pub(crate) fn focus_scope_prefer(ctx: &egui::Context, id: egui::Id) {
    with_focus_scope(ctx, |scope| {
        if scope.registering && scope.order.contains(&id) {
            scope.preferred = Some(id);
        }
    });
}

/// Whether `id` belongs to the foreground surface's current tab order.
#[cfg(test)]
pub(crate) fn focus_scope_contains(ctx: &egui::Context, id: egui::Id) -> bool {
    with_focus_scope(ctx, |scope| scope.order.contains(&id))
}

/// Finishes the foreground surface's frame and moves focus into it when it
/// would otherwise stay on the background or escape the order.
pub(crate) fn focus_scope_end(ctx: &egui::Context) {
    let focused = ctx.memory(|memory| memory.focused());
    let mut target = None;
    with_focus_scope(ctx, |scope| {
        scope.registering = false;
        if scope.order.is_empty() {
            return;
        }
        if focused.is_none_or(|id| !scope.order.contains(&id)) {
            target = scope
                .preferred
                .filter(|id| scope.order.contains(id))
                .or_else(|| scope.order.first().copied());
        }
    });
    if let Some(id) = target {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

/// Keeps keyboard focus and Tab inside the open foreground scope before
/// egui's own navigation runs. Call only while a foreground surface is open.
pub(crate) fn trap_foreground_focus(
    ctx: &egui::Context,
    key: egui::Id,
    events: &mut Vec<egui::Event>,
) {
    let focused = ctx.memory(|memory| memory.focused());
    let state = with_focus_scope(ctx, |scope| {
        (scope.owner == Some(key)).then(|| (scope.order.clone(), scope.preferred))
    });
    let order = state
        .as_ref()
        .map(|(order, preferred)| {
            let order = order
                .iter()
                .copied()
                .filter(|id| ctx.read_response(*id).is_some())
                .collect::<Vec<_>>();
            (order, *preferred)
        })
        .unwrap_or_default();
    if order.0.is_empty() {
        // The surface just opened, before its widgets registered: release any
        // background focus and swallow Tab so native navigation cannot move.
        if focused.is_some() {
            ctx.memory_mut(|memory| memory.stop_text_input());
        }
        events.retain(|event| {
            !matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::Tab,
                    pressed: true,
                    ..
                }
            )
        });
        return;
    }
    let (order, preferred) = order;
    let mut shift = false;
    let mut tabbed = false;
    events.retain(|event| match event {
        egui::Event::Key {
            key: egui::Key::Tab,
            pressed: true,
            modifiers,
            ..
        } => {
            shift = modifiers.shift;
            tabbed = true;
            false
        }
        _ => true,
    });
    let current = order.iter().position(|id| Some(*id) == focused);
    if let Some(id) = focused.filter(|id| order.contains(id)) {
        ctx.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }
    let initial = preferred
        .filter(|id| order.contains(id))
        .unwrap_or(order[0]);
    let target = if tabbed {
        match current {
            Some(current) => {
                let step = if shift { order.len() - 1 } else { 1 };
                Some(order[(current + step) % order.len()])
            }
            None => Some(initial),
        }
    } else if current.is_none() {
        Some(initial)
    } else {
        None
    };
    if let Some(id) = target {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

/// Leaves the foreground scope and returns the opener that should receive
/// focus back. `None` means no scope was open.
pub(crate) fn focus_scope_release(ctx: &egui::Context) -> Option<Option<egui::Id>> {
    with_focus_scope(ctx, |scope| {
        scope.owner.take()?;
        scope.order.clear();
        scope.preferred = None;
        scope.registering = false;
        Some(scope.opener.take())
    })
}

/// Gives an existing AccessKit node a programmatic name.
pub(crate) fn set_accessible_name(ctx: &egui::Context, id: egui::Id, label: &str) {
    let label = label.to_owned();
    ctx.accesskit_node_builder(id, |builder| builder.set_name(label));
}

/// Marks a label response as a live status region (or an alert when
/// `assertive`) so screen readers announce changes without moving focus.
pub(crate) fn announce(ui: &Ui, response: &Response, assertive: bool) {
    ui.ctx().accesskit_node_builder(response.id, |builder| {
        builder.set_role(if assertive {
            egui::accesskit::Role::Alert
        } else {
            egui::accesskit::Role::Status
        });
        builder.set_live(if assertive {
            egui::accesskit::Live::Assertive
        } else {
            egui::accesskit::Live::Polite
        });
    });
}

/// A hairline that separates groups inside a horizontal toolbar.
pub(crate) fn vertical_rule(ui: &mut Ui, tokens: &Tokens) {
    let height = tokens.typography.ui + tokens.control.space_sm;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(tokens.control.border_width, height),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, Rounding::ZERO, style::color(tokens.colors.border));
}

/// One hit of the folder search: a bold file name, its line number and a
/// muted snippet on one line. Hover lifts only the text, never a border.
pub(crate) fn search_result_row(
    ui: &mut Ui,
    tokens: &Tokens,
    name: &str,
    line: usize,
    snippet: &str,
) -> Response {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(
            ui.available_width(),
            control.button_height + control.space_sm,
        ),
        Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let accessible = format!("{name}:{} {snippet}", line + 1);
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &accessible)
    });
    focus_scope_register(ui.ctx(), response.id);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hover_t = style::motion(ui.ctx(), response.id, response.hovered(), tokens);
    if let Some(fill) =
        style::interactive_fill(tokens, hover_t, response.is_pointer_button_down_on(), true)
    {
        ui.painter()
            .rect_filled(rect, Rounding::same(control.radius_small), fill);
    }
    let inner_width = rect.width() - 2.0 * control.space_md;
    let name_color = style::blend(colors.text, colors.accent_text, hover_t);
    let file = row_text(
        ui,
        name,
        FontId::new(typography.ui, FontFamily::Name(fonts::BOLD.into())),
        name_color,
        inner_width * 0.48,
    );
    let number = row_text(
        ui,
        &format!(":{}", line + 1),
        FontId::new(typography.caption, FontFamily::Monospace),
        style::color(colors.text_tertiary),
        inner_width * 0.2,
    );
    let prefix = file.size().x + control.space_xs + number.size().x;
    let snippet = row_text(
        ui,
        snippet.trim(),
        FontId::proportional(typography.ui),
        style::color(colors.text_secondary),
        (inner_width - prefix - control.space_md).max(control.space_xl),
    );
    let painter = ui.painter();
    let left = rect.left() + control.space_md;
    let middle = rect.center().y;
    painter.galley(
        egui::pos2(left, middle - file.size().y / 2.0),
        file.clone(),
        name_color,
    );
    let number_x = left + file.size().x + control.space_xs;
    painter.galley(
        egui::pos2(number_x, middle - number.size().y / 2.0),
        number.clone(),
        style::color(colors.text_tertiary),
    );
    painter.galley(
        egui::pos2(
            number_x + number.size().x + control.space_md,
            middle - snippet.size().y / 2.0,
        ),
        snippet,
        style::color(colors.text_secondary),
    );
    style::focus_ring(
        ui,
        &response,
        rect,
        Rounding::same(control.radius_small),
        tokens,
    );
    response
}

/// A full-width row of the command palette.
pub(crate) fn palette_row(ui: &mut Ui, tokens: &Tokens, label: &str, selected: bool) -> Response {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let size = egui::vec2(
        ui.available_width(),
        control.button_height + control.space_xs,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let enabled = ui.is_enabled();
    let label_owned = label.to_owned();
    response.widget_info(move || {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            enabled,
            selected,
            &label_owned,
        )
    });
    focus_scope_register(ui.ctx(), response.id);
    let selected_t = style::motion(ui.ctx(), response.id.with("selected"), selected, tokens);
    let hover_t = style::motion(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() && !selected,
        tokens,
    );
    let pressed = response.is_pointer_button_down_on();
    if selected_t > 0.0 {
        let fill = if pressed {
            style::color(colors.accent_soft_hover)
        } else {
            style::fade(colors.accent_soft, selected_t)
        };
        ui.painter().rect_filled(rect, control.radius_small, fill);
        let left = rect.left();
        let bar_rect = egui::Rect::from_min_size(
            egui::pos2(left, rect.top() + control.space_sm),
            egui::vec2(
                control.border_width * 2.0,
                rect.height() - 2.0 * control.space_sm,
            ),
        );
        ui.painter().rect_filled(
            bar_rect,
            Rounding::same(control.border_width),
            style::fade(colors.accent, selected_t),
        );
    } else if let Some(fill) = style::interactive_fill(tokens, hover_t, pressed, true) {
        ui.painter().rect_filled(rect, control.radius_small, fill);
    }
    let color = style::blend(colors.text, colors.accent_text, selected_t);
    let font = if selected {
        FontId::new(typography.ui, FontFamily::Name(fonts::BOLD.into()))
    } else {
        FontId::proportional(typography.ui)
    };
    ui.painter().text(
        rect.left_center() + egui::vec2(control.space_md, 0.0),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    style::focus_ring(
        ui,
        &response,
        rect,
        Rounding::same(control.radius_small),
        tokens,
    );
    response
}

/// A dialog's button row, right-aligned: a bare right-to-left layout would
/// take the rest of the dialog's height and stretch the window.
pub(crate) fn button_row(ui: &mut Ui, tokens: &Tokens, buttons: impl FnOnce(&mut Ui)) {
    let size = egui::vec2(ui.available_width(), tokens.control.button_height);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), buttons);
}

/// Dims the shell and takes its pointer input while a modal surface is up.
pub(crate) fn modal_backdrop(ctx: &egui::Context, tokens: &Tokens, id: &str) -> Response {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .movable(false)
        .interactable(true)
        .constrain(false)
        .show(ctx, |ui| {
            // The scrim closes floating panels on click but is never a tab stop
            // or an AccessKit node of its own.
            let (rect, response) = ui.allocate_exact_size(
                screen.size(),
                Sense {
                    click: true,
                    drag: false,
                    focusable: false,
                },
            );
            ui.painter()
                .rect_filled(rect, Rounding::ZERO, style::color(tokens.colors.scrim));
            response
        })
        .inner
}

/// The name of a floating surface: an accent tick and the title.
pub(crate) fn overlay_title(ui: &mut Ui, tokens: &Tokens, title: &str) {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    ui.horizontal(|ui| {
        let height = typography.h4 * typography.line_height_heading;
        let (mark, _) = ui.allocate_exact_size(
            egui::vec2(control.focus_ring_width + control.space_xs, height),
            Sense::hover(),
        );
        ui.painter().rect_filled(
            Rect::from_center_size(
                mark.center(),
                egui::vec2(control.focus_ring_width, height * 0.78),
            ),
            Rounding::same(control.focus_ring_width / 2.0),
            style::color(colors.accent),
        );
        ui.add(egui::Label::new(
            RichText::new(title)
                .font(FontId::new(
                    typography.h4,
                    FontFamily::Name(fonts::BOLD.into()),
                ))
                .color(style::color(colors.text)),
        ));
    });
}

/// A borderless title bar: the name of the surface and one quiet close button.
/// Returns whether that button was clicked.
pub(crate) fn overlay_header(ui: &mut Ui, tokens: &Tokens, title: &str, close_hint: &str) -> bool {
    let mut close = false;
    let row_h = tokens
        .control
        .hit_min
        .max(tokens.typography.h4 * tokens.typography.line_height_heading);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), row_h),
        Layout::left_to_right(Align::Center),
        |ui| {
            overlay_title(ui, tokens, title);
            if !close_hint.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = icon_button(ui, tokens, icons::close, close_hint)
                        .on_hover_text(close_hint)
                        .clicked();
                });
            }
        },
    );
    close
}

/// The shared modal window: no egui title bar, the floating overlay surface,
/// centered, and clamped so a narrow window keeps it on screen.
pub(crate) fn overlay_dialog<R>(
    ctx: &egui::Context,
    tokens: &Tokens,
    id: &str,
    title: &str,
    close_hint: &str,
    width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<(R, bool)> {
    let control = &tokens.control;
    let max_width = (ctx.screen_rect().width() - 2.0 * (control.space_xl + control.space_lg))
        .max(control.space_xl * 8.0);
    egui::Window::new(title)
        .id(egui::Id::new(id))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .frame(style::overlay_frame(tokens, control.space_xl))
        .show(ctx, |ui| {
            let width = width.min(max_width);
            ui.set_width(width);
            let close = overlay_header(ui, tokens, title, close_hint);
            ui.add_space(control.space_md);
            let result = add_contents(ui);
            (result, close)
        })
        .and_then(|inner| inner.inner)
}

/// A hairline and the right-aligned actions that close every dialog.
pub(crate) fn dialog_footer(ui: &mut Ui, tokens: &Tokens, buttons: impl FnOnce(&mut Ui)) {
    let control = &tokens.control;
    ui.add_space(control.space_lg);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), control.border_width),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, Rounding::ZERO, style::color(tokens.colors.border));
    ui.add_space(control.space_md);
    button_row(ui, tokens, buttons);
}

/// Secondary explanatory copy inside a dialog.
pub(crate) fn dialog_copy(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(FontId::proportional(tokens.typography.ui))
                .color(style::color(tokens.colors.text_secondary)),
        )
        .wrap(),
    );
}

/// A quiet input surface shared by the find bar, folder search and palette:
/// a tinted field without an outline until it owns the keyboard.
pub(crate) struct TextInputOptions<'a> {
    pub(crate) id: &'a str,
    pub(crate) hint: &'a str,
    pub(crate) width: f32,
    pub(crate) font_size: f32,
    pub(crate) leading: Option<fn(&Painter, Pos2, Color32)>,
}

pub(crate) fn text_input(
    ui: &mut Ui,
    tokens: &Tokens,
    text: &mut String,
    options: TextInputOptions<'_>,
) -> Response {
    let TextInputOptions {
        id,
        hint,
        width,
        font_size,
        leading,
    } = options;
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let mut response = None;
    let output = egui::Frame::none()
        .fill(style::inset(tokens))
        .stroke(Stroke::new(
            control.border_width,
            style::color(colors.border),
        ))
        .rounding(Rounding::same(control.radius_small))
        .inner_margin(egui::Margin::symmetric(control.space_md, control.space_xs))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                if let Some(icon) = leading {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(control.space_lg, typography.body),
                        Sense::hover(),
                    );
                    icon(ui.painter(), rect.center(), style::color(colors.text_muted));
                }
                let field = ui.add(
                    egui::TextEdit::singleline(text)
                        .id(egui::Id::new(id))
                        .frame(false)
                        .desired_width(ui.available_width())
                        .hint_text(hint)
                        .font(FontId::proportional(font_size))
                        .margin(egui::Margin::symmetric(0.0, control.space_xs)),
                );
                response = Some(field);
            });
        });
    let focused = response.as_ref().is_some_and(Response::has_focus);
    if focused {
        ui.painter().rect_stroke(
            output.response.rect,
            Rounding::same(control.radius_small),
            Stroke::new(control.focus_ring_width, style::color(colors.focus_ring)),
        );
    }
    let field = response.expect("the input is always drawn");
    focus_scope_register(ui.ctx(), field.id);
    if !hint.is_empty() {
        set_accessible_name(ui.ctx(), field.id, hint);
    }
    field
}

/// A `text_input` with an explicit programmatic name, so assistive technology
/// never has to fall back to the placeholder hint.
pub(crate) fn labeled_text_input(
    ui: &mut Ui,
    tokens: &Tokens,
    text: &mut String,
    options: TextInputOptions<'_>,
    label: &str,
) -> Response {
    let field = text_input(ui, tokens, text, options);
    set_accessible_name(ui.ctx(), field.id, label);
    field
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SegmentStyle {
    Pill,
    TextTab,
}

/// One side of a segmented control. Pill controls use an elevated selected
/// surface; text tabs use a single underline and keep the chrome continuous.
fn choice_button(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    selected: bool,
    width: f32,
    height: f32,
    style: SegmentStyle,
) -> Response {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width.max(control.hit_min), height),
        Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let enabled = ui.is_enabled();
    let label_owned = label.to_owned();
    response.widget_info(move || {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            enabled,
            selected,
            &label_owned,
        )
    });
    focus_scope_register(ui.ctx(), response.id);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let rounding = Rounding::same(control.radius_small);
    let selected_t = style::motion(ui.ctx(), response.id.with("selected"), selected, tokens);
    let hover_t = style::motion(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() && !selected,
        tokens,
    );
    let pressed = enabled && response.is_pointer_button_down_on();
    match style {
        SegmentStyle::Pill => {
            if selected_t > 0.0 {
                ui.painter()
                    .rect_filled(rect, rounding, style::fade(colors.overlay, selected_t));
                ui.painter().rect_stroke(
                    rect,
                    rounding,
                    Stroke::new(control.border_width, style::fade(colors.border, selected_t)),
                );
            } else if let Some(fill) = style::interactive_fill(tokens, hover_t, pressed, true) {
                ui.painter().rect_filled(rect, rounding, fill);
            }
        }
        SegmentStyle::TextTab => {
            if selected_t > 0.0 {
                let indicator_w = 24.0_f32.min((rect.width() - 16.0).max(12.0));
                let indicator = Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.bottom() - 1.5),
                    egui::vec2(indicator_w, 2.0),
                );
                ui.painter().rect_filled(
                    indicator,
                    Rounding::same(1.0),
                    style::fade(colors.accent, selected_t),
                );
            } else if let Some(fill) = style::interactive_fill(tokens, hover_t, pressed, true) {
                let hover_rect = rect.shrink2(egui::vec2(0.0, control.space_xs));
                ui.painter().rect_filled(hover_rect, rounding, fill);
            }
        }
    }
    style::focus_ring(ui, &response, rect, rounding, tokens);
    let family = if selected {
        FontFamily::Name(fonts::BOLD.into())
    } else {
        FontFamily::Proportional
    };
    let color = style::blend(colors.text_secondary, colors.text, selected_t.max(hover_t));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(typography.ui, family),
        color,
    );
    response
}

fn segmented_inner(
    ui: &mut Ui,
    tokens: &Tokens,
    labels: &[&str],
    selected: usize,
    margin: f32,
    height: f32,
    style: SegmentStyle,
) -> Option<usize> {
    let control = &tokens.control;
    let gap = control.space_xs;
    let width = ui.available_width() - 2.0 * margin;
    let mut clicked = None;
    let mut frame = egui::Frame::none();
    if style == SegmentStyle::Pill {
        frame = frame
            .fill(style::inset(tokens))
            .rounding(Rounding::same(control.radius_medium));
    }
    frame
        .inner_margin(egui::Margin::same(margin))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = gap;
            ui.horizontal(|ui| {
                let count = labels.len().max(1) as f32;
                let each = (width - gap * (count - 1.0)) / count;
                ui.set_width(width);
                for (index, label) in labels.iter().enumerate() {
                    if choice_button(ui, tokens, label, index == selected, each, height, style)
                        .clicked()
                    {
                        clicked = Some(index);
                    }
                }
            });
        });
    clicked
}

/// A segmented choice: equal-width options inside one rounded surface.
/// Returns the newly clicked index, if any.
pub(crate) fn segmented(
    ui: &mut Ui,
    tokens: &Tokens,
    labels: &[&str],
    selected: usize,
) -> Option<usize> {
    segmented_inner(
        ui,
        tokens,
        labels,
        selected,
        tokens.control.space_xs,
        tokens.control.button_height,
        SegmentStyle::Pill,
    )
}

/// Flat text tabs for the sidebar header (`Files` / `Outline`).
pub(crate) fn segmented_compact(
    ui: &mut Ui,
    tokens: &Tokens,
    labels: &[&str],
    selected: usize,
) -> Option<usize> {
    segmented_inner(
        ui,
        tokens,
        labels,
        selected,
        0.0,
        tokens.layout.tab_height,
        SegmentStyle::TextTab,
    )
}

/// A small keycap. Used for shortcut hints in the palette and shortcut sheet.
pub(crate) fn kbd(ui: &mut Ui, tokens: &Tokens, label: &str) {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::new(typography.caption, FontFamily::Monospace),
        style::color(colors.text_secondary),
    );
    let padding = egui::vec2(control.space_xs + 1.0, control.space_xs / 2.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + 2.0 * padding, Sense::hover());
    let rounding = Rounding::same(control.radius_xs);
    let painter = ui.painter();
    painter.rect_filled(rect, rounding, style::inset(tokens));
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(control.border_width, style::color(colors.border)),
    );
    painter.galley(
        rect.center() - galley.size() / 2.0,
        galley,
        style::color(colors.text_secondary),
    );
}

/// One saved version: age and size on the left, a quiet accent action on the
/// right. The row gets a soft wash on hover instead of a surrounding box.
pub(crate) fn version_row(
    ui: &mut Ui,
    tokens: &Tokens,
    age: &str,
    bytes: &str,
    restore: &str,
) -> bool {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(
            ui.available_width(),
            control.button_height + control.space_sm,
        ),
        Sense::hover(),
    );
    let hover_t = style::motion(ui.ctx(), response.id, response.hovered(), tokens);
    if let Some(fill) = style::interactive_fill(tokens, hover_t, false, true) {
        ui.painter()
            .rect_filled(rect, Rounding::same(control.radius_small), fill);
    }
    let inner = rect.shrink2(egui::vec2(control.space_md, 0.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.add(egui::Label::new(
        RichText::new(age)
            .font(FontId::proportional(typography.ui))
            .color(style::color(colors.text)),
    ));
    child.add_space(control.space_sm);
    child.add(egui::Label::new(
        RichText::new(bytes)
            .font(FontId::new(typography.caption, FontFamily::Monospace))
            .color(style::color(colors.text_tertiary)),
    ));
    let mut clicked = false;
    child.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let button = ui.add(
            egui::Button::new(
                RichText::new(restore)
                    .font(FontId::proportional(typography.ui))
                    .color(style::color(colors.accent_text)),
            )
            .frame(false),
        );
        style::focus_ring(
            ui,
            &button,
            button.rect,
            Rounding::same(control.radius_small),
            tokens,
        );
        focus_scope_register(ui.ctx(), button.id);
        clicked = button.clicked();
    });
    clicked
}

/// One line of text cut with an ellipsis at `max_width`; no wrapping, so the
/// row can paint it itself and still know exactly where it ends.
pub(crate) fn row_text(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob {
        wrap: TextWrapping {
            max_width: max_width.max(1.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        },
        ..Default::default()
    };
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    ui.painter().layout_job(job)
}

/// The shared selected / hovered treatment for sidebar rows: a rounded pill
/// with `accent_soft` when active and a subtle left brand bar.
pub(crate) fn row_surface(
    painter: &Painter,
    rect: Rect,
    active_t: f32,
    hover_t: f32,
    pressed: bool,
    tokens: &Tokens,
) {
    let control = &tokens.control;
    let pill = rect.shrink2(egui::vec2(control.space_sm, 1.0));
    let rounding = Rounding::same(control.radius_small);
    if active_t > 0.0 {
        let fill = if pressed {
            style::color(tokens.colors.accent_soft_hover)
        } else {
            style::fade(tokens.colors.accent_soft, active_t)
        };
        painter.rect_filled(pill, rounding, fill);
        let bar = Rect::from_min_max(
            egui::pos2(pill.left() + 3.0, pill.top() + 6.0),
            egui::pos2(pill.left() + 5.0, pill.bottom() - 6.0),
        );
        painter.rect_filled(
            bar,
            Rounding::same(1.0),
            style::fade(tokens.colors.accent, active_t),
        );
    } else if let Some(fill) = style::interactive_fill(tokens, hover_t, pressed, false) {
        painter.rect_filled(pill, rounding, fill);
    }
}

/// The width of the centered reading column that holds the document page.
pub(crate) fn page_width(area_width: f32, tokens: &Tokens) -> f32 {
    (area_width - 2.0 * tokens.control.space_lg)
        .max(1.0)
        .min(tokens.layout.content_max_width)
}

/// The centered reading column within `area`, full height and without gutters.
pub(crate) fn page_column(area: Rect, tokens: &Tokens) -> Rect {
    let width = page_width(area.width(), tokens);
    Rect::from_min_size(
        egui::pos2(area.center().x - width / 2.0, area.top()),
        egui::vec2(width, area.height()),
    )
}

/// Geometry shared by a tab's label probe, frame, and close button.
struct TabMetrics {
    left_pad: f32,
    close_width: f32,
    dot_extra: f32,
    max_text: f32,
}

impl TabMetrics {
    fn new(tokens: &Tokens, dirty: bool) -> Self {
        let (control, typography, layout) = (&tokens.control, &tokens.typography, &tokens.layout);
        let dot = if dirty {
            typography.caption / 2.0 + control.space_xs
        } else {
            0.0
        };
        let close_width = 24.0;
        let left_pad = control.space_md;
        let max_text = (layout.tab_max_width - left_pad - dot - close_width).max(control.space_lg);
        Self {
            left_pad,
            close_width,
            dot_extra: dot,
            max_text,
        }
    }

    fn tab_width(&self, text_width: f32) -> f32 {
        self.left_pad + text_width + self.dot_extra + self.close_width
    }

    fn close_rect(&self, text_width: f32, tab_rect: Rect) -> Rect {
        Rect::from_min_size(
            egui::pos2(
                tab_rect.left() + self.left_pad + text_width + self.dot_extra,
                tab_rect.top(),
            ),
            egui::vec2(self.close_width, tab_rect.height()),
        )
    }
}

struct TabPaintState {
    pressed: bool,
    hover_t: f32,
    active_t: f32,
}

fn paint_tab_background(painter: &Painter, tab_rect: Rect, state: TabPaintState, tokens: &Tokens) {
    let control = &tokens.control;
    let colors = &tokens.colors;
    let rounding = Rounding::same(control.radius_small);
    if state.active_t > 0.0 {
        let indicator_w = 24.0_f32.min((tab_rect.width() - 20.0).max(12.0));
        let indicator = Rect::from_center_size(
            egui::pos2(tab_rect.center().x, tab_rect.bottom() - 1.5),
            egui::vec2(indicator_w, 2.0),
        );
        painter.rect_filled(
            indicator,
            Rounding::same(1.0),
            style::fade(colors.accent, state.active_t),
        );
    } else if let Some(fill) = style::interactive_fill(tokens, state.hover_t, state.pressed, false)
    {
        let hover_rect = tab_rect.shrink2(egui::vec2(0.0, control.space_xs));
        painter.rect_filled(hover_rect, rounding, fill);
    }
}

fn paint_tab_close(
    ui: &Ui,
    close_rect: Rect,
    close_response: &Response,
    tab_hovered: bool,
    selected: bool,
    tab_focused: bool,
    tokens: &Tokens,
) {
    let colors = &tokens.colors;
    let painter = ui.painter();
    let close_hovered = close_response.hovered();
    let close_pressed = close_response.is_pointer_button_down_on();
    let close_t = style::motion(
        ui.ctx(),
        close_response.id.with("hover"),
        close_hovered,
        tokens,
    );
    if close_pressed || close_t > 0.0 {
        let hit = Rect::from_center_size(close_rect.center(), egui::vec2(20.0, 20.0));
        let fill = if close_pressed {
            style::color(colors.accent_soft_hover)
        } else {
            style::fade(colors.accent_soft, close_t)
        };
        painter.rect_filled(hit, Rounding::same(tokens.control.radius_xs), fill);
        let icon_color = style::blend(
            if tab_hovered {
                colors.text_secondary
            } else {
                colors.text_muted
            },
            colors.accent_text,
            if close_pressed { 1.0 } else { close_t },
        );
        icons::close(painter, close_rect.center(), icon_color);
    } else if tab_hovered || selected || tab_focused || close_response.has_focus() {
        let icon_color = style::color(
            if tab_hovered || tab_focused || close_response.has_focus() {
                colors.text_secondary
            } else {
                colors.text_muted
            },
        );
        icons::close(painter, close_rect.center(), icon_color);
    }
}

fn paint_tab_dirty_dot(painter: &Painter, text_end: f32, center_y: f32, tokens: &Tokens) {
    let radius = tokens.typography.caption / 4.0;
    painter.circle_filled(
        egui::pos2(text_end + tokens.control.space_xs + radius, center_y),
        radius,
        style::color(tokens.colors.accent),
    );
}

fn tab_font_family(selected: bool) -> FontFamily {
    if selected {
        FontFamily::Name(fonts::BOLD.into())
    } else {
        FontFamily::Proportional
    }
}

fn tab_text_state(
    ui: &Ui,
    response: &Response,
    selected: bool,
    tab_hovered: bool,
    tokens: &Tokens,
) -> (f32, f32, Color32) {
    let active_t = style::motion(ui.ctx(), response.id.with("active"), selected, tokens);
    let hover_t = style::motion(
        ui.ctx(),
        response.id.with("hover"),
        tab_hovered && !selected,
        tokens,
    );
    let text_color = style::blend(
        tokens.colors.text_secondary,
        tokens.colors.text,
        active_t.max(hover_t),
    );
    (active_t, hover_t, text_color)
}

fn describe_document_tab(
    response: &Response,
    close_response: &Response,
    label: &str,
    close_label: &str,
    selected: bool,
    enabled: bool,
    dirty_label: Option<&str>,
) {
    let tab_label_owned = if let Some(dirty_label) = dirty_label.filter(|label| !label.is_empty()) {
        format!("{label}, {dirty_label}")
    } else {
        label.to_owned()
    };
    let close_a11y = format!("{close_label}: {label}");
    response.widget_info(move || {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            enabled,
            selected,
            &tab_label_owned,
        )
    });
    close_response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &close_a11y)
    });
}

/// An open document tab on the continuous chrome surface, with a short brand
/// underline when active and a close button that strengthens on hover.
pub(crate) fn document_tab(
    ui: &mut Ui,
    label: &str,
    close_label: &str,
    selected: bool,
    dirty: bool,
    dirty_label: &str,
    tokens: &Tokens,
) -> Chip {
    let (control, typography) = (&tokens.control, &tokens.typography);
    let family = tab_font_family(selected);
    let metrics = TabMetrics::new(tokens, dirty);
    let probe = row_text(
        ui,
        label,
        FontId::new(typography.ui, family.clone()),
        Color32::PLACEHOLDER,
        metrics.max_text,
    );
    let text_width = probe.size().x;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(metrics.tab_width(text_width), tokens.layout.tab_height),
        Sense::click_and_drag(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    focus_scope_register(ui.ctx(), response.id);
    if !ui.is_rect_visible(rect) {
        return Chip {
            response,
            close: None,
        };
    }

    let tab_hovered = response.hovered();
    let (active_t, hover_t, text_color) =
        tab_text_state(ui, &response, selected, tab_hovered, tokens);
    let text = row_text(
        ui,
        label,
        FontId::new(typography.ui, family),
        text_color,
        metrics.max_text,
    );
    let tab_rect = rect.shrink2(egui::vec2(control.space_xs * 0.5, 0.0));
    let close_rect = metrics.close_rect(text_width, tab_rect);
    let close_response = ui.interact(close_rect, response.id.with("close"), Sense::click());
    let close_response = close_response.on_hover_cursor(egui::CursorIcon::PointingHand);
    focus_scope_register(ui.ctx(), close_response.id);
    let tab_focused = response.has_focus() || close_response.has_focus();
    let painter = ui.painter();
    paint_tab_background(
        painter,
        tab_rect,
        TabPaintState {
            pressed: response.is_pointer_button_down_on(),
            hover_t,
            active_t,
        },
        tokens,
    );
    let text_pos = egui::pos2(
        tab_rect.left() + metrics.left_pad,
        rect.center().y - text.size().y / 2.0,
    );
    let elided = text.elided;
    painter.galley(text_pos, text, text_color);
    if dirty {
        paint_tab_dirty_dot(painter, text_pos.x + text_width, rect.center().y, tokens);
    }
    let enabled = ui.is_enabled();
    describe_document_tab(
        &response,
        &close_response,
        label,
        close_label,
        selected,
        enabled,
        dirty.then_some(dirty_label),
    );
    style::focus_ring(
        ui,
        &response,
        tab_rect,
        Rounding::same(control.radius_small),
        tokens,
    );
    paint_tab_close(
        ui,
        close_rect,
        &close_response,
        tab_hovered,
        selected,
        tab_focused,
        tokens,
    );
    style::focus_ring(
        ui,
        &close_response,
        close_rect,
        Rounding::same(control.radius_small),
        tokens,
    );
    let response = if elided {
        response.on_hover_text(label.to_owned())
    } else {
        response
    };
    Chip {
        response,
        close: Some(close_response),
    }
}

/// A `hit_min` square hit area around a unified 1.5px vector icon.
pub(crate) fn icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: fn(&Painter, Pos2, Color32),
    label: &str,
) -> Response {
    let control = &tokens.control;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(control.hit_min, control.hit_min), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let enabled = ui.is_enabled();
    let label_owned = label.to_owned();
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &label_owned)
    });
    focus_scope_register(ui.ctx(), response.id);
    let hover_t = style::motion(ui.ctx(), response.id, response.hovered(), tokens);
    let pressed = response.is_pointer_button_down_on();
    if let Some(fill) = style::interactive_fill(tokens, hover_t, pressed, true) {
        ui.painter().rect_filled(rect, control.radius_small, fill);
    }
    let color = style::blend(
        tokens.colors.text_secondary,
        tokens.colors.text,
        if pressed { 1.0 } else { hover_t },
    );
    icon(ui.painter(), rect.center(), color);
    style::focus_ring(
        ui,
        &response,
        rect,
        Rounding::same(control.radius_small),
        tokens,
    );
    response
}

/// The window controls of a frameless window. They sit at the end of the
/// menu bar, so the window keeps the row the system title bar used to take.
pub(crate) fn window_buttons(
    ui: &mut Ui,
    tokens: &Tokens,
    maximized: bool,
    s: &crate::i18n::Strings,
) {
    let colors = &tokens.colors;
    let width = tokens.layout.window_button_width;
    let height = ui.available_height();
    let enabled = ui.is_enabled();
    // The marks carry the ink of the interface's own letters.
    let ink = style::color(colors.text);

    // The row runs right to left, so the close button is allocated first.
    let (rect, close) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let close_label = s.window_close.to_owned();
    close.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &close_label)
    });
    focus_scope_register(ui.ctx(), close.id);
    let over_close = style::motion(ui.ctx(), close.id.with("hover"), close.hovered(), tokens);
    let close_pressed = close.is_pointer_button_down_on();
    if close_pressed {
        ui.painter().rect_filled(
            rect,
            Rounding::ZERO,
            style::color(colors.error.mix(Rgba8::hex(0x000000), 0.18)),
        );
    } else if over_close > 0.0 {
        ui.painter()
            .rect_filled(rect, Rounding::ZERO, style::fade(colors.error, over_close));
    }
    icons::close_window(
        ui.painter(),
        rect.center(),
        style::blend(
            colors.text,
            colors.on_accent,
            if close_pressed { 1.0 } else { over_close },
        ),
    );
    style::focus_ring(ui, &close, rect, Rounding::ZERO, tokens);
    if close.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }

    let (rect, toggle) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let toggle_label = if maximized {
        s.window_restore
    } else {
        s.window_maximize
    }
    .to_owned();
    toggle.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &toggle_label)
    });
    focus_scope_register(ui.ctx(), toggle.id);
    let over_toggle = style::motion(ui.ctx(), toggle.id.with("hover"), toggle.hovered(), tokens);
    let toggle_pressed = toggle.is_pointer_button_down_on();
    if let Some(fill) = style::interactive_fill(tokens, over_toggle, toggle_pressed, false) {
        ui.painter().rect_filled(rect, Rounding::ZERO, fill);
    }
    let surface = if toggle_pressed {
        style::press_fill(tokens, false)
    } else {
        colors.surface.mix(
            style::hover_fill(tokens, false),
            over_toggle.clamp(0.0, 1.0),
        )
    };
    if maximized {
        icons::restore(ui.painter(), rect.center(), ink, style::color(surface));
    } else {
        icons::maximize(ui.painter(), rect.center(), ink);
    }
    style::focus_ring(ui, &toggle, rect, Rounding::ZERO, tokens);
    if toggle.clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    let (rect, minimize) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let minimize_label = s.window_minimize.to_owned();
    minimize.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &minimize_label)
    });
    focus_scope_register(ui.ctx(), minimize.id);
    let over_minimize = style::motion(
        ui.ctx(),
        minimize.id.with("hover"),
        minimize.hovered(),
        tokens,
    );
    if let Some(fill) = style::interactive_fill(
        tokens,
        over_minimize,
        minimize.is_pointer_button_down_on(),
        false,
    ) {
        ui.painter().rect_filled(rect, Rounding::ZERO, fill);
    }
    icons::minimize(ui.painter(), rect.center(), ink);
    style::focus_ring(ui, &minimize, rect, Rounding::ZERO, tokens);
    if minimize.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

/// One file-tree row: a disclosure chevron + folder icon, or a file icon.
pub(crate) fn tree_row(
    ui: &mut Ui,
    entry: &TreeEntry,
    selected: bool,
    tokens: &Tokens,
) -> Response {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), control.button_height_small),
        Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    focus_scope_register(ui.ctx(), response.id);
    let expanded = entry.expanded;
    let is_dir = entry.dir;
    let level = entry.depth + 1;
    ui.ctx().accesskit_node_builder(response.id, move |node| {
        if is_dir {
            node.set_expanded(expanded);
        }
        node.set_level(level);
    });
    let name = entry
        .path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let enabled = ui.is_enabled();
    let name_owned = name.clone().into_owned();
    response.widget_info(move || {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            enabled,
            selected,
            &name_owned,
        )
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    let hover_t = style::motion(
        ui.ctx(),
        response.id.with("hover"),
        hovered && !selected,
        tokens,
    );
    let active_t = style::motion(ui.ctx(), response.id.with("active"), selected, tokens);
    let painter = ui.painter();
    row_surface(
        painter,
        rect,
        active_t,
        hover_t,
        response.is_pointer_button_down_on(),
        tokens,
    );
    let base_x =
        rect.left() + control.space_lg + control.space_xs + entry.depth as f32 * control.space_md;
    let ink = colors
        .text_secondary
        .mix(colors.text, hover_t)
        .mix(colors.accent_text, active_t);
    let text_left = tree_row_leading(
        painter,
        entry,
        egui::pos2(base_x, rect.center().y),
        selected,
        hover_t,
        ink,
        tokens,
    );
    let text_color = style::color(ink);
    let family = if selected {
        FontFamily::Name(fonts::BOLD.into())
    } else {
        FontFamily::Proportional
    };
    let galley = row_text(
        ui,
        &name,
        FontId::new(typography.ui, family),
        text_color,
        rect.right() - control.space_lg - text_left,
    );
    let elided = galley.elided;
    painter.galley(
        egui::pos2(text_left, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    style::focus_ring(
        ui,
        &response,
        rect,
        Rounding::same(control.radius_small),
        tokens,
    );
    if elided {
        response.on_hover_text(name.into_owned())
    } else {
        response
    }
}

fn tree_row_leading(
    painter: &Painter,
    entry: &TreeEntry,
    anchor: Pos2,
    selected: bool,
    hover_t: f32,
    ink: Rgba8,
    tokens: &Tokens,
) -> f32 {
    let (control, colors) = (&tokens.control, &tokens.colors);
    let icon_color = style::color(ink);
    if entry.dir {
        let chevron_color = style::color(colors.text_muted.mix(colors.text_secondary, hover_t));
        icons::chevron_disclosure(painter, anchor, entry.expanded, chevron_color);
        let folder_pos = egui::pos2(anchor.x + control.space_md, anchor.y);
        icons::folder(painter, folder_pos, entry.expanded, icon_color);
        folder_pos.x + control.space_md
    } else {
        let markdown = entry
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(extension.to_ascii_lowercase().as_str(), "md" | "markdown")
            });
        let accent = style::color(if selected {
            colors.accent_text
        } else {
            colors.accent
        });
        let file_pos = egui::pos2(anchor.x + control.space_md, anchor.y);
        icons::file(painter, file_pos, icon_color, markdown.then_some(accent));
        file_pos.x + control.space_md
    }
}

/// One outline row: just the heading, stepped in by its level. Weight and ink
/// carry the hierarchy; selection gets a rounded brand wash and left bar.
pub(crate) fn outline_row(
    ui: &mut Ui,
    heading: &Heading,
    tokens: &Tokens,
    active: bool,
) -> Response {
    let (control, colors, typography) = (&tokens.control, &tokens.colors, &tokens.typography);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), control.button_height_small),
        Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    focus_scope_register(ui.ctx(), response.id);
    let level = heading.level.max(1);
    ui.ctx().accesskit_node_builder(response.id, move |node| {
        node.set_level(usize::from(level));
    });
    let enabled = ui.is_enabled();
    let title_owned = heading.title.clone();
    response.widget_info(move || {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            enabled,
            active,
            &title_owned,
        )
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    let hover_t = style::motion(
        ui.ctx(),
        response.id.with("hover"),
        hovered && !active,
        tokens,
    );
    let active_t = style::motion(ui.ctx(), response.id.with("active"), active, tokens);
    let painter = ui.painter();
    row_surface(
        painter,
        rect,
        active_t,
        hover_t,
        response.is_pointer_button_down_on(),
        tokens,
    );
    // Each level steps further in, so the shape of the document reads.
    let indent = control.space_lg
        + control.space_xs
        + usize::from(level.saturating_sub(1)) as f32 * control.space_md;
    let text_left = rect.left() + indent;
    let bold = active || level == 1;
    let family = if bold {
        FontFamily::Name(fonts::BOLD.into())
    } else {
        FontFamily::Proportional
    };
    let (size, base) = if active {
        (typography.ui, colors.accent_text)
    } else if level == 1 {
        (typography.ui, colors.text)
    } else if level == 2 {
        (typography.ui, colors.text_secondary)
    } else {
        (typography.caption, colors.text_tertiary)
    };
    let color = style::color(
        base.mix(colors.text, hover_t)
            .mix(colors.accent_text, active_t),
    );
    let galley = row_text(
        ui,
        heading.title.as_str(),
        FontId::new(size, family),
        color,
        rect.right() - control.space_lg - text_left,
    );
    let elided = galley.elided;
    painter.galley(
        egui::pos2(text_left, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    style::focus_ring(
        ui,
        &response,
        rect,
        Rounding::same(control.radius_small),
        tokens,
    );
    if elided {
        response.on_hover_text(heading.title.clone())
    } else {
        response
    }
}
