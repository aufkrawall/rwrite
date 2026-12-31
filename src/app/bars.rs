//! Menu bar, toolbar, tabs, title bar and status bar.

use egui::{
    Align2, CornerRadius, Id, PointerButton, Rangef, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};

use super::{
    App,
    menus::{MenuKind, OpenMenu, action_icon},
};
use crate::{
    actions::Action,
    i18n::{self, fill, text},
    platform::{Command, TitleBarAreas},
    text::encoding::Encoding,
    ui::{
        icons::{self, Icon},
        menu,
        theme::{RADIUS, RADIUS_LARGE, ToolbarSize},
        widgets::{self, body, small, text_width},
    },
};

const CAPTION_BUTTON: f32 = 46.0;
const TAB_MIN: f32 = 110.0;
const TAB_MAX: f32 = 240.0;

impl App {
    /// The name of an action with its keys.
    fn tip(&self, action: Action) -> String {
        let name = i18n::plain(i18n::action(action));
        match self.settings.shortcuts.of(action).first() {
            Some(keys) => format!("{name} ({})", i18n::shortcut(*keys)),
            None => name,
        }
    }

    pub(super) fn menu_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let names = self.bar_names();
        let underline = self.bar_entry.is_some()
            || self
                .menu
                .as_ref()
                .is_some_and(|menu| menu.path.keyboard && matches!(menu.kind, MenuKind::Bar(_)));
        let open = match &self.menu {
            Some(OpenMenu {
                kind: MenuKind::Bar(index),
                ..
            }) => Some(*index),
            _ => None,
        };
        let (pointer, pressed) = ui.input(|input| {
            let pressed = input.pointer.button_pressed(PointerButton::Primary);
            (input.pointer.hover_pos(), pressed)
        });
        let was_open = self.closed_bar_menu.take();
        let mut x = rect.min.x + 4.0;
        let mut anchors = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let width = text_width(ui, &name.replace('&', ""), body()) + 20.0;
            let place = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(width, 26.0));
            let place = place.translate(vec2(0.0, (rect.height() - 32.0) / 2.0));
            x += width;
            // A menu lies over everything, so this looks at the mouse itself.
            let hovered = pointer.is_some_and(|pos| place.contains(pos)) && self.dialog.is_none();
            let is_open = open == Some(index);
            if is_open || hovered || self.bar_entry == Some(index) {
                let color = if is_open {
                    self.theme.pressed
                } else {
                    self.theme.hover
                };
                ui.painter().rect_filled(place, RADIUS, color);
            }
            if self.bar_entry == Some(index) && self.theme.high_contrast {
                let stroke = Stroke::new(1.0, self.theme.text);
                ui.painter()
                    .rect_stroke(place, RADIUS, stroke, egui::StrokeKind::Inside);
            }
            let pos = pos2(place.min.x + 10.0, place.center().y);
            menu::paint_text(ui.painter(), pos, name, self.theme.text, underline);
            anchors.push(place);
            if hovered && pressed && was_open != Some(index) {
                self.open_bar_menu(index, false);
            }
        }
        self.bar_anchors = anchors;
        let id = ui.scope_id().with("menu bar");
        self.bar_background(ui, rect.with_min_x(x), id);

        let size = vec2(32.0, 28.0);
        let mut right = rect.max.x - 6.0;
        for (action, icon) in [
            (Action::Settings, Icon::Settings),
            (Action::Find, Icon::Find),
        ] {
            let place =
                Rect::from_min_size(pos2(right - size.x, rect.center().y - size.y / 2.0), size);
            // The toolbar has it, too.
            if action == Action::Find && self.settings.toolbar && !self.settings.compact {
                continue;
            }
            right -= size.x + 2.0;
            let is_on = action == Action::Settings && self.page.is_some();
            let response = ui.interact(place, id.with(action), Sense::click());
            widgets::paint_icon_button(ui, &self.theme, place, &response, icon, is_on, true);
            if response.clicked() {
                self.run(ui, action);
            }
            response.on_hover_text(self.tip(action));
        }
    }

    /// The free space of a bar moves the window. What is added later lies above it.
    fn bar_background(&mut self, ui: &Ui, rect: Rect, id: Id) -> Response {
        let response = ui.interact(rect, id, Sense::click());
        let pressed = ui.input(|input| input.pointer.button_pressed(PointerButton::Primary));
        if pressed
            && response.is_pointer_button_down_on()
            && !self.full_screen
            && self.menu.is_none()
            && self.dialog.is_none()
        {
            self.commands.push(Command::DragWindow);
        }
        response
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui, rect: Rect) {
        let id = ui.scope_id().with("toolbar");
        let background = self.bar_background(ui, rect, id);
        let sizes = ToolbarSize::new(self.settings.toolbar_size);
        let y = rect.min.y + 2.0;
        let mut x = rect.min.x + 6.0;
        let mut clicked = None;
        for (index, button) in self.settings.toolbar_buttons.iter().enumerate() {
            let Some(action) = *button else {
                let line = Stroke::new(1.0, self.theme.divider);
                let margin = sizes.button.y * 0.22;
                let range = y + margin..=y + sizes.button.y - margin;
                let middle = (sizes.gap / 2.0).floor();
                ui.painter().vline(x + middle, range, line);
                x += sizes.gap;
                continue;
            };
            let place = Rect::from_min_size(pos2(x, y), sizes.button);
            if rect.max.x < place.max.x {
                break;
            }
            x += sizes.button.x + 2.0;
            let icon = action_icon(action).unwrap_or(Icon::Text);
            let enabled = self.is_enabled(action) && self.page.is_none();
            let response = ui.interact(place, id.with(index), Sense::click());
            let is_on = self.is_on(action);
            let size = sizes.icon;
            widgets::paint_icon_button_sized(
                ui,
                &self.theme,
                place,
                &response,
                icon,
                size,
                is_on,
                enabled,
            );
            if response.clicked() && enabled {
                clicked = Some(action);
            }
            if response.secondary_clicked() {
                self.open_toolbar_menu = response.interact_pointer_pos();
            }
            response.on_hover_text(self.tip(action));
        }
        if background.secondary_clicked() {
            self.open_toolbar_menu = background.interact_pointer_pos();
        }
        if let Some(pos) = self.open_toolbar_menu.take() {
            let anchor = Rect::from_min_size(pos, egui::Vec2::ZERO);
            let entries = self.toolbar_menu();
            self.menu = Some(OpenMenu::new(MenuKind::Toolbar, anchor, entries, false));
        }
        if let Some(action) = clicked {
            self.run(ui, action);
        }
    }

    pub(super) fn tab_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let id = ui.scope_id().with("tab bar");
        let free = self.bar_background(ui, rect, id);
        self.reopen_with_middle_click(ui, &free);
        let _ = self.tabs_ui(ui, rect.with_min_x(rect.min.x + 6.0));
    }

    fn reopen_with_middle_click(&mut self, ui: &Ui, free: &Response) {
        if free.middle_clicked() && self.is_enabled(Action::ReopenTab) {
            self.page = None;
            self.run(ui, Action::ReopenTab);
        }
    }

    /// Returns where the tabs end.
    fn tabs_ui(&mut self, ui: &mut Ui, rect: Rect) -> f32 {
        const PLUS: f32 = 36.0;
        let id = ui.scope_id().with("tabs");
        let names = self.tab_names();
        let natural: Vec<f32> = names
            .iter()
            .map(|name| (text_width(ui, name, body()) + 58.0).clamp(TAB_MIN, TAB_MAX))
            .collect();
        let space = (rect.width() - PLUS - 4.0).max(TAB_MIN);
        let sum: f32 = natural.iter().sum();
        let factor = (space / sum).min(1.0);
        let widths: Vec<f32> = natural
            .iter()
            .map(|width| (width * factor).max(TAB_MIN.min(*width)))
            .collect();
        let sum: f32 = widths.iter().sum();
        let area = rect.with_max_x((rect.min.x + sum).min(rect.min.x + space));

        // More tabs than fit are scrolled with the wheel.
        let hidden = (sum - area.width()).max(0.0);
        if 0.0 < hidden && ui.rect_contains_pointer(area) {
            let wheel = ui.input(|input| input.smooth_scroll_delta());
            self.tab_scroll -= wheel.x + wheel.y;
        }
        if std::mem::take(&mut self.show_active_tab) {
            let start: f32 = widths[..self.active].iter().sum();
            let end = start + widths[self.active];
            self.tab_scroll = self.tab_scroll.min(start).max(end - area.width());
        }
        self.tab_scroll = self.tab_scroll.clamp(0.0, hidden);

        let painter = ui.painter_at(area);
        let mut x = rect.min.x - self.tab_scroll;
        let mut close = None;
        let mut activate = None;
        let mut target = None;
        let mut selected = Rangef::NOTHING;
        for index in 0..self.tabs.len() {
            let tab = &self.tabs[index];
            let place = Rect::from_min_size(
                pos2(x, rect.min.y + 4.0),
                vec2(widths[index], rect.height() - 4.0),
            );
            x += widths[index];
            let visible = place.intersect(area);
            if visible.width() <= 0.0 {
                continue;
            }
            let tab_id = id.with(tab.id);
            let response = ui.interact(visible, tab_id, Sense::click_and_drag());
            let is_active = index == self.active && self.page.is_none();
            let is_modified = tab.is_modified();
            let cross = Rect::from_center_size(
                pos2(place.max.x - 18.0, place.center().y),
                vec2(24.0, 24.0),
            );
            let cross_response =
                ui.interact(cross.intersect(area), tab_id.with("x"), Sense::click());
            let hovered = response.hovered() || cross_response.hovered();
            let round = CornerRadius {
                nw: RADIUS_LARGE as u8,
                ne: RADIUS_LARGE as u8,
                ..CornerRadius::ZERO
            };
            if is_active {
                let pixel = 1.0 / ui.pixels_per_point();
                painter.rect_filled(place, round, self.theme.tab_line);
                let mut inner = place.shrink2(vec2(pixel, 0.0));
                inner.min.y += pixel;
                painter.rect_filled(inner, round, self.theme.content);
                selected = visible.x_range();
                let ends = place.shrink2(vec2(RADIUS_LARGE + 2.0, 0.0));
                let line = ends.with_max_y(place.min.y + 2.0);
                painter.rect_filled(line, 1.0, self.theme.accent);
            } else {
                // A small gap keeps the tabs apart.
                let inner = place.shrink2(vec2(1.0, 0.0));
                painter.rect_filled(inner, round, self.theme.tab);
                if hovered {
                    painter.rect_filled(inner, round, self.theme.hover);
                }
                if self.theme.high_contrast {
                    let line = Stroke::new(1.0, self.theme.divider);
                    painter.rect_stroke(inner, round, line, StrokeKind::Inside);
                }
            }
            let color = if is_active {
                self.theme.text
            } else {
                self.theme.text_secondary
            };
            let clip = place
                .shrink2(vec2(12.0, 0.0))
                .with_max_x(cross.min.x - 2.0)
                .intersect(area);
            paint_faded(
                ui,
                clip,
                &names[index],
                pos2(place.min.x + 12.0, place.center().y),
                color,
            );
            if cross_response.hovered() {
                painter.rect_filled(cross, RADIUS, self.theme.hover);
            }
            if is_modified && !hovered {
                painter.circle_filled(cross.center(), 3.5, color);
            } else if is_active || hovered {
                icons::paint(&painter, cross, Icon::Close, 11.0, color);
            }

            if cross_response.clicked() || response.middle_clicked() {
                close = Some(tab.id);
            } else if response.is_pointer_button_down_on()
                && ui.input(|input| input.pointer.primary_pressed())
            {
                activate = Some(index);
            }
            if response.secondary_clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                activate = Some(index);
                self.open_tab_menu = Some(pos);
            }
            if response.dragged_by(PointerButton::Primary) {
                self.dragged_tab = Some(tab.id);
            }
            if let Some(pos) = ui.input(|input| input.pointer.hover_pos())
                && place.x_range().contains(pos.x)
            {
                target = Some((index, place, pos.x));
            }
            if let Some(path) = &tab.path {
                response.on_hover_text(path.display().to_string());
            }
        }
        // Below everything but the selected tab, which is open to the text.
        let pixel = 1.0 / ui.pixels_per_point();
        let whole = ui.max_rect().x_range();
        let line = Stroke::new(pixel, self.theme.tab_line);
        let y = rect.max.y - pixel / 2.0;
        if selected.span() <= 0.0 {
            ui.painter().hline(whole, y, line);
        } else {
            ui.painter().hline(whole.min..=selected.min, y, line);
            ui.painter().hline(selected.max..=whole.max, y, line);
        }
        self.drag_tab(ui, target);
        if let Some(index) = activate {
            self.page = None;
            self.activate(index);
        }
        if let Some(pos) = self.open_tab_menu.take() {
            let entries = self.tab_menu();
            let anchor = Rect::from_min_size(pos, egui::Vec2::ZERO);
            self.menu = Some(OpenMenu::new(MenuKind::Tab, anchor, entries, false));
        }
        if let Some(tab) = close {
            self.close_tabs(vec![tab], false);
        }

        let plus = Rect::from_center_size(
            pos2(area.max.x + 4.0 + 15.0, rect.center().y + 2.0),
            vec2(30.0, 28.0),
        );
        let response = ui.interact(plus, id.with("+"), Sense::click());
        widgets::paint_icon_button(ui, &self.theme, plus, &response, Icon::Plus, false, true);
        if response.clicked() {
            self.page = None;
            self.run(ui, Action::New);
        }
        response.on_hover_text(self.tip(Action::New));
        plus.max.x
    }

    fn drag_tab(&mut self, ui: &Ui, target: Option<(usize, Rect, f32)>) {
        let Some(dragged) = self.dragged_tab else {
            return;
        };
        if !ui.input(|input| input.pointer.primary_down()) {
            self.dragged_tab = None;
            return;
        }
        let from = self.tabs.iter().position(|tab| tab.id == dragged);
        if let (Some(from), Some((to, place, x))) = (from, target)
            && from != to
        {
            // Only when the mouse is beyond the middle, so that tabs of different widths do not
            // jump back and forth.
            let is_beyond = if from < to {
                place.center().x < x
            } else {
                x < place.center().x
            };
            if is_beyond {
                let tab = self.tabs.remove(from);
                self.tabs.insert(to, tab);
                self.active = to;
                ui.ctx().request_repaint();
            }
        }
    }

    /// Files with the same name also show their folder.
    fn tab_names(&self) -> Vec<String> {
        let names: Vec<String> = self.tabs.iter().map(super::Tab::name).collect();
        self.tabs
            .iter()
            .zip(&names)
            .map(|(tab, name)| {
                let is_unique = names.iter().filter(|other| *other == name).count() == 1;
                let folder = tab
                    .path
                    .as_ref()
                    .and_then(|path| path.parent()?.file_name());
                match folder {
                    Some(folder) if !is_unique => {
                        format!("{name} – {}", folder.to_string_lossy())
                    }
                    _ => name.clone(),
                }
            })
            .collect()
    }

    /// The own title bar with the tabs in it.
    pub(super) fn title_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let buttons = rect.max.x - 3.0 * CAPTION_BUTTON;
        let right = buttons - 30.0; // some space to grab the window
        let tabs = Rect::from_min_max(pos2(rect.min.x + 8.0, rect.min.y), pos2(right, rect.max.y));
        // The shell moves the window here. Only the middle button is left for the program.
        let free = ui.interact(rect, ui.scope_id().with("free title bar"), Sense::click());
        self.reopen_with_middle_click(ui, &free);
        let end = self.tabs_ui(ui, tabs);

        let place = |index: usize| {
            let x = buttons + index as f32 * CAPTION_BUTTON;
            Rect::from_min_size(pos2(x, rect.min.y), vec2(CAPTION_BUTTON, 32.0))
        };
        let id = ui.scope_id().with("title bar");
        let icon = if self.maximized {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        for (index, icon, command) in [
            (0, Icon::Minimize, Command::Minimize),
            (1, icon, Command::ToggleMaximized),
        ] {
            let response = ui.interact(place(index), id.with(index), Sense::click());
            let color = if response.is_pointer_button_down_on() {
                self.theme.pressed
            } else if response.hovered() {
                self.theme.hover
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(place(index), 0.0, color);
            self.paint_caption(ui, place(index), icon, self.theme.text);
            if response.clicked() {
                self.commands.push(command);
            }
        }
        let response = ui.interact(place(2), id.with("close"), Sense::click());
        let mut color = self.theme.text;
        if response.hovered() {
            let red = egui::Color32::from_rgb(0xC4, 0x2B, 0x1C);
            let red = if response.is_pointer_button_down_on() {
                red.gamma_multiply(0.9)
            } else {
                red
            };
            ui.painter().rect_filled(place(2), 0.0, red);
            color = egui::Color32::WHITE;
        }
        self.paint_caption(ui, place(2), Icon::Close, color);
        if response.clicked() {
            self.quit();
        }

        let areas = TitleBarAreas {
            height: rect.height(),
            minimize: Some(place(0)),
            maximize: Some(place(1)),
            close: Some(place(2)),
            content: [Some(tabs.with_max_x(end)), None],
        };
        if self.areas != areas {
            self.areas = areas;
            self.commands.push(Command::SetTitleBarAreas(areas));
        }
    }

    fn paint_caption(&self, ui: &Ui, rect: Rect, icon: Icon, color: egui::Color32) {
        icons::paint(ui.painter(), rect, icon, 14.0, color);
    }

    pub(super) fn status_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let id = ui.scope_id().with("status bar");
        self.bar_background(ui, rect, id);
        let tab = self.tab();
        let editor = &tab.editor;
        let texts = text();

        let mut segments: Vec<(Segment, String)> = Vec::new();
        if self.memory.zoom != 0 {
            let size = (self.settings.font_size + self.memory.zoom as f32).max(4.0);
            let percent = (100.0 * size / self.settings.font_size).round();
            segments.push((Segment::Zoom, format!("{percent} %")));
        }
        segments.push((Segment::Encoding, tab.encoding.name().to_owned()));
        segments.push((Segment::LineEnding, tab.line_ending.name().to_owned()));
        let options = &editor.options;
        let indentation = if options.indent_with_tabs {
            fill(texts.tabs, &[&options.tab_width])
        } else {
            fill(texts.spaces, &[&options.indent_width])
        };
        segments.push((Segment::Indentation, indentation));
        let language = editor
            .language()
            .map_or(texts.plain_text, |language| &language.name);
        segments.push((Segment::Language, language.to_owned()));
        if editor.overwrite {
            segments.push((Segment::Overwrite, texts.overwrite.to_owned()));
        }
        if editor.read_only && tab.loading.is_none() {
            segments.push((Segment::ReadOnly, texts.read_only.to_owned()));
        }
        if tab.reader.is_some() {
            segments.push((Segment::Preview, texts.preview.to_owned()));
        }

        let mut right = rect.max.x - 6.0;
        let mut clicked = None;
        for (segment, label) in segments {
            let width = text_width(ui, &label, small()) + 18.0;
            let place = Rect::from_min_max(
                pos2(right - width, rect.min.y + 2.0),
                pos2(right, rect.max.y - 2.0),
            );
            if place.min.x < rect.min.x + 200.0 {
                break; // in a narrow window, the position is more important
            }
            right -= width;
            if self.status_button(ui, place, id.with(segment), &label) {
                clicked = Some((segment, place));
            }
        }

        let selections = self.tab().editor.selections();
        let (line, column) = self
            .tab()
            .editor
            .line_and_column(self.tab().editor.primary().head);
        let mut position = fill(texts.line_column, &[&line, &column]);
        if 1 < selections.len() {
            position += &format!("  ·  {}", fill(texts.cursors, &[&selections.len()]));
        } else if !selections.iter().all(|s| s.is_empty()) {
            let range = self.tab().editor.primary().range();
            // Counting characters of a huge selection would take too long.
            let count = if range.len() < 1 << 22 {
                let parts = self.tab().editor.buffer().parts(range);
                parts.map(|part| part.chars().count()).sum()
            } else {
                range.len()
            };
            position += &format!("  ·  {}", fill(texts.selected, &[&count]));
        }
        let width = text_width(ui, &position, small()) + 18.0;
        let place = Rect::from_min_size(
            pos2(rect.min.x + 6.0, rect.min.y + 2.0),
            vec2(width, rect.height() - 4.0),
        );
        if self.status_button(ui, place, id.with("position"), &position) {
            self.run(ui, Action::GoToLine);
        }

        // A message for a moment, or what is going on.
        let time = ui.input(|input| input.time);
        if self.message.as_ref().is_some_and(|(_, end)| *end <= time) {
            self.message = None;
        }
        let tab = self.tab();
        let message = if let Some(loading) = &tab.loading {
            Some(fill(texts.loading, &[&loading.percent]))
        } else if tab.saving {
            Some(texts.saving.to_owned())
        } else {
            self.message.as_ref().map(|(text, _)| text.clone())
        };
        if let Some(message) = message {
            let clip = Rect::from_x_y_ranges(place.max.x..=right - 8.0, rect.y_range());
            ui.painter().with_clip_rect(clip).text(
                pos2(place.max.x + 12.0, rect.center().y),
                Align2::LEFT_CENTER,
                message,
                small(),
                self.theme.text_secondary,
            );
        }

        if let Some((segment, place)) = clicked {
            let entries = match segment {
                Segment::Encoding => self.encoding_menu(),
                Segment::LineEnding => self.line_ending_menu(),
                Segment::Indentation => self.indentation_menu(),
                Segment::Language => self.language_menu(),
                Segment::Zoom => return self.run(ui, Action::ZoomReset),
                Segment::ReadOnly => return self.run(ui, Action::ReadOnly),
                Segment::Preview => return self.run(ui, Action::Preview),
                Segment::Overwrite => {
                    self.tab_mut().editor.overwrite = false;
                    return;
                }
            };
            self.menu = Some(OpenMenu::new(MenuKind::Status, place, entries, false));
        }
    }

    fn status_button(&self, ui: &Ui, rect: Rect, id: Id, label: &str) -> bool {
        let response = ui.interact(rect, id, Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(rect, RADIUS, self.theme.hover);
        }
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            small(),
            self.theme.text_secondary,
        );
        response.clicked()
    }

    pub(super) fn encoding_choices(&self) -> impl Iterator<Item = Encoding> {
        Encoding::ALL.into_iter()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Segment {
    Zoom,
    Encoding,
    LineEnding,
    Indentation,
    Language,
    Overwrite,
    ReadOnly,
    Preview,
}

/// Cuts a text off with dots at the end if it is too long.
pub fn paint_faded(ui: &Ui, clip: Rect, text: &str, pos: egui::Pos2, color: egui::Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), body(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(clip.max.x - pos.x);
    let galley = ui.painter().layout_job(job);
    let corner = pos2(pos.x, pos.y - galley.size().y / 2.0);
    ui.painter()
        .with_clip_rect(clip)
        .galley(corner, galley, color);
}
