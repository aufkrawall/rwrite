//! Controls that look like those of Windows 11.

use egui::{
    Align2, Color32, FontFamily, FontId, Id, Key, Margin, Painter, Rect, Response, Sense, Stroke,
    StrokeKind, TextEdit, Ui, pos2, vec2,
};

use super::{
    icons::{self, Icon},
    theme::{CONTROL, FONT, FONT_SMALL, ICON, RADIUS, Theme},
};

pub fn body() -> FontId {
    FontId::new(FONT, FontFamily::Proportional)
}

pub fn small() -> FontId {
    FontId::new(FONT_SMALL, FontFamily::Proportional)
}

/// The frame that Windows draws around the control with the keyboard focus. The mouse does not
/// show it.
pub fn focus_ring(ui: &Ui, response: &Response, theme: &Theme) {
    if response.has_focus()
        && ui.memory(|memory| memory.data.get_temp(Id::unique("keyboard")) == Some(true))
    {
        let painter = ui.ctx().layer_painter(ui.layer_id());
        let rect = response.rect.expand(2.0);
        painter.rect_stroke(
            rect,
            RADIUS + 2.0,
            Stroke::new(2.0, theme.text),
            StrokeKind::Inside,
        );
    }
}

/// Call once per frame. Remembers whether the keyboard or the mouse was used last.
pub fn watch_keyboard(ui: &Ui) {
    let (keyboard, mouse) =
        ui.input(|input| (input.key_pressed(Key::Tab), input.pointer.any_pressed()));
    if keyboard || mouse {
        ui.memory_mut(|memory| memory.data.insert_temp(Id::unique("keyboard"), keyboard));
    }
}

/// Puts something at a place without moving what comes next.
pub fn at<R>(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let builder = egui::UiBuilder::new().id_salt(id).max_rect(rect);
    add(&mut ui.new_child(builder))
}

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        .size()
        .x
}

/// The rectangle with its edges between pixels, so that all of its sides look the same.
fn on_pixels(painter: &Painter, rect: Rect) -> Rect {
    let scale = painter.pixels_per_point();
    let snap = |pos: egui::Pos2| pos2((pos.x * scale).round(), (pos.y * scale).round()) / scale;
    Rect::from_min_max(snap(rect.min), snap(rect.max))
}

/// The width of a thin line: whole pixels.
pub fn thin(painter: &Painter) -> f32 {
    let scale = painter.pixels_per_point();
    scale.floor().max(1.0) / scale
}

/// A rounded area with an even line along its inner edge.
pub fn outlined(painter: &Painter, rect: Rect, radius: f32, fill: Color32, line: Color32) {
    painter.rect(
        on_pixels(painter, rect),
        radius,
        fill,
        Stroke::new(thin(painter), line),
        StrokeKind::Inside,
    );
}

/// The surface of buttons, drop-down lists and so on.
fn control_surface(
    painter: &Painter,
    rect: Rect,
    theme: &Theme,
    response: &Response,
    enabled: bool,
) {
    let fill = if !enabled || response.is_pointer_button_down_on() {
        theme.control_pressed
    } else if response.hovered() {
        theme.control_hover
    } else {
        theme.control
    };
    outlined(painter, rect, RADIUS, fill, theme.stroke);
}

pub fn button(ui: &mut Ui, theme: &Theme, text: &str) -> Response {
    button_with(ui, theme, text, false, true, 0.0)
}

pub fn button_with(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    accent: bool,
    enabled: bool,
    min_width: f32,
) -> Response {
    let width = (text_width(ui, text, body()) + 24.0).max(min_width);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL), sense);
    let color = if !enabled {
        theme.text_disabled
    } else if accent {
        theme.on_accent
    } else {
        theme.text
    };
    if accent && enabled {
        let fill = if response.is_pointer_button_down_on() {
            theme.accent_hover.gamma_multiply(0.85)
        } else if response.hovered() {
            theme.accent_hover
        } else {
            theme.accent
        };
        ui.painter().rect_filled(rect, RADIUS, fill);
    } else {
        control_surface(ui.painter(), rect, theme, &response, enabled);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, body(), color);
    focus_ring(ui, &response, theme);
    response
}

