//! Questions in the middle of the window, and messages above the text.

use egui::{
    Align, Align2, Area, Color32, Frame, Id, Key, Layout, Order, Rect, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, pos2, vec2,
};

use super::{App, Closing, SaveRequest, tab::Notice, updates};
use crate::{
    actions::Action,
    i18n::{fill, text},
    platform::Command,
    text::{buffer::Buffer, encoding::Encoding},
    ui::{
        icons::{self, Icon},
        theme::{CONTROL, RADIUS_LARGE, Theme, bold},
        widgets::{self, body, small},
    },
};

pub enum Dialog {
    SaveChanges {
        modified: Vec<u64>,
        closing: Vec<u64>,
        quit: bool,
    },
    /// The file has changed since it was read.
    Overwrite(u64, SaveRequest),
    Unsupported {
        tab: u64,
        request: SaveRequest,
        line: usize,
        char: char,
    },
    /// Reading the file again would lose changes.
    Reload(u64),
    GoToLine(String),
    Statistics([Counts; 2]),
    About,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    lines: usize,
    words: usize,
    characters: usize,
    no_spaces: usize,
    bytes: usize,
}

impl Counts {
    fn of(buffer: &Buffer, range: std::ops::Range<usize>) -> Self {
        let mut counts = Self {
            bytes: range.len(),
            lines: usize::from(!range.is_empty()),
            ..Self::default()
        };
        let mut in_word = false;
        for part in buffer.parts(range) {
            for char in part.chars() {
                counts.characters += 1;
                counts.lines += usize::from(char == '\n');
                let is_space = char.is_whitespace();
                counts.no_spaces += usize::from(!is_space);
                counts.words += usize::from(!is_space && !in_word);
                in_word = !is_space;
            }
        }
        counts
    }
}

/// A button of a dialog.
struct Button<'a> {
    text: &'a str,
    is_default: bool,
}

/// Shows a dialog in the middle of the window. Returns the button that was chosen, or its count
/// if the dialog was closed with Esc.
fn dialog(
    ui: &Ui,
    theme: &Theme,
    title: &str,
    width: f32,
    buttons: &[Button<'_>],
    content: impl FnOnce(&mut Ui),
) -> Option<usize> {
    let screen = ui.ctx().content_rect();
    Area::new(Id::unique("behind the dialog"))
        .order(Order::Middle)
        .fixed_pos(egui::Pos2::ZERO)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            ui.painter().rect_filled(screen, 0.0, theme.smoke);
            ui.allocate_rect(screen, Sense::click_and_drag());
        });
    let mut chosen = None;
    let width = width.min(screen.width() - 32.0).max(200.0);
    Area::new(Id::unique("dialog"))
        .order(Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(screen.center())
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            let frame = Frame::new()
                .fill(theme.dialog)
                .corner_radius(RADIUS_LARGE)
                .stroke(Stroke::new(1.0, theme.menu_stroke))
                .shadow(theme.shadow());
            frame.show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                Frame::new().inner_margin(24.0).show(ui, |ui| {
                    ui.set_width(width - 48.0);
                    let title = egui::RichText::new(title).size(20.0).family(bold());
                    ui.label(title.color(theme.text));
                    ui.add_space(4.0);
                    content(ui);
                });
                let (footer, _) =
                    ui.allocate_exact_size(vec2(width, CONTROL + 40.0), Sense::hover());
                let round = egui::CornerRadius {
                    sw: RADIUS_LARGE as u8,
                    se: RADIUS_LARGE as u8,
                    ..egui::CornerRadius::ZERO
                };
                ui.painter().rect_filled(footer, round, theme.dialog_footer);
                ui.painter().hline(
                    footer.x_range(),
                    footer.min.y,
                    Stroke::new(1.0, theme.divider),
                );
                // The buttons share the width, as in Windows.
                let inner = footer.shrink2(vec2(24.0, 20.0));
                let count = buttons.len().max(2) as f32;
                let each = (inner.width() - (count - 1.0) * 8.0) / count;
                let first = buttons.len().max(2) - buttons.len();
                for (index, button) in buttons.iter().enumerate() {
                    let x = inner.min.x + (index + first) as f32 * (each + 8.0);
                    let place = Rect::from_min_size(pos2(x, inner.min.y), vec2(each, CONTROL));
                    widgets::at(ui, place, index, |ui| {
                        let is_default = button.is_default;
                        let response =
                            widgets::button_with(ui, theme, button.text, is_default, true, each);
                        if response.clicked() {
                            chosen = Some(index);
                        }
                    });
                }
            });
        });
    let (enter, escape) = ui.input_mut(|input| {
        let none = egui::Modifiers::NONE;
        (
            input.consume_key(none, Key::Enter),
            input.consume_key(none, Key::Escape),
        )
    });
    if escape {
        chosen = Some(buttons.len());
    } else if enter && chosen.is_none() {
        // With the keyboard on another button, egui has made a click of it already.
        chosen = buttons.iter().position(|button| button.is_default);
    }
    chosen
}

