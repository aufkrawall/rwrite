//! The settings page, which takes the place of the text.

use std::rc::Rc;

use egui::{
    Align2, Id, Key, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2,
    scroll_area::ScrollBarVisibility, vec2,
};

use super::{
    App,
    dialogs::card,
    menus::{Choice, MenuKind, OpenMenu},
};
use crate::{
    actions::{Action, Shortcut, Shortcuts},
    i18n::{self, text},
    platform::{self, Command},
    settings::{self, Mode, NewTabs, Settings, UiLanguage},
    text::encoding::{Encoding, LineEnding},
    ui::{
        icons::Icon,
        menu::Entry,
        scroll::{SCROLL_BAR, ScrollBar},
        theme::{Scheme, bold},
        widgets::{self, body, small},
    },
};

#[derive(Default)]
pub struct Page {
    section: Section,
    /// The action whose new keys are awaited.
    recording: Option<Action>,
    /// Keeps only the shortcuts with this text.
    filter: String,
    /// Read when it is shown for the first time.
    file_types: Option<FileTypes>,
}

/// For which files Windows offers the program.
#[derive(Default)]
struct FileTypes {
    /// `None` if the program is not installed.
    installed: Option<Installed>,
    is_changing: bool,
    problem: Option<String>,
}

#[derive(Clone, Copy)]
struct Installed {
    all_users: bool,
    offered: bool,
    edit_menu: bool,
}

impl FileTypes {
    fn read() -> Self {
        #[cfg(windows)]
        let installed = crate::setup::installation().map(|found| Installed {
            all_users: found.all_users,
            offered: found.file_types,
            edit_menu: found.edit_menu,
        });
        #[cfg(not(windows))]
        let installed = None;
        // The pictures show it, and tests do not depend on what is installed.
        let installed = if cfg!(test) {
            Some(Installed {
                all_users: false,
                offered: true,
                edit_menu: true,
            })
        } else {
            installed
        };
        Self {
            installed,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    #[default]
    Appearance,
    Text,
    Editing,
    Files,
    Application,
    Shortcuts,
}

impl Section {
    const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Text,
        Self::Editing,
        Self::Files,
        Self::Application,
        Self::Shortcuts,
    ];

    fn name(self) -> &'static str {
        let texts = text();
        match self {
            Self::Appearance => texts.appearance,
            Self::Text => texts.text_area,
            Self::Editing => texts.editing,
            Self::Files => texts.files,
            Self::Application => texts.application,
            Self::Shortcuts => texts.shortcuts,
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Appearance => Icon::Window,
            Self::Text => Icon::Text,
            Self::Editing => Icon::Pen,
            Self::Files => Icon::New,
            Self::Application => Icon::Settings,
            Self::Shortcuts => Icon::Keyboard,
        }
    }
}

impl Page {
    /// The next keys are a new shortcut and must not do anything else.
    pub fn wants_keys(&self) -> bool {
        self.recording.is_some()
    }

    pub fn file_types_changed(&mut self, result: Result<(), String>) {
        self.file_types = Some(FileTypes {
            problem: result.err(),
            ..FileTypes::read()
        });
    }
}

const NAVIGATION: f32 = 190.0;
const CARD: f32 = 52.0;

type Change = Rc<dyn Fn(&mut Settings)>;

/// Draws the cards one below the other.
struct Cards<'a> {
    app: &'a mut App,
    changes: Vec<Change>,
    menu: Option<OpenMenu>,
}

