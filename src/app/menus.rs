//! What the menus contain and what their entries do.

use std::{path::PathBuf, rc::Rc};

use egui::{Id, Order, Rect, Sense, Ui};

use super::{App, Target};
use crate::{
    actions::Action,
    i18n::{self, fill, text},
    platform::Command,
    settings::{Settings, default_toolbar},
    text::encoding::{Encoding, LineEnding},
    ui::{
        icons::Icon,
        menu::{self, Entry, Outcome, Path},
    },
};

#[derive(Clone)]
pub enum Choice {
    Run(Action),
    Open(PathBuf),
    ClearRecent,
    OpenWith(Encoding),
    ReadAs(Encoding),
    SaveAs(Encoding),
    LineEnding(LineEnding),
    /// Empty for plain text, `None` for the one that fits to the name.
    Language(Option<String>),
    IndentWithTabs(bool),
    IndentWidth(usize),
    ToolbarButton(Action),
    ToolbarReset,
    Replace(String),
    AddWord(String),
    Settings(Rc<dyn Fn(&mut Settings)>),
    CheckUpdates,
    ProjectPage,
}

pub type Menu = Vec<Entry<Choice>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Bar(usize),
    Context,
    Tab,
    Toolbar,
    Status,
    Setting,
}

pub struct OpenMenu {
    pub kind: MenuKind,
    anchor: Rect,
    entries: Menu,
    pub path: Path,
}

impl OpenMenu {
    pub fn new(kind: MenuKind, anchor: Rect, entries: Menu, keyboard: bool) -> Self {
        Self {
            kind,
            anchor,
            entries,
            path: Path::new(keyboard),
        }
    }
}

pub fn action_icon(action: Action) -> Option<Icon> {
    Some(match action {
        Action::New => Icon::New,
        Action::NewWindow => Icon::Window,
        Action::Open => Icon::Open,
        Action::Save => Icon::Save,
        Action::SaveAs => Icon::Pen,
        Action::SaveAll => Icon::SaveAll,
        Action::Reload => Icon::Reload,
        Action::Print => Icon::Print,
        Action::ShowInFolder => Icon::Folder,
        Action::CloseTab => Icon::Close,
        Action::Undo => Icon::Undo,
        Action::Redo => Icon::Redo,
        Action::Cut => Icon::Cut,
        Action::Copy => Icon::Copy,
        Action::Paste => Icon::Paste,
        Action::Find => Icon::Find,
        Action::Replace => Icon::Replace,
        Action::FindNext => Icon::ArrowDown,
        Action::FindPrevious => Icon::ArrowUp,
        Action::Indent => Icon::Indent,
        Action::Outdent => Icon::Outdent,
        Action::ToggleComment => Icon::Comment,
        Action::SortLines => Icon::Sort,
        Action::ToggleBookmark => Icon::Bookmark,
        Action::ToggleWrap => Icon::Wrap,
        Action::ToggleLineNumbers => Icon::Numbers,
        Action::ToggleWhitespace => Icon::Whitespace,
        Action::Preview => Icon::Preview,
        Action::ZoomIn => Icon::ZoomIn,
        Action::ZoomOut => Icon::ZoomOut,
        Action::FullScreen => Icon::FullScreen,
        Action::AlwaysOnTop => Icon::Pin,
        Action::SpellCheck => Icon::Spelling,
        Action::Settings => Icon::Settings,
        Action::About => Icon::Info,
        _ => return None,
    })
}

/// The actions that can be in the toolbar, in the order of the menu that chooses them.
const TOOLBAR_ACTIONS: &[Option<Action>] = &[
    Some(Action::New),
    Some(Action::Open),
    Some(Action::Save),
    Some(Action::SaveAs),
    Some(Action::SaveAll),
    Some(Action::Reload),
    Some(Action::Print),
    None,
    Some(Action::Undo),
    Some(Action::Redo),
    None,
    Some(Action::Cut),
    Some(Action::Copy),
    Some(Action::Paste),
    None,
    Some(Action::Find),
    Some(Action::Replace),
    None,
    Some(Action::Indent),
    Some(Action::Outdent),
    Some(Action::ToggleComment),
    Some(Action::ToggleBookmark),
    None,
    Some(Action::ToggleWrap),
    Some(Action::ToggleLineNumbers),
    Some(Action::ToggleWhitespace),
    Some(Action::Preview),
    Some(Action::ZoomIn),
    Some(Action::ZoomOut),
    Some(Action::SpellCheck),
    Some(Action::AlwaysOnTop),
];