fn paragraph(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(egui::RichText::new(text).font(body()).color(theme.text));
}

fn button(text: &str) -> Button<'_> {
    Button {
        text,
        is_default: false,
    }
}

fn default_button(text: &str) -> Button<'_> {
    Button {
        text,
        is_default: true,
    }
}

impl App {
    pub(super) fn open_statistics(&mut self) {
        let editor = &self.tab().editor;
        let buffer = editor.buffer();
        let mut selected = Counts::default();
        for selection in editor.selections() {
            let counts = Counts::of(buffer, selection.range());
            selected.lines += counts.lines;
            selected.words += counts.words;
            selected.characters += counts.characters;
            selected.no_spaces += counts.no_spaces;
            selected.bytes += counts.bytes;
        }
        let mut whole = Counts::of(buffer, 0..buffer.len());
        whole.lines = buffer.line_count();
        self.dialog = Some(Dialog::Statistics([whole, selected]));
    }

    pub(super) fn show_dialog(&mut self, ui: &Ui) {
        let Some(open) = self.dialog.take() else {
            return;
        };
        // Otherwise, the text behind the dialog would still get what is typed.
        if let Some(id) = self.editor_id {
            ui.memory_mut(|memory| memory.surrender_focus(id));
        }
        let texts = text();
        let theme = self.theme.clone();
        let mut done = true;
        match open {
            Dialog::SaveChanges {
                modified,
                closing,
                quit,
            } => {
                let names: Vec<String> = self
                    .tabs
                    .iter()
                    .filter(|tab| modified.contains(&tab.id))
                    .map(super::Tab::name)
                    .collect();
                let save = if names.len() == 1 {
                    texts.save
                } else {
                    texts.save_all
                };
                let buttons = [
                    default_button(save),
                    button(texts.do_not_save),
                    button(texts.cancel),
                ];
                let chosen = dialog(ui, &theme, texts.save_changes, 440.0, &buttons, |ui| {
                    if let [name] = &names[..] {
                        paragraph(ui, &theme, &fill(texts.save_question, &[name]));
                        return;
                    }
                    const MOST: usize = 8;
                    let count = names.len();
                    paragraph(ui, &theme, &fill(texts.save_question_many, &[&count]));
                    for name in names.iter().take(MOST) {
                        paragraph(ui, &theme, &format!("  •  {name}"));
                    }
                    if MOST < count {
                        let more = fill(texts.more, &[&(count - MOST)]);
                        paragraph(ui, &theme, &format!("  {more}"));
                    }
                });
                match chosen {
                    Some(0) => {
                        self.closing = Some(Closing {
                            tabs: closing,
                            quit,
                        });
                        self.continue_closing();
                    }
                    Some(1) => {
                        // They must not come back as a recovered text.
                        for id in &closing {
                            if let Some(tab) = self.by_id(*id) {
                                let state = tab.editor.document.state();
                                tab.editor.document.set_saved(state);
                                tab.format_changed = false;
                            }
                        }
                        self.finish_closing(&closing, quit);
                    }
                    Some(_) => {}
                    None => {
                        done = false;
                        self.dialog = Some(Dialog::SaveChanges {
                            modified,
                            closing,
                            quit,
                        });
                    }
                }
            }
            Dialog::Overwrite(tab, mut request) => {
                let buttons = [button(texts.overwrite_file), default_button(texts.cancel)];
                let name = name_of(&request);
                let chosen = dialog(ui, &theme, &name, 440.0, &buttons, |ui| {
                    paragraph(ui, &theme, texts.changed_while_editing);
                });
                match chosen {
                    Some(0) => {
                        request.expected = None;
                        self.start_saving(tab, request);
                    }
                    Some(_) => {}
                    None => {
                        done = false;
                        self.dialog = Some(Dialog::Overwrite(tab, request));
                    }
                }
            }
            Dialog::Unsupported {
                tab,
                mut request,
                line,
                char,
            } => {
                let buttons = [
                    default_button(texts.save_as_utf8),
                    button(texts.save_anyway),
                    button(texts.cancel),
                ];
                let encoding = request.encoding.name();
                let chosen = dialog(ui, &theme, &name_of(&request), 480.0, &buttons, |ui| {
                    let values: [&dyn std::fmt::Display; 3] = [&encoding, &char, &line];
                    paragraph(ui, &theme, &fill(texts.unsupported_characters, &values));
                });
                match chosen {
                    Some(0) => {
                        request.encoding = Encoding::Utf8;
                        if let Some(tab) = self.by_id(tab) {
                            tab.encoding = Encoding::Utf8;
                        }
                        self.start_saving(tab, request);
                    }
                    Some(1) => {
                        request.allow_loss = true;
                        self.start_saving(tab, request);
                    }
                    Some(_) => {}
                    None => {
                        done = false;
                        self.dialog = Some(Dialog::Unsupported {
                            tab,
                            request,
                            line,
                            char,
                        });
                    }
                }
            }
            Dialog::Reload(id) => {
                let buttons = [button(texts.reload), default_button(texts.cancel)];
                let name = self.by_id(id).map(|tab| tab.name()).unwrap_or_default();
                let chosen = dialog(ui, &theme, &name, 440.0, &buttons, |ui| {
                    paragraph(ui, &theme, texts.reload_loses);
                });
                match chosen {
                    Some(0) => {
                        if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                            self.reload(index, None);
                        }
                    }
                    Some(_) => {}
                    None => {
                        done = false;
                        self.dialog = Some(Dialog::Reload(id));
                    }
                }
            }
            Dialog::GoToLine(mut input) => {
                let buttons = [default_button(texts.go), button(texts.cancel)];
                let count = self.tab().editor.buffer().line_count();
                let chosen = dialog(ui, &theme, texts.go_to_line, 360.0, &buttons, |ui| {
                    let id = Id::unique("line");
                    ui.memory_mut(|memory| memory.request_focus(id));
                    let width = ui.available_width();
                    widgets::text_field(ui, &theme, id, &mut input, "", width);
                    let hint = fill(texts.line_hint, &[&count]);
                    let hint = egui::RichText::new(hint).font(small());
                    ui.label(hint.color(theme.text_secondary));
                });
                input.retain(|char| char.is_ascii_digit() || ":,.".contains(char));
                match chosen {
                    Some(0) => {
                        let mut numbers = input
                            .split([':', ',', '.'])
                            .filter_map(|number| number.parse().ok());
                        if let Some(line) = numbers.next() {
                            let column = numbers.next().unwrap_or(1);
                            self.tab_mut().editor.go_to(line, column);
                        }
                    }
                    Some(_) => {}
                    None => {
                        done = false;
                        self.dialog = Some(Dialog::GoToLine(input));
                    }
                }
            }
            Dialog::Statistics(counts) => {
                let buttons = [default_button(texts.ok)];
                let chosen = dialog(ui, &theme, texts.statistics, 420.0, &buttons, |ui| {
                    statistics(ui, &theme, &counts);
                });
                if chosen.is_none() {
                    done = false;
                    self.dialog = Some(Dialog::Statistics(counts));
                }
            }
            Dialog::About => {
                let buttons = [default_button(texts.ok)];
                let chosen = dialog(ui, &theme, texts.about, 440.0, &buttons, |ui| {
                    self.about(ui, &theme);
                });
                if chosen.is_none() {
                    done = false;
                    // The update check may have opened something else in the meantime.
                    self.dialog.get_or_insert(Dialog::About);
                }
            }
        }
        if done {
            self.focus_editor = true;
            ui.ctx().request_repaint();
        }
    }

    fn about(&mut self, ui: &mut Ui, theme: &Theme) {
        let texts = text();
        let version = fill(texts.version, &[&env!("CARGO_PKG_VERSION")]);
        paragraph(ui, theme, &version);
        paragraph(ui, theme, texts.description);
        paragraph(ui, theme, texts.license);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            if widgets::link(ui, theme, texts.project_page).clicked() {
                let url = env!("CARGO_PKG_REPOSITORY").to_owned();
                self.commands.push(Command::OpenUrl(url));
            }
            if widgets::link(ui, theme, texts.check_now).clicked() {
                self.check_updates_now();
            }
        });
        let status = if self.updates.running {
            Some(texts.checking.to_owned())
        } else if let Some(version) = self.update_to_show() {
            Some(fill(texts.update_available, &[&version]))
        } else {
            self.updates.answer.clone()
        };
        if let Some(status) = status {
            let status = egui::RichText::new(status).font(body());
            ui.label(status.color(theme.text_secondary));
        }
    }

    /// Returns where the text begins.
    pub(super) fn notices(&mut self, ui: &mut Ui, rect: Rect) -> f32 {
        let texts = text();
        let mut y = rect.min.y;
        let theme = self.theme.clone();
        let mut bar = |icon, color, message: &str, buttons: &[&str]| {
            let (bottom, clicked) = info_bar(
                ui,
                &theme,
                rect.with_min_y(y),
                icon,
                color,
                message,
                buttons,
            );
            y = bottom;
            clicked
        };

        if let Some(error) = self.errors.first().cloned()
            && bar(Icon::Error, theme.error, &error, &[]).is_some()
        {
            self.errors.remove(0);
        }
        if !self.orphans.is_empty() {
            let buttons = [texts.restore, texts.discard];
            match bar(Icon::Info, theme.info, texts.recovered, &buttons) {
                Some(0) => {
                    for orphan in std::mem::take(&mut self.orphans) {
                        self.restore(orphan);
                    }
                }
                Some(1) => {
                    for orphan in std::mem::take(&mut self.orphans) {
                        orphan.delete();
                    }
                }
                // The files stay, and the next start asks again.
                Some(_) => self.orphans.clear(),
                None => {}
            }
        }
        if let Some(version) = self.update_to_show().map(str::to_owned) {
            let message = fill(texts.update_available, &[&version]);
            match bar(Icon::Info, theme.info, &message, &[texts.show_release]) {
                Some(0) => {
                    let url = updates::PAGE.to_owned();
                    self.commands.push(Command::OpenUrl(url));
                    self.memory.update_dismissed = version;
                }
                Some(_) => self.memory.update_dismissed = version,
                None => {}
            }
        }

        let tab = &self.tabs[self.active];
        let name = tab.name();
        let mut answer = None;
        for notice in &tab.notices {
            let (icon, color, message, buttons): (_, _, _, &[&str]) = match notice {
                Notice::DoesNotExist => (
                    Icon::Info,
                    theme.info,
                    fill(texts.not_found_create, &[&name]),
                    &[],
                ),
                Notice::ChangedOnDisk => (
                    Icon::Warning,
                    theme.warning,
                    texts.changed_on_disk.to_owned(),
                    &[texts.reload, texts.keep_mine],
                ),
                Notice::DeletedOnDisk => (
                    Icon::Warning,
                    theme.warning,
                    texts.deleted_on_disk.to_owned(),
                    &[texts.save],
                ),
                Notice::MixedEndings => (
                    Icon::Info,
                    theme.info,
                    fill(texts.mixed_endings, &[&tab.line_ending.name()]),
                    &[],
                ),
                Notice::Lossy => (
                    Icon::Warning,
                    theme.warning,
                    fill(texts.lossy, &[&tab.encoding.name()]),
                    &[],
                ),
                Notice::Binary => (
                    Icon::Warning,
                    theme.warning,
                    texts.binary.to_owned(),
                    &[texts.make_editable],
                ),
                Notice::CannotLoad(error) => (
                    Icon::Error,
                    theme.error,
                    format!("{} {error}", fill(texts.cannot_open, &[&name])),
                    &[],
                ),
                Notice::CannotSave(error) => (
                    Icon::Error,
                    theme.error,
                    format!("{} {error}", fill(texts.cannot_save, &[&name])),
                    &[texts.save_elsewhere],
                ),
                Notice::NoPermission => (
                    Icon::Error,
                    theme.error,
                    texts.needs_admin.to_owned(),
                    &[texts.save_as_admin, texts.save_elsewhere],
                ),
            };
            if let Some(clicked) = bar(icon, color, &message, buttons) {
                answer = Some((notice.clone(), clicked));
            }
        }
        if let Some((notice, clicked)) = answer {
            self.tab_mut().dismiss(&notice);
            let active = self.active;
            match (notice, clicked) {
                (Notice::ChangedOnDisk, 0) => self.reload(active, None),
                // From now on, saving does not ask again.
                (Notice::ChangedOnDisk, _) => {
                    let tab = self.tab_mut();
                    tab.stamp = tab
                        .path
                        .as_ref()
                        .and_then(|path| super::Stamp::of(path).ok());
                }
                (Notice::DeletedOnDisk, 0) => {
                    self.tab_mut().stamp = None;
                    self.save(active);
                }
                (Notice::DeletedOnDisk, _) => {
                    let tab = self.tab_mut();
                    tab.stamp = None;
                    tab.editor.document.set_never_saved();
                }
                (Notice::Binary, 0) => self.tab_mut().editor.read_only = false,
                (Notice::CannotSave(_), 0) | (Notice::NoPermission, 1) => {
                    self.run(ui, Action::SaveAs);
                }
                (Notice::NoPermission, 0) => self.save_as_administrator(),
                _ => {}
            }
        }
        y
    }
}