impl Cards<'_> {
    /// Returns the area for the control at the right.
    fn card(&self, ui: &mut Ui, name: &str, hint: &str, control: f32) -> Rect {
        let theme = &self.app.theme;
        let width = ui.available_width();
        let space = (width - control - 48.0).max(80.0);
        let name = ui
            .painter()
            .layout(name.to_owned(), body(), theme.text, space);
        let hint = ui
            .painter()
            .layout(hint.to_owned(), small(), theme.text_secondary, space);
        let has_hint = !hint.job.text.is_empty();
        let mut inside = name.size().y;
        if has_hint {
            inside += hint.size().y + 2.0;
        }
        let height = (inside + 20.0).max(CARD);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        card(ui, theme, rect);
        let mut y = rect.center().y - inside / 2.0;
        let x = rect.min.x + 16.0;
        let name_height = name.size().y;
        ui.painter().galley(pos2(x, y), name, theme.text);
        if has_hint {
            y += name_height + 2.0;
            ui.painter().galley(pos2(x, y), hint, theme.text_secondary);
        }
        Rect::from_min_max(
            pos2(rect.max.x - 16.0 - control, rect.min.y),
            pos2(rect.max.x - 16.0, rect.max.y),
        )
    }

    fn change(&mut self, change: impl Fn(&mut Settings) + 'static) {
        self.changes.push(Rc::new(change));
    }

    fn switch(
        &mut self,
        ui: &mut Ui,
        name: &str,
        hint: &str,
        field: fn(&mut Settings) -> &mut bool,
    ) {
        let place = self.card(ui, name, hint, 40.0);
        let mut on = *field(&mut self.app.settings);
        let place = Rect::from_center_size(place.center(), vec2(40.0, 20.0));
        widgets::at(ui, place, name, |ui| {
            if widgets::switch(ui, &self.app.theme, &mut on).changed() {
                self.change(move |settings| *field(settings) = on);
            }
        });
    }

    #[expect(clippy::too_many_arguments, reason = "one per part of the card")]
    fn number(
        &mut self,
        ui: &mut Ui,
        name: &str,
        hint: &str,
        range: std::ops::RangeInclusive<f32>,
        step: f32,
        get: fn(&Settings) -> f32,
        set: fn(&mut Settings, f32),
    ) {
        let place = self.card(ui, name, hint, 132.0);
        let mut value = get(&self.app.settings);
        let place = Rect::from_center_size(place.center(), vec2(132.0, 30.0));
        widgets::at(ui, place, name, |ui| {
            if widgets::number(ui, &self.app.theme, &mut value, range, step) {
                self.change(move |settings| set(settings, value));
            }
        });
    }

    /// `entries` are names with what they set, and whether they are the current one.
    fn dropdown(
        &mut self,
        ui: &mut Ui,
        name: &str,
        hint: &str,
        entries: Vec<(String, bool, Change)>,
    ) {
        let longest = entries
            .iter()
            .map(|(name, _, _)| widgets::text_width(ui, name, body()))
            .fold(0.0, f32::max);
        let width = (longest + 48.0).clamp(150.0, 360.0);
        let width = width.min(ui.available_width() / 2.0);
        let current = entries.iter().find(|(_, is_current, _)| *is_current);
        let current = current.map(|(name, _, _)| name.clone()).unwrap_or_default();
        self.dropdown_with(ui, name, hint, &current, width, || {
            entries
                .into_iter()
                .map(|(name, is_current, change)| {
                    Entry::new(name.replace('&', "＆"), Choice::Settings(change))
                        .checked(is_current)
                })
                .collect()
        });
    }

    fn dropdown_with(
        &mut self,
        ui: &mut Ui,
        name: &str,
        hint: &str,
        current: &str,
        width: f32,
        entries: impl FnOnce() -> Vec<Entry<Choice>>,
    ) {
        let place = self.card(ui, name, hint, width);
        let place = Rect::from_center_size(place.center(), vec2(width, 30.0));
        widgets::at(ui, place, name, |ui| {
            let response = widgets::dropdown(ui, &self.app.theme, current, width);
            if response.clicked() {
                let keyboard = !ui.input(|input| input.pointer.any_released());
                let anchor = response.rect.expand2(vec2(0.0, 2.0));
                self.menu = Some(OpenMenu::new(
                    MenuKind::Setting,
                    anchor,
                    entries(),
                    keyboard,
                ));
            }
        });
    }
}