impl App {
    fn entry(&self, action: Action) -> Entry<Choice> {
        let keys = self.settings.shortcuts.of(action).first();
        let is_on = self.is_on(action);
        Entry::new(i18n::action(action), Choice::Run(action))
            .shortcut(keys.map(|keys| i18n::shortcut(*keys)).unwrap_or_default())
            .icon(action_icon(action))
            .checked(is_on)
            .enabled(self.is_enabled(action))
    }

    pub(super) fn list(&self, actions: &[Action]) -> Menu {
        actions.iter().map(|action| self.entry(*action)).collect()
    }

    pub(super) fn bar_names(&self) -> [&'static str; 5] {
        let texts = text();
        [texts.file, texts.edit, texts.view, texts.tools, texts.help]
    }

    pub(super) fn bar_menu(&self, index: usize) -> Menu {
        match index {
            0 => self.file_menu(),
            1 => self.edit_menu(),
            2 => self.view_menu(),
            3 => self.tools_menu(),
            _ => vec![
                Entry::new(text().check_now_menu, Choice::CheckUpdates),
                Entry::new(text().project_page_menu, Choice::ProjectPage),
                Entry::Separator,
                self.entry(Action::About),
            ],
        }
    }

    fn file_menu(&self) -> Menu {
        let texts = text();
        let mut recent: Menu = self
            .memory
            .recent
            .iter()
            .map(|path| {
                let text = shorten(&path.display().to_string()).replace('&', "＆");
                Entry::new(text, Choice::Open(path.clone()))
            })
            .collect();
        if recent.is_empty() {
            recent.push(Entry::new(texts.no_recent, Choice::ClearRecent).enabled(false));
        } else {
            recent.push(Entry::Separator);
            recent.push(Entry::new(texts.clear_recent, Choice::ClearRecent));
        }
        let encodings = self
            .encoding_choices()
            .map(|encoding| Entry::new(encoding.name(), Choice::OpenWith(encoding)));
        let mut menu = self.list(&[Action::New, Action::NewWindow, Action::Open]);
        menu.push(Entry::menu(texts.recent, recent));
        menu.push(Entry::menu(texts.open_with, encodings.collect()));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[
            Action::Save,
            Action::SaveAs,
            Action::SaveAll,
            Action::Reload,
        ]));
        menu.push(Entry::Separator);
        menu.push(self.entry(Action::Print));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[Action::CopyPath, Action::ShowInFolder]));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[Action::CloseTab, Action::CloseOthers, Action::ReopenTab]));
        menu.push(Entry::Separator);
        menu.push(self.entry(Action::Quit));
        menu
    }

    fn edit_menu(&self) -> Menu {
        let texts = text();
        let mut menu = self.list(&[Action::Undo, Action::Redo]);
        menu.push(Entry::Separator);
        menu.extend(self.list(&[
            Action::Cut,
            Action::Copy,
            Action::Paste,
            Action::PasteMarkdown,
            Action::SelectAll,
        ]));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[
            Action::Find,
            Action::Replace,
            Action::FindNext,
            Action::FindPrevious,
            Action::GoToLine,
        ]));
        menu.push(Entry::Separator);
        menu.push(Entry::menu(
            texts.selection,
            self.list(&[
                Action::AddNextOccurrence,
                Action::SelectOccurrences,
                Action::AddCaretAbove,
                Action::AddCaretBelow,
                Action::SelectLine,
                Action::GoToBracket,
            ]),
        ));
        let mut lines = self.list(&[
            Action::DuplicateLines,
            Action::DeleteLines,
            Action::MoveLinesUp,
            Action::MoveLinesDown,
            Action::JoinLines,
        ]);
        lines.push(Entry::Separator);
        lines.extend(self.list(&[Action::Indent, Action::Outdent]));
        lines.push(Entry::Separator);
        lines.extend(self.list(&[
            Action::SortLines,
            Action::SortLinesDescending,
            Action::RemoveDuplicateLines,
            Action::RemoveEmptyLines,
            Action::TrimTrailing,
        ]));
        menu.push(Entry::menu(texts.lines, lines));
        let cases = [Action::Uppercase, Action::Lowercase, Action::Capitalize];
        menu.push(Entry::menu(texts.letter_case, self.list(&cases)));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[
            Action::CompleteWord,
            Action::InsertDateTime,
            Action::ReadOnly,
        ]));
        menu
    }

    fn view_menu(&self) -> Menu {
        let texts = text();
        let mut menu = self.list(&[
            Action::ToggleWrap,
            Action::ToggleLineNumbers,
            Action::ToggleWhitespace,
        ]);
        menu.push(Entry::Separator);
        menu.push(self.entry(Action::Preview));
        menu.push(Entry::Separator);
        let folding = [Action::ToggleFold, Action::FoldAll, Action::UnfoldAll];
        menu.push(Entry::menu(texts.folding, self.list(&folding)));
        menu.push(Entry::menu(
            texts.bookmarks,
            self.list(&[
                Action::ToggleBookmark,
                Action::NextBookmark,
                Action::PreviousBookmark,
                Action::ClearBookmarks,
            ]),
        ));
        let zoom = [Action::ZoomIn, Action::ZoomOut, Action::ZoomReset];
        menu.push(Entry::menu(texts.zoom, self.list(&zoom)));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[
            Action::ToggleToolbar,
            Action::ToggleStatusBar,
            Action::FullScreen,
            Action::AlwaysOnTop,
        ]));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[Action::NextTab, Action::PreviousTab]));
        menu
    }

    fn tools_menu(&self) -> Menu {
        let texts = text();
        let mut menu = vec![
            Entry::menu(texts.language, self.language_menu()),
            Entry::menu(texts.encoding, self.encoding_menu()),
            Entry::menu(texts.line_endings, self.line_ending_menu()),
            Entry::menu(texts.indentation, self.indentation_menu()),
            Entry::Separator,
        ];
        menu.extend(self.list(&[
            Action::ToggleComment,
            Action::SpellCheck,
            Action::Statistics,
        ]));
        menu.push(Entry::Separator);
        menu.push(self.entry(Action::Settings));
        menu
    }

    pub(super) fn language_menu(&self) -> Menu {
        let tab = self.tab();
        let current = tab.editor.language().map(|language| language.name.as_str());
        let by_hand = tab.language.is_some();
        let plain = Choice::Language(Some(String::new()));
        let mut menu = vec![
            Entry::new(text().automatic, Choice::Language(None)).checked(!by_hand),
            Entry::Separator,
            Entry::new(text().plain_text, plain).checked(by_hand && current.is_none()),
        ];
        menu.extend(self.languages().names().into_iter().map(|name| {
            Entry::new(name, Choice::Language(Some(name.to_owned()))).checked(current == Some(name))
        }));
        menu
    }

    pub(super) fn encoding_menu(&self) -> Menu {
        let tab = self.tab();
        let read = self
            .encoding_choices()
            .map(|encoding| Entry::new(encoding.name(), Choice::ReadAs(encoding)));
        let mut menu = Vec::new();
        if tab.stamp.is_some() {
            menu.push(Entry::menu(text().read_as, read.collect()));
            menu.push(Entry::Separator);
        }
        menu.extend(self.encoding_choices().map(|encoding| {
            Entry::new(encoding.name(), Choice::SaveAs(encoding)).checked(encoding == tab.encoding)
        }));
        menu
    }

    pub(super) fn line_ending_menu(&self) -> Menu {
        let current = self.tab().line_ending;
        LineEnding::ALL
            .into_iter()
            .map(|ending| {
                let system = match ending {
                    LineEnding::CrLf => "Windows",
                    LineEnding::Lf => "Linux, macOS",
                    LineEnding::Cr => "Mac OS 9",
                };
                Entry::new(
                    format!("{} ({system})", ending.name()),
                    Choice::LineEnding(ending),
                )
                .checked(ending == current)
            })
            .collect()
    }

    pub(super) fn indentation_menu(&self) -> Menu {
        let options = &self.tab().editor.options;
        let tabs = options.indent_with_tabs;
        let width = if tabs {
            options.tab_width
        } else {
            options.indent_width
        };
        let mut menu = vec![
            Entry::new(text().use_spaces, Choice::IndentWithTabs(false)).checked(!tabs),
            Entry::new(text().use_tabs, Choice::IndentWithTabs(true)).checked(tabs),
            Entry::Separator,
        ];
        menu.extend([2, 3, 4, 8].map(|number| {
            Entry::new(fill(text().width, &[&number]), Choice::IndentWidth(number))
                .checked(number == width)
        }));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[Action::TabsToSpaces, Action::SpacesToTabs]));
        menu
    }

    pub(super) fn context_menu(&mut self) -> Menu {
        let mut menu = Vec::new();
        if self.settings.spelling
            && let Some(word) = self.misspelled_word()
        {
            let suggestions = self.spelling.suggestions(&word);
            if suggestions.is_empty() {
                let nothing = Choice::Replace(String::new());
                menu.push(Entry::new(text().no_suggestions, nothing).enabled(false));
            }
            menu.extend(suggestions.into_iter().map(|suggestion| {
                let choice = Choice::Replace(suggestion.clone());
                Entry::new(suggestion, choice)
            }));
            menu.push(Entry::new(text().add_word, Choice::AddWord(word)));
            menu.push(Entry::Separator);
        }
        menu.extend(self.list(&[Action::Undo, Action::Redo]));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[
            Action::Cut,
            Action::Copy,
            Action::Paste,
            Action::PasteMarkdown,
            Action::SelectAll,
        ]));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[Action::ToggleComment, Action::ToggleBookmark]));
        menu
    }

    pub(super) fn tab_menu(&self) -> Menu {
        let mut menu = self.list(&[Action::CloseTab, Action::CloseOthers, Action::ReopenTab]);
        menu.push(Entry::Separator);
        menu.extend(self.list(&[Action::Save, Action::Reload]));
        menu.push(Entry::Separator);
        menu.extend(self.list(&[Action::CopyPath, Action::ShowInFolder, Action::ReadOnly]));
        menu
    }

    pub(super) fn toolbar_menu(&self) -> Menu {
        let buttons = &self.settings.toolbar_buttons;
        let mut menu: Menu = TOOLBAR_ACTIONS
            .iter()
            .map(|action| match action {
                Some(action) => Entry::new(
                    i18n::plain(i18n::action(*action)),
                    Choice::ToolbarButton(*action),
                )
                .checked(buttons.contains(&Some(*action))),
                None => Entry::Separator,
            })
            .collect();
        menu.push(Entry::Separator);
        menu.push(Entry::new(text().reset, Choice::ToolbarReset));
        menu
    }

    pub(super) fn open_bar_menu(&mut self, index: usize, keyboard: bool) {
        let Some(anchor) = self.bar_anchors.get(index).copied() else {
            return;
        };
        self.bar_entry = None;
        self.completion = None;
        let entries = self.bar_menu(index);
        self.menu = Some(OpenMenu::new(
            MenuKind::Bar(index),
            anchor.expand2(egui::vec2(0.0, 2.0)),
            entries,
            keyboard,
        ));
        self.context.request_repaint();
    }

    /// Alt together with the underlined letter.
    pub(super) fn open_bar_menu_by_letter(&mut self, key: &str) {
        let index = self.bar_names().iter().position(|name| {
            let letter = name
                .split_once('&')
                .and_then(|(_, rest)| rest.chars().next());
            letter.is_some_and(|letter| key.eq_ignore_ascii_case(&letter.to_string()))
        });
        if let Some(index) = index {
            self.open_bar_menu(index, true);
        }
    }

    /// The keyboard in the menu bar, while no menu is open.
    fn bar_keys(&mut self, ui: &Ui) {
        let Some(entry) = self.bar_entry else { return };
        let count = self.bar_names().len();
        let events = ui.input_mut(|input| {
            let events = input.events.clone();
            input
                .events
                .retain(|event| !matches!(event, egui::Event::Key { .. } | egui::Event::Text(_)));
            events
        });
        for event in events {
            match event {
                egui::Event::Key {
                    key, pressed: true, ..
                } => match key {
                    egui::Key::ArrowLeft => self.bar_entry = Some((entry + count - 1) % count),
                    egui::Key::ArrowRight => self.bar_entry = Some((entry + 1) % count),
                    egui::Key::ArrowDown | egui::Key::Enter | egui::Key::Space => {
                        self.open_bar_menu(entry, true);
                    }
                    egui::Key::Escape => self.bar_entry = None,
                    _ => {
                        self.bar_entry = None;
                        self.open_bar_menu_by_letter(key.name());
                    }
                },
                egui::Event::PointerButton { .. } => self.bar_entry = None,
                _ => {}
            }
        }
    }

    /// With an open menu, the mouse opens the others by moving over their names.
    fn switch_bar_menu(&mut self, ui: &Ui) {
        let Some(MenuKind::Bar(open)) = self.menu.as_ref().map(|menu| menu.kind) else {
            return;
        };
        // A click decides for itself. A resting mouse must not undo what the keyboard did.
        let (pos, pressed) =
            ui.input(|input| (input.pointer.hover_pos(), input.pointer.any_pressed()));
        if pressed || !menu::pointer_moved(ui.ctx()) {
            return;
        }
        let below = |pos| self.bar_anchors.iter().position(|name| name.contains(pos));
        if let Some(index) = pos.and_then(below)
            && index != open
        {
            self.open_bar_menu(index, false);
        }
    }

    pub(super) fn show_menu(&mut self, ui: &Ui) {
        self.bar_keys(ui);
        self.switch_bar_menu(ui);
        let Some(mut open) = self.menu.take() else {
            return;
        };
        // Nothing below the menu gets the mouse.
        let blocker = Id::unique("below the menu");
        egui::Area::new(blocker)
            .order(Order::Middle)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ui.ctx(), |ui| {
                let screen = ui.ctx().content_rect();
                ui.allocate_rect(screen, Sense::click_and_drag());
            });
        let id = Id::unique("menu");
        let outcome = menu::show(
            ui.ctx(),
            &self.theme,
            id,
            open.anchor,
            &open.entries,
            &mut open.path,
        );
        let bar = match open.kind {
            MenuKind::Bar(index) => Some(index),
            _ => None,
        };
        match outcome {
            Outcome::Open => self.menu = Some(open),
            Outcome::Closed => {
                self.closed_bar_menu = bar;
                self.focus_editor = true;
                ui.ctx().request_repaint();
            }
            Outcome::Chosen(choice) => {
                self.focus_editor = true;
                self.choose(ui, choice);
                ui.ctx().request_repaint();
            }
            Outcome::Left | Outcome::Right => match bar {
                Some(index) => {
                    let count = self.bar_names().len();
                    let step = if matches!(outcome, Outcome::Left) {
                        count - 1
                    } else {
                        1
                    };
                    self.open_bar_menu((index + step) % count, true);
                }
                None => self.menu = Some(open),
            },
        }
    }

    fn choose(&mut self, ui: &Ui, choice: Choice) {
        let active = self.active;
        match choice {
            Choice::Run(action) => {
                if action != Action::Settings {
                    self.page = None;
                }
                self.run(ui, action);
            }
            Choice::Open(path) => {
                self.page = None;
                self.open_file(&path, Target::Start, None);
            }
            Choice::ClearRecent => self.memory.recent.clear(),
            Choice::OpenWith(encoding) => self.commands.push(Command::ChooseFilesToOpen {
                folder: self.folder(),
                encoding: Some(encoding),
            }),
            Choice::ReadAs(encoding) => {
                if self.tab().is_modified() {
                    self.show_message(text().save_first);
                } else {
                    self.reload(active, Some(encoding));
                }
            }
            Choice::SaveAs(_) | Choice::LineEnding(_) if self.tab().is_protected() => {
                self.show_message(text().binary);
            }
            Choice::SaveAs(encoding) => {
                let tab = self.tab_mut();
                tab.format_changed |= tab.encoding != encoding;
                tab.encoding = encoding;
            }
            Choice::LineEnding(ending) => {
                let tab = self.tab_mut();
                tab.format_changed |= tab.line_ending != ending;
                tab.line_ending = ending;
            }
            Choice::Language(language) => {
                self.tab_mut().language = language;
                self.update_language(active);
            }
            Choice::IndentWithTabs(tabs) => {
                let options = &mut self.tab_mut().editor.options;
                options.indent_with_tabs = tabs;
                if tabs {
                    options.indent_width = options.tab_width;
                }
            }
            Choice::IndentWidth(width) => {
                let options = &mut self.tab_mut().editor.options;
                options.indent_width = width;
                if options.indent_with_tabs {
                    options.tab_width = width;
                }
            }
            Choice::ToolbarButton(action) => {
                self.change_settings(|settings| toggle_button(settings, action));
            }
            Choice::ToolbarReset => {
                self.change_settings(|settings| settings.toolbar_buttons = default_toolbar());
            }
            Choice::Replace(word) => self.tab_mut().editor.replace_word(&word),
            Choice::AddWord(word) => self.spelling.add(&word),
            Choice::Settings(change) => {
                self.focus_editor = false;
                self.change_settings(|settings| change(settings));
            }
            Choice::CheckUpdates => self.check_updates_now(),
            Choice::ProjectPage => {
                let url = env!("CARGO_PKG_REPOSITORY").to_owned();
                self.commands.push(Command::OpenUrl(url));
            }
        }
    }
}