/// A flat button with a symbol. `on` is for buttons that stay pressed.
pub fn paint_icon_button(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    response: &Response,
    icon: Icon,
    on: bool,
    enabled: bool,
) {
    paint_icon_button_sized(ui, theme, rect, response, icon, ICON, on, enabled);
}

#[expect(clippy::too_many_arguments, reason = "all of them are about the look")]
pub fn paint_icon_button_sized(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    response: &Response,
    icon: Icon,
    size: f32,
    on: bool,
    enabled: bool,
) {
    let painter = ui.painter();
    if enabled && response.is_pointer_button_down_on() {
        painter.rect_filled(rect, RADIUS, theme.pressed);
    } else if enabled && response.hovered() {
        painter.rect_filled(rect, RADIUS, theme.hover);
    }
    if on {
        outlined(painter, rect, RADIUS, theme.control, theme.stroke);
        let line = Rect::from_center_size(pos2(rect.center().x, rect.max.y - 2.0), vec2(12.0, 2.0));
        painter.rect_filled(line, 1.0, theme.accent);
    }
    let color = if enabled {
        theme.text
    } else {
        theme.text_disabled
    };
    icons::paint(painter, rect, icon, size, color);
    focus_ring(ui, response, theme);
}

pub fn switch(ui: &mut Ui, theme: &Theme, on: &mut bool) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let part = ui.ctx().animate_bool_responsive(response.id, *on);
    let painter = ui.painter();
    if *on {
        painter.rect_filled(rect, 10.0, theme.accent);
    } else {
        outlined(painter, rect, 10.0, theme.hover, theme.text_secondary);
    }
    let radius = if response.hovered() { 7.0 } else { 6.0 };
    let x = rect.min.x + 10.0 + 20.0 * part;
    let color = if *on {
        theme.on_accent
    } else {
        theme.text_secondary
    };
    painter.circle_filled(pos2(x, rect.center().y), radius, color);
    focus_ring(ui, &response, theme);
    response
}

pub fn checkbox(ui: &mut Ui, theme: &Theme, on: &mut bool, text: &str) -> Response {
    let width = ui.available_width();
    let galley = ui
        .painter()
        .layout(text.to_owned(), body(), theme.text, width - 30.0);
    let height = galley.size().y.max(20.0) + 8.0;
    let size = vec2(galley.size().x + 30.0, height);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let top = rect.min.y + 4.0;
    let mark = Rect::from_min_size(pos2(rect.min.x, top), vec2(20.0, 20.0));
    let painter = ui.painter();
    if *on {
        painter.rect_filled(mark, RADIUS, theme.accent);
        icons::paint(painter, mark, Icon::Check, 12.0, theme.on_accent);
    } else {
        let fill = if response.hovered() {
            theme.hover
        } else {
            theme.control
        };
        outlined(painter, mark, RADIUS, fill, theme.text_secondary);
    }
    painter.galley(
        pos2(rect.min.x + 30.0, rect.min.y + 4.0),
        galley,
        theme.text,
    );
    focus_ring(ui, &response, theme);
    response
}

pub fn radio(ui: &mut Ui, theme: &Theme, on: bool, text: &str, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let center = pos2(rect.min.x + 10.0, rect.min.y + 12.0);
    let painter = ui.painter();
    if on {
        painter.circle_filled(center, 10.0, theme.accent);
        painter.circle_filled(
            center,
            if response.hovered() { 6.0 } else { 5.0 },
            theme.on_accent,
        );
    } else {
        painter.circle_stroke(center, 9.5, Stroke::new(1.0, theme.text_secondary));
    }
    let left = rect.min.x + 30.0;
    painter.text(
        pos2(left, rect.min.y + 2.0),
        Align2::LEFT_TOP,
        text,
        body(),
        theme.text,
    );
    painter.text(
        pos2(left, rect.min.y + 21.0),
        Align2::LEFT_TOP,
        hint,
        small(),
        theme.text_secondary,
    );
    focus_ring(ui, &response, theme);
    response
}