/// Entries for all values of a setting.
fn choices<T: Copy + PartialEq + 'static>(
    values: &[(T, String)],
    current: T,
    set: fn(&mut Settings, T),
) -> Vec<(String, bool, Change)> {
    values
        .iter()
        .map(|(value, name)| {
            let value = *value;
            let change: Change = Rc::new(move |settings: &mut Settings| set(settings, value));
            (name.clone(), value == current, change)
        })
        .collect()
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(mut page) = self.page.take() else {
            return;
        };
        let theme = self.theme.clone();
        let id = Id::unique("settings");
        ui.painter().rect_filled(rect, 0.0, theme.chrome);
        ui.painter().hline(
            rect.x_range(),
            rect.min.y + 0.5,
            Stroke::new(1.0, theme.divider),
        );
        let mut keep = true;

        // The sections at the left. In a narrow window, only their symbols.
        let is_narrow = rect.width() < 620.0;
        let navigation = if is_narrow { 52.0 } else { NAVIGATION };
        let left = rect.min.x + 8.0;
        let back = Rect::from_min_size(pos2(left, rect.min.y + 10.0), vec2(36.0, 32.0));
        let response = ui.interact(back, id.with("back"), Sense::click());
        widgets::paint_icon_button(ui, &theme, back, &response, Icon::Back, false, true);
        if response.clicked() {
            keep = false;
        }
        response.on_hover_text(text().back);
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let place = Rect::from_min_size(
                pos2(left, rect.min.y + 52.0 + index as f32 * 38.0),
                vec2(navigation - 8.0, 36.0),
            );
            let response = ui.interact(place, id.with(index), Sense::click());
            let is_current = page.section == section;
            if is_current || response.hovered() {
                ui.painter().rect_filled(place, 4.0, theme.hover);
            }
            if is_current {
                let mark = Rect::from_center_size(
                    pos2(place.min.x + 1.5, place.center().y),
                    vec2(3.0, 16.0),
                );
                ui.painter().rect_filled(mark, 1.5, theme.accent);
            }
            let icon = Rect::from_min_size(place.min + vec2(8.0, 0.0), vec2(26.0, 36.0));
            crate::ui::icons::paint(ui.painter(), icon, section.icon(), 16.0, theme.text);
            if !is_narrow {
                ui.painter().text(
                    pos2(place.min.x + 44.0, place.center().y),
                    Align2::LEFT_CENTER,
                    section.name(),
                    body(),
                    theme.text,
                );
            }
            if response.clicked() {
                page.section = section;
                page.recording = None;
            }
            widgets::focus_ring(ui, &response, &theme);
            if is_narrow {
                response.on_hover_text(section.name());
            }
        }

        let area = Rect::from_min_max(pos2(left + navigation + 8.0, rect.min.y), rect.max);
        let mut changes = Vec::new();
        let mut menu = None;
        ui.scope_builder(
            UiBuilder::new().id_salt(page.section as u8).max_rect(area),
            |ui| {
                let bar_id = ui.scope_id().with("bar");
                let mut page_area = ScrollArea::vertical()
                    .auto_shrink(false)
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
                if let Some(offset) = ui.data_mut(|data| data.remove_temp(bar_id)) {
                    page_area = page_area.vertical_scroll_offset(offset);
                }
                let shown = page_area.show(ui, |ui| {
                    let width = (ui.available_width() - 28.0).clamp(100.0, 820.0);
                    ui.set_max_width(width);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add_space(10.0);
                    let title = egui::RichText::new(page.section.name())
                        .size(22.0)
                        .family(bold());
                    ui.label(title.color(theme.text));
                    ui.add_space(8.0);
                    let mut cards = Cards {
                        app: self,
                        changes: Vec::new(),
                        menu: None,
                    };
                    match page.section {
                        Section::Appearance => cards.appearance(ui),
                        Section::Text => cards.text(ui),
                        Section::Editing => cards.editing(ui),
                        Section::Files => cards.files(ui),
                        Section::Application => cards.application(ui, &mut page),
                        Section::Shortcuts => cards.shortcuts(ui, &mut page),
                    }
                    changes = cards.changes;
                    menu = cards.menu;
                    ui.add_space(20.0);
                });
                let view = shown.inner_rect;
                let hidden = shown.content_size.y - view.height();
                if 0.5 < hidden {
                    let bar = ScrollBar {
                        id: bar_id,
                        track: view.with_min_x(view.max.x - SCROLL_BAR),
                        horizontal: false,
                        size: view.height() / shown.content_size.y,
                        position: (shown.state.clamped_offset().y / hidden).clamp(0.0, 1.0),
                    };
                    if let Some(position) = bar.paint(ui, ui.painter(), theme.editor.scroll) {
                        ui.data_mut(|data| data.insert_temp(bar_id, position * hidden));
                        ui.ctx().request_repaint();
                    }
                }
            },
        );
        if !changes.is_empty() {
            self.change_settings(|settings| changes.iter().for_each(|change| change(settings)));
        }
        if menu.is_some() {
            self.menu = menu;
        }
        let is_free = self.menu.is_none() && self.dialog.is_none() && page.recording.is_none();
        if is_free && ui.input(|input| input.key_pressed(Key::Escape)) {
            keep = false;
        }
        if keep {
            self.page = Some(page);
        } else {
            self.focus_editor = true;
            ui.ctx().request_repaint();
        }
    }
}