/// A new button goes behind the ones that come before it in the menu.
fn toggle_button(settings: &mut Settings, action: Action) {
    let buttons = &mut settings.toolbar_buttons;
    if let Some(index) = buttons.iter().position(|button| *button == Some(action)) {
        buttons.remove(index);
        // No gaps at the ends and no double ones.
        buttons.dedup_by(|a, b| a.is_none() && b.is_none());
        if buttons.first() == Some(&None) {
            buttons.remove(0);
        }
        if buttons.last() == Some(&None) {
            buttons.pop();
        }
        return;
    }
    let place = TOOLBAR_ACTIONS.iter().position(|a| *a == Some(action));
    let place = place.unwrap_or(TOOLBAR_ACTIONS.len());
    let mut has_gap = false;
    for before in TOOLBAR_ACTIONS[..place].iter().rev() {
        match before {
            None => has_gap = true,
            Some(_) => {
                if let Some(index) = buttons.iter().position(|button| button == before) {
                    let next_group = has_gap;
                    buttons.insert(index + 1, Some(action));
                    if next_group {
                        buttons.insert(index + 1, None);
                    }
                    return;
                }
            }
        }
    }
    buttons.insert(0, Some(action));
}

/// The end of a long path says more than its beginning.
fn shorten(path: &str) -> String {
    const MOST: usize = 70;
    let count = path.chars().count();
    if count <= MOST {
        return path.to_owned();
    }
    let end: String = path.chars().skip(count - MOST + 4).collect();
    let start: String = path.chars().take(3).collect();
    format!("{start}…{end}")
}