fn name_of(request: &SaveRequest) -> String {
    let name = request.path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// A message above the text. Returns where it ends and the button that was clicked, where the
/// last number stands for closing it.
fn info_bar(
    ui: &mut Ui,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    color: Color32,
    message: &str,
    buttons: &[&str],
) -> (f32, Option<usize>) {
    let id = ui.scope_id().with(("info", message));
    let width: f32 = buttons
        .iter()
        .map(|text| widgets::text_width(ui, text, body()) + 32.0)
        .sum();
    let space = rect.width() - 44.0 - 40.0;
    // In a narrow window, the buttons go below the text.
    let below = space - width < 200.0;
    let text_width = if below { space } else { space - width };
    let galley = ui
        .painter()
        .layout(message.to_owned(), body(), theme.text, text_width.max(50.0));
    let mut height = galley.size().y + 20.0;
    if below && !buttons.is_empty() {
        height += CONTROL + 4.0;
    }
    let height = height.max(CONTROL + 10.0);
    let place = Rect::from_min_size(rect.min, vec2(rect.width(), height));
    ui.interact(place, id, Sense::click());
    ui.painter().rect_filled(place, 0.0, theme.content);
    let tint = color.gamma_multiply(if theme.dark { 0.14 } else { 0.10 });
    ui.painter().rect_filled(place, 0.0, tint);
    ui.painter().hline(
        place.x_range(),
        place.max.y - 0.5,
        Stroke::new(1.0, theme.divider),
    );
    let icon_place = Rect::from_min_size(place.min + vec2(12.0, 10.0), vec2(20.0, 20.0));
    icons::paint(ui.painter(), icon_place, icon, 16.0, color);
    let y = if below || galley.rows.len() != 1 {
        place.min.y + 10.0
    } else {
        place.center().y - galley.size().y / 2.0
    };
    ui.painter()
        .galley(pos2(place.min.x + 44.0, y), galley, theme.text);

    let mut clicked = None;
    let row = if below {
        Rect::from_min_max(
            pos2(place.min.x + 44.0, place.max.y - CONTROL - 6.0),
            pos2(place.max.x - 40.0, place.max.y - 6.0),
        )
    } else {
        let y = place.min.y + 5.0;
        Rect::from_min_max(
            pos2(place.max.x - 40.0 - width, y),
            pos2(place.max.x - 40.0, y + CONTROL),
        )
    };
    ui.scope_builder(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(row)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            for (index, label) in buttons.iter().enumerate() {
                if widgets::button(ui, theme, label).clicked() {
                    clicked = Some(index);
                }
            }
        },
    );
    let cross = Rect::from_min_size(
        pos2(place.max.x - 34.0, place.min.y + 6.0),
        vec2(28.0, 28.0),
    );
    let response = ui.interact(cross, id.with("x"), Sense::click());
    widgets::paint_icon_button(ui, theme, cross, &response, Icon::Close, false, true);
    if response.clicked() {
        clicked = Some(buttons.len());
    }
    (place.max.y, clicked)
}