impl Cards<'_> {
    fn appearance(&mut self, ui: &mut Ui) {
        let texts = text();
        let modes = [
            (Mode::System, texts.theme_system.to_owned()),
            (Mode::Light, texts.theme_light.to_owned()),
            (Mode::Dark, texts.theme_dark.to_owned()),
        ];
        let current = self.app.settings.mode;
        let entries = choices(&modes, current, |settings, mode| settings.mode = mode);
        self.dropdown(ui, texts.app_theme, "", entries);
        let schemes = Scheme::ALL.map(|scheme| (scheme, scheme.name().to_owned()));
        let current = self.app.settings.scheme;
        let entries = choices(&schemes, current, |settings, scheme| {
            settings.scheme = scheme
        });
        self.dropdown(ui, texts.colors, texts.colors_hint, entries);
        // Windows' high contrast has colors of its own.
        if self.app.system.high_contrast.is_none() {
            self.number(
                ui,
                texts.brightness,
                texts.brightness_hint,
                0.0..=200.0,
                10.0,
                |s| s.background_brightness,
                |s, value| s.background_brightness = value.round(),
            );
            self.number(
                ui,
                texts.contrast,
                texts.contrast_hint,
                50.0..=200.0,
                10.0,
                |s| s.text_contrast,
                |s, value| s.text_contrast = value.round(),
            );
        }
        if cfg!(windows) {
            self.switch(ui, texts.mica, texts.mica_hint, |s| &mut s.mica);
        }
        let styles = [
            (false, texts.style_classic.to_owned()),
            (true, texts.style_compact.to_owned()),
        ];
        let current = self.app.settings.compact;
        let entries = choices(&styles, current, |settings, compact| {
            settings.compact = compact
        });
        self.dropdown(ui, texts.window_style, texts.window_style_hint, entries);
        if !self.app.settings.compact {
            self.switch(ui, texts.show_toolbar, texts.show_toolbar_hint, |s| {
                &mut s.toolbar
            });
            if self.app.settings.toolbar {
                self.number(
                    ui,
                    texts.toolbar_size,
                    texts.toolbar_size_hint,
                    50.0..=200.0,
                    25.0,
                    |s| s.toolbar_size,
                    |s, value| s.toolbar_size = value.round(),
                );
            }
            self.switch(ui, texts.always_show_tabs, "", |s| &mut s.always_show_tabs);
        }
        let places = [
            (NewTabs::Next, texts.new_tabs_next.to_owned()),
            (NewTabs::End, texts.new_tabs_end.to_owned()),
        ];
        let current = self.app.settings.new_tabs;
        let entries = choices(&places, current, |settings, place| {
            settings.new_tabs = place
        });
        self.dropdown(ui, texts.new_tabs, "", entries);
        self.switch(ui, texts.show_status_bar, "", |s| &mut s.status_bar);
        let languages = [
            (UiLanguage::System, texts.theme_system.to_owned()),
            (UiLanguage::English, "English".to_owned()),
            (UiLanguage::German, "Deutsch".to_owned()),
        ];
        let current = self.app.settings.ui_language;
        let entries = choices(&languages, current, |settings, l| settings.ui_language = l);
        self.dropdown(ui, texts.ui_language, "", entries);
    }

    fn text(&mut self, ui: &mut Ui) {
        let texts = text();
        let current = self.app.settings.font.clone();
        let default = platform::DEFAULT_FONT;
        let name = current.as_ref().map_or(default, |font| &font.name);
        let fonts = self.app.fonts.clone();
        self.dropdown_with(ui, texts.font, "", name, 230.0, || {
            let clear: Change = Rc::new(|settings: &mut Settings| settings.font = None);
            let mut entries =
                vec![Entry::new(default, Choice::Settings(clear)).checked(current.is_none())];
            let others = fonts.into_iter().filter(|font| font.name != default);
            entries.extend(others.map(|font| {
                let is_current = current.as_ref() == Some(&font);
                let name = font.name.clone();
                let change: Change =
                    Rc::new(move |settings: &mut Settings| settings.font = Some(font.clone()));
                Entry::new(name, Choice::Settings(change)).checked(is_current)
            }));
            entries
        });
        self.number(
            ui,
            texts.font_size,
            "",
            5.0..=72.0,
            1.0,
            |s| s.font_size,
            |s, value| s.font_size = value,
        );
        self.number(
            ui,
            texts.line_spacing,
            "",
            0.8..=3.0,
            0.1,
            |s| s.line_spacing,
            |s, value| s.line_spacing = (value * 10.0).round() / 10.0,
        );
        self.switch(ui, texts.word_wrap, "", |s| &mut s.wrap);
        self.switch(ui, texts.line_numbers, "", |s| &mut s.line_numbers);
        self.switch(ui, texts.whitespace, "", |s| &mut s.whitespace);
        self.switch(ui, texts.guides, "", |s| &mut s.indent_guides);
        self.switch(ui, texts.current_line, "", |s| &mut s.highlight_line);
        self.switch(ui, texts.occurrences, "", |s| &mut s.highlight_occurrences);
        self.switch(ui, texts.fold_marks, "", |s| &mut s.fold_marks);
        self.switch(ui, texts.change_marks, "", |s| &mut s.change_marks);
        self.switch(ui, texts.minimap, texts.minimap_hint, |s| &mut s.minimap);
        self.switch(ui, texts.past_end, "", |s| &mut s.scroll_past_end);
        self.switch(ui, texts.smooth, "", |s| &mut s.smooth_scrolling);
        self.number(
            ui,
            texts.ruler,
            texts.ruler_hint,
            0.0..=1000.0,
            1.0,
            |s| s.ruler as f32,
            |s, value| s.ruler = value.round() as usize,
        );
    }

    fn editing(&mut self, ui: &mut Ui) {
        let texts = text();
        self.number(
            ui,
            texts.tab_width,
            "",
            1.0..=16.0,
            1.0,
            |s| s.tab_width as f32,
            |s, value| s.tab_width = value.round() as usize,
        );
        self.number(
            ui,
            texts.indent_width,
            "",
            1.0..=16.0,
            1.0,
            |s| s.indent_width as f32,
            |s, value| s.indent_width = value.round() as usize,
        );
        self.switch(ui, texts.indent_tabs, "", |s| &mut s.indent_with_tabs);
        self.switch(ui, texts.detect_indent, texts.detect_indent_hint, |s| {
            &mut s.detect_indentation
        });
        self.switch(ui, texts.auto_indent, "", |s| &mut s.auto_indent);
        self.switch(ui, texts.auto_close, "", |s| &mut s.auto_close);
        self.switch(ui, texts.spell_check, texts.spell_check_hint, |s| {
            &mut s.spelling
        });
        if self.app.settings.spelling {
            self.spelling_languages(ui);
        }
    }

    fn spelling_languages(&mut self, ui: &mut Ui) {
        let texts = text();
        let chosen = self.app.settings.spelling_languages.clone();
        let current = if chosen.is_empty() {
            texts.theme_system.to_owned()
        } else {
            chosen.join(", ")
        };
        self.dropdown_with(ui, texts.spell_languages, "", &current, 230.0, || {
            let clear: Change = Rc::new(|s: &mut Settings| s.spelling_languages.clear());
            let mut entries = vec![
                Entry::new(texts.theme_system, Choice::Settings(clear)).checked(chosen.is_empty()),
                Entry::Separator,
            ];
            entries.extend(platform::spelling_languages().into_iter().map(|language| {
                let is_on = chosen.contains(&language);
                let name = language.clone();
                let change: Change = Rc::new(move |settings: &mut Settings| {
                    let list = &mut settings.spelling_languages;
                    if is_on {
                        list.retain(|other| *other != language);
                    } else {
                        list.push(language.clone());
                    }
                });
                Entry::new(name, Choice::Settings(change)).checked(is_on)
            }));
            entries
        });
    }

    fn files(&mut self, ui: &mut Ui) {
        let texts = text();
        self.switch(ui, texts.trim, "", |s| &mut s.trim_trailing);
        self.switch(ui, texts.final_break, "", |s| &mut s.final_line_break);
        let encodings = Encoding::ALL.map(|encoding| (encoding, encoding.name().to_owned()));
        let current = self.app.settings.new_encoding;
        let entries = choices(&encodings, current, |s, encoding| s.new_encoding = encoding);
        self.dropdown(ui, texts.new_encoding, "", entries);
        let endings = LineEnding::ALL.map(|ending| (ending, ending.name().to_owned()));
        let current = self.app.settings.new_line_ending;
        let entries = choices(&endings, current, |s, ending| s.new_line_ending = ending);
        self.dropdown(ui, texts.new_endings, "", entries);
    }

    /// A switch for something that is not in the settings file. Returns what the user wants.
    fn system_switch(&self, ui: &mut Ui, name: &str, hint: &str, mut on: bool) -> Option<bool> {
        let place = self.card(ui, name, hint, 40.0);
        let place = Rect::from_center_size(place.center(), vec2(40.0, 20.0));
        let response = widgets::at(ui, place, name, |ui| {
            widgets::switch(ui, &self.app.theme, &mut on)
        });
        response.changed().then_some(on)
    }

    fn file_types(&mut self, ui: &mut Ui, page: &mut Page) {
        let types = page.file_types.get_or_insert_with(FileTypes::read);
        let Some(installed) = types.installed else {
            return;
        };
        let texts = text();
        let (file_types_hint, edit_menu_hint) = if installed.all_users {
            (texts.file_types_hint_all, texts.edit_menu_hint_all)
        } else {
            (texts.file_types_hint, texts.edit_menu_hint)
        };
        let hint = types.problem.as_deref().unwrap_or(file_types_hint);
        let offered = self.system_switch(ui, texts.file_types, hint, installed.offered);
        let edit_menu =
            self.system_switch(ui, texts.edit_menu, edit_menu_hint, installed.edit_menu);
        #[cfg(windows)]
        {
            use crate::setup::{Change, change_file_types};
            let change = offered.map(Change::OpenWith);
            if let Some(change) = change.or(edit_menu.map(Change::EditMenu))
                && !types.is_changing
            {
                types.is_changing = true;
                super::files::spawn(&self.app.jobs, &self.app.context, move |send| {
                    let result = change_file_types(installed.all_users, change);
                    send(super::Job::FileTypes(result));
                });
            }
        }
        #[cfg(not(windows))]
        let _ = (offered, edit_menu);
        if !installed.offered {
            return;
        }
        let label = texts.choose;
        let width = widgets::text_width(ui, label, body()) + 24.0;
        let place = self.card(ui, texts.default_apps, texts.default_apps_hint, width);
        let place = Rect::from_center_size(place.center(), vec2(width, 30.0));
        let clicked = widgets::at(ui, place, texts.default_apps, |ui| {
            widgets::button(ui, &self.app.theme, label).clicked()
        });
        #[cfg(windows)]
        if clicked {
            platform::open_default_apps(installed.all_users);
        }
        #[cfg(not(windows))]
        let _ = clicked;
    }

    fn application(&mut self, ui: &mut Ui, page: &mut Page) {
        let texts = text();
        self.switch(ui, texts.restore_session, texts.restore_session_hint, |s| {
            &mut s.restore_session
        });
        if cfg!(windows) {
            self.switch(ui, texts.one_window, "", |s| &mut s.one_window);
            self.switch(ui, texts.background, texts.background_hint, |s| {
                &mut s.background
            });
        }
        self.file_types(ui, page);
        self.switch(ui, texts.updates, texts.updates_hint, |s| {
            &mut s.check_updates
        });
        if let Some(file) = settings::file() {
            let label = texts.show_in_folder;
            let width = widgets::text_width(ui, label, body()) + 24.0;
            let place = self.card(ui, texts.settings_file, &file.display().to_string(), width);
            let place = Rect::from_center_size(place.center(), vec2(width, 30.0));
            widgets::at(ui, place, label, |ui| {
                if widgets::button(ui, &self.app.theme, label).clicked() {
                    if !file.exists() {
                        let _ = self.app.settings.save();
                    }
                    self.app.commands.push(Command::ShowInFolder(file.clone()));
                }
            });
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui, page: &mut Page) {
        let texts = text();
        let width = ui.available_width().min(360.0);
        let theme = self.app.theme.clone();
        let id = Id::unique("filter shortcuts");
        widgets::text_field(ui, &theme, id, &mut page.filter, texts.find, width);
        ui.add_space(6.0);
        if let Some(action) = page.recording {
            self.record(ui, page, action);
        }
        let filter = page.filter.to_lowercase();
        for action in Action::ALL.iter().copied() {
            let name = i18n::plain(i18n::action(action));
            let keys = self.app.settings.shortcuts.of(action).to_vec();
            let names: Vec<String> = keys.iter().map(|key| i18n::shortcut(*key)).collect();
            let label = if page.recording == Some(action) {
                texts.press_keys.to_owned()
            } else if names.is_empty() {
                texts.no_shortcut.to_owned()
            } else {
                names.join(",  ")
            };
            let is_wanted =
                name.to_lowercase().contains(&filter) || label.to_lowercase().contains(&filter);
            if !is_wanted {
                continue;
            }
            let place = self.card(ui, &name, &label, 236.0);
            let place = Rect::from_center_size(place.center(), vec2(236.0, 30.0));
            widgets::at(ui, place, action, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, &theme, texts.change).clicked() {
                        page.recording = Some(action);
                        ui.memory_mut(egui::Memory::stop_text_input);
                    }
                    let default = Shortcuts::default_for(action);
                    if keys != default {
                        if widgets::button(ui, &theme, texts.default_value).clicked() {
                            self.change(move |settings| {
                                let keys = Shortcuts::default_for(action);
                                settings.shortcuts.set(action, keys);
                            });
                        }
                    } else if !keys.is_empty()
                        && widgets::button(ui, &theme, texts.remove).clicked()
                    {
                        self.change(move |settings| settings.shortcuts.set(action, Vec::new()));
                    }
                });
            });
        }
    }

    /// Takes the next keys that can be a shortcut.
    fn record(&mut self, ui: &Ui, page: &mut Page, action: Action) {
        let pressed = ui.input_mut(|input| {
            let mut found = None;
            input.events.retain(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    found = found.or(Some(Shortcut::new(*key, *modifiers)));
                    false
                }
                _ => true,
            });
            found
        });
        match pressed {
            Some(Shortcut {
                key: Key::Escape, ..
            }) => page.recording = None,
            Some(keys) if keys.is_sensible() => {
                page.recording = None;
                self.change(move |settings| settings.shortcuts.set(action, vec![keys]));
            }
            _ => {}
        }
    }
}