/// For the test below.
#[cfg(test)]
fn letters(menu: &Menu) -> Vec<char> {
    menu.iter().filter_map(|entry| entry.mnemonic()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_opens_one_entry() {
        let context = egui::Context::default();
        let app = App::for_test(&context, Settings::default());
        for german in [false, true] {
            i18n::set_german(german);
            let mut problems = Vec::new();
            let mut check = |name: &str, menu: &Menu| {
                let mut seen = Vec::new();
                for letter in letters(menu) {
                    if seen.contains(&letter) {
                        problems.push(format!("{name}: {letter}"));
                    }
                    seen.push(letter);
                }
            };
            for (index, name) in app.bar_names().iter().enumerate() {
                let menu = app.bar_menu(index);
                check(name, &menu);
                for entry in &menu {
                    if let Entry::Menu { text, entries } = entry {
                        check(text, entries);
                    }
                }
            }
            i18n::set_german(false);
            assert!(problems.is_empty(), "german {german}: {problems:?}");
        }
    }

    #[test]
    fn buttons_go_to_their_place() {
        let mut settings = Settings::default();
        toggle_button(&mut settings, Action::Print);
        assert_eq!(settings.toolbar_buttons[3], Some(Action::Print));
        toggle_button(&mut settings, Action::Print);
        assert_eq!(settings.toolbar_buttons, default_toolbar());
        toggle_button(&mut settings, Action::ToggleWrap);
        let end = [None, Some(Action::ToggleWrap)];
        assert!(settings.toolbar_buttons.ends_with(&end));
        toggle_button(&mut settings, Action::ToggleWrap);
        assert_eq!(settings.toolbar_buttons, default_toolbar());
        for action in [Action::Undo, Action::Redo] {
            toggle_button(&mut settings, action);
        }
        let gaps = settings.toolbar_buttons.iter().filter(|b| b.is_none());
        assert_eq!(gaps.count(), 2);
    }

    #[test]
    fn long_paths_keep_their_end() {
        assert_eq!(shorten("short"), "short");
        let long = format!(r"C:\{}\name.txt", "x".repeat(100));
        let short = shorten(&long);
        assert_eq!(short.chars().count(), 70);
        assert!(short.ends_with(r"\name.txt") && short.starts_with(r"C:\…"));
    }
}