fn statistics(ui: &mut Ui, theme: &Theme, counts: &[Counts; 2]) {
    let texts = text();
    let [whole, selected] = counts;
    let rows = [
        (texts.count_lines, whole.lines, selected.lines),
        (texts.count_words, whole.words, selected.words),
        (
            texts.count_characters,
            whole.characters,
            selected.characters,
        ),
        (texts.count_no_spaces, whole.no_spaces, selected.no_spaces),
        (texts.count_bytes, whole.bytes, selected.bytes),
    ];
    let width = ui.available_width();
    let mut row = |cells: [String; 3], color, line: bool| {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        let painter = ui.painter();
        let y = rect.center().y;
        for (text, x, align) in [
            (&cells[0], rect.min.x, Align2::LEFT_CENTER),
            (&cells[1], rect.max.x - 110.0, Align2::RIGHT_CENTER),
            (&cells[2], rect.max.x, Align2::RIGHT_CENTER),
        ] {
            painter.text(pos2(x, y), align, text, body(), color);
        }
        if line {
            painter.hline(
                rect.x_range(),
                rect.max.y + 3.0,
                Stroke::new(1.0, theme.divider),
            );
        }
    };
    let head = [
        String::new(),
        texts.whole_text.to_owned(),
        texts.selection_column.to_owned(),
    ];
    row(head, theme.text_secondary, true);
    for (name, whole, selected) in rows {
        let cells = [name.to_owned(), grouped(whole), grouped(selected)];
        row(cells, theme.text, false);
    }
}

/// With a narrow space after every three digits.
fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut result = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            result.push('\u{202F}');
        }
        result.push(digit);
    }
    result
}

/// A card of the settings page, see `preferences.rs`.
pub fn card(ui: &Ui, theme: &Theme, rect: Rect) {
    ui.painter().rect_filled(rect, 6.0, theme.card);
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, theme.card_stroke),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counting() {
        let buffer = Buffer::from("one two\n  drei ä\n");
        let counts = Counts::of(&buffer, 0..buffer.len());
        let expected = Counts {
            lines: 3,
            words: 4,
            characters: 17,
            no_spaces: 11,
            bytes: 18,
        };
        assert_eq!(counts, expected);
        assert_eq!(Counts::of(&buffer, 3..3), Counts::default());
        assert_eq!(grouped(1234567).replace('\u{202F}', " "), "1 234 567");
        assert_eq!(grouped(12), "12");
    }
}