/// The closed state of a drop-down list. The caller opens the menu.
pub fn dropdown(ui: &mut Ui, theme: &Theme, text: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL), Sense::click());
    control_surface(ui.painter(), rect, theme, &response, true);
    let clip = rect.shrink2(vec2(11.0, 0.0)).with_max_x(rect.max.x - 30.0);
    ui.painter().with_clip_rect(clip).text(
        pos2(rect.min.x + 11.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        body(),
        theme.text,
    );
    let arrow = Rect::from_center_size(pos2(rect.max.x - 17.0, rect.center().y), vec2(12.0, 12.0));
    icons::paint(
        ui.painter(),
        arrow,
        Icon::ChevronDown,
        11.0,
        theme.text_secondary,
    );
    focus_ring(ui, &response, theme);
    response
}

/// A text field with the accent line that Windows 11 shows while typing.
pub fn text_field(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL), Sense::hover());
    let has_focus = ui.memory(|memory| memory.has_focus(id));
    let painter = ui.painter();
    let fill = if has_focus {
        if theme.dark {
            theme.content.gamma_multiply(0.9)
        } else {
            theme.dialog
        }
    } else {
        theme.control
    };
    outlined(painter, rect, RADIUS, fill, theme.stroke_strong);
    if has_focus {
        // The lower end of the same shape in another color, so that it follows the corners.
        let rect = on_pixels(painter, rect);
        let end = rect.with_min_y(rect.max.y - 2.0 * thin(painter));
        painter
            .with_clip_rect(end.intersect(painter.clip_rect()))
            .rect_filled(rect, RADIUS, theme.accent);
    }
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(Margin::ZERO)
        .hint_text(egui::RichText::new(hint).color(theme.text_disabled))
        .font(body())
        .desired_width(width - 20.0);
    let inner = Rect::from_center_size(rect.center(), vec2(width - 20.0, 19.0));
    ui.place(inner, edit)
}

/// A number with buttons for less and more.
pub fn number(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
) -> bool {
    let old = *value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if small_button(ui, theme, "–").clicked() {
            *value -= step;
        }
        let id = ui.next_auto_id().with("number");
        let text = if step < 1.0 {
            format!("{value:.1}")
        } else {
            format!("{value:.0}")
        };
        let mut edited = ui
            .data(|data| data.get_temp::<String>(id))
            .unwrap_or_else(|| text.clone());
        let response = text_field(ui, theme, id, &mut edited, "", 64.0);
        if response.has_focus() {
            ui.data_mut(|data| data.insert_temp(id, edited.clone()));
        } else if response.lost_focus() {
            if let Ok(number) = edited.trim().replace(',', ".").parse::<f32>() {
                *value = number;
            }
            ui.data_mut(|data| data.remove::<String>(id));
        }
        if small_button(ui, theme, "+").clicked() {
            *value += step;
        }
    });
    if *value != old {
        *value = value.clamp(*range.start(), *range.end());
    }
    *value != old
}

fn small_button(ui: &mut Ui, theme: &Theme, text: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(CONTROL, CONTROL), Sense::click());
    control_surface(ui.painter(), rect, theme, &response, true);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        body(),
        theme.text,
    );
    focus_ring(ui, &response, theme);
    response
}

pub fn link(ui: &mut Ui, theme: &Theme, text: &str) -> Response {
    let width = text_width(ui, text, body());
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    let color = if response.hovered() {
        theme.accent_hover
    } else {
        theme.info
    };
    ui.painter()
        .text(rect.left_center(), Align2::LEFT_CENTER, text, body(), color);
    if response.hovered() {
        ui.painter()
            .hline(rect.x_range(), rect.max.y - 3.0, Stroke::new(1.0, color));
    }
    focus_ring(ui, &response, theme);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
