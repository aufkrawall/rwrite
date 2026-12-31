//! The settings and the few things that are remembered between two starts.
//!
//! Both are files with lines of `name = value`. A file `portable.txt` beside the program keeps
//! them in a folder `data` there.

use std::{
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use crate::{
    actions::{Action, Shortcuts},
    platform::{self, FontFile, Placement},
    text::encoding::{Encoding, LineEnding},
    ui::theme::{Scheme, TextColors},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiLanguage {
    #[default]
    System,
    English,
    German,
}

/// Where a new tab goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewTabs {
    /// Right beside the current one.
    #[default]
    Next,
    End,
}

macro_rules! names {
    ($type:ident: $($value:ident $name:literal)*) => {
        impl Value for $type {
            fn read(text: &str) -> Option<Self> {
                match text { $($name => Some(Self::$value),)* _ => None }
            }
            fn write(&self) -> String {
                match self { $(Self::$value => $name),* }.to_owned()
            }
        }
    };
}

/// Something that fits in one line of the file.
trait Value: Sized {
    fn read(text: &str) -> Option<Self>;
    fn write(&self) -> String;
}

names!(Mode: System "system" Light "light" Dark "dark");
names!(NewTabs: Next "next" End "end");
names!(UiLanguage: System "system" English "en" German "de");

impl Value for bool {
    fn read(text: &str) -> Option<Self> {
        match text {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        }
    }
    fn write(&self) -> String {
        if *self { "on" } else { "off" }.to_owned()
    }
}

impl Value for usize {
    fn read(text: &str) -> Option<Self> {
        text.parse().ok()
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl Value for f32 {
    fn read(text: &str) -> Option<Self> {
        text.parse().ok().filter(|value: &f32| value.is_finite())
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl Value for String {
    fn read(text: &str) -> Option<Self> {
        Some(text.to_owned())
    }
    fn write(&self) -> String {
        self.clone()
    }
}

impl Value for Scheme {
    fn read(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scheme| scheme.id() == text)
    }
    fn write(&self) -> String {
        self.id().to_owned()
    }
}

impl Value for Encoding {
    fn read(text: &str) -> Option<Self> {
        Self::from_name(text)
    }
    fn write(&self) -> String {
        self.name().to_owned()
    }
}

impl Value for LineEnding {
    fn read(text: &str) -> Option<Self> {
        Self::from_name(text)
    }
    fn write(&self) -> String {
        self.name().to_owned()
    }
}

/// The chosen font: its name, and where it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorFont {
    pub name: String,
    pub file: FontFile,
}

impl Value for Option<EditorFont> {
    fn read(text: &str) -> Option<Self> {
        if text.is_empty() {
            return Some(None);
        }
        let mut parts = text.splitn(3, '|').map(str::trim);
        let name = parts.next()?.to_owned();
        let index = parts.next()?.parse().ok()?;
        let path = PathBuf::from(parts.next()?);
        let file = FontFile { path, index };
        Some(Some(EditorFont { name, file }))
    }
    fn write(&self) -> String {
        self.as_ref().map_or(String::new(), |font| {
            let path = font.file.path.display();
            format!("{} | {} | {path}", font.name, font.file.index)
        })
    }
}

/// A list of actions, with `None` as a gap between them.
impl Value for Vec<Option<Action>> {
    fn read(text: &str) -> Option<Self> {
        let words = text.split_whitespace();
        Some(
            words
                .filter_map(|word| match word {
                    "|" => Some(None),
                    id => Action::from_id(id).map(Some),
                })
                .collect(),
        )
    }
    fn write(&self) -> String {
        let words: Vec<&str> = self.iter().map(|a| a.map_or("|", Action::id)).collect();
        words.join(" ")
    }
}

impl Value for Vec<String> {
    fn read(text: &str) -> Option<Self> {
        Some(text.split_whitespace().map(str::to_owned).collect())
    }
    fn write(&self) -> String {
        self.join(" ")
    }
}

macro_rules! settings {
    ($($(#[$doc:meta])* $field:ident: $type:ty = $default:expr, $name:literal;)*) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings {
            $($(#[$doc])* pub $field: $type,)*
            pub shortcuts: Shortcuts,
        }

        impl Default for Settings {
            fn default() -> Self {
                Self { $($field: $default,)* shortcuts: Shortcuts::default() }
            }
        }

        impl Settings {
            fn read(&mut self, name: &str, value: &str) {
                match name {
                    $($name => if let Some(value) = Value::read(value) { self.$field = value; },)*
                    _ => {}
                }
            }

            /// The names and values that differ from the defaults.
            fn changed(&self) -> Vec<(&'static str, String)> {
                let default = Self::default();
                let mut result = Vec::new();
                $(if self.$field != default.$field {
                    result.push(($name, self.$field.write()));
                })*
                result
            }
        }
    };
}

settings! {
    ui_language: UiLanguage = UiLanguage::System, "language";
    mode: Mode = Mode::System, "theme";
    scheme: Scheme = Scheme::Standard, "colors";
    /// In percent of what the colors have.
    background_brightness: f32 = 100.0, "background-brightness";
    text_contrast: f32 = 100.0, "text-contrast";
    /// The material of Windows 11 behind the bars at the top.
    mica: bool = true, "mica";
    /// Tabs in the title bar.
    compact: bool = false, "compact";
    toolbar: bool = true, "toolbar";
    toolbar_buttons: Vec<Option<Action>> = default_toolbar(), "toolbar-buttons";
    /// In percent.
    toolbar_size: f32 = 125.0, "toolbar-size";
    status_bar: bool = true, "status-bar";
    always_show_tabs: bool = false, "always-show-tabs";
    new_tabs: NewTabs = NewTabs::Next, "new-tabs";

    font: Option<EditorFont> = None, "font";
    /// In printer's points.
    font_size: f32 = 12.0, "font-size";
    line_spacing: f32 = 1.2, "line-spacing";
    wrap: bool = true, "word-wrap";
    line_numbers: bool = true, "line-numbers";
    whitespace: bool = false, "show-whitespace";
    indent_guides: bool = true, "indentation-guides";
    highlight_line: bool = true, "highlight-line";
    highlight_occurrences: bool = true, "highlight-occurrences";
    fold_marks: bool = true, "folding-arrows";
    change_marks: bool = true, "mark-changes";
    /// A small picture of the text as the scroll bar.
    minimap: bool = true, "minimap";
    scroll_past_end: bool = false, "scroll-past-end";
    smooth_scrolling: bool = true, "smooth-scrolling";
    /// A line at this column, or 0.
    ruler: usize = 0, "ruler";

    tab_width: usize = 4, "tab-width";
    indent_width: usize = 4, "indentation-width";
    indent_with_tabs: bool = false, "indent-with-tabs";
    detect_indentation: bool = true, "detect-indentation";
    auto_indent: bool = true, "auto-indent";
    auto_close: bool = false, "auto-close-brackets";
    spelling: bool = false, "spell-check";
    /// Such as `de-DE`. Empty means those of the system.
    spelling_languages: Vec<String> = Vec::new(), "spell-check-languages";

    trim_trailing: bool = false, "trim-trailing-spaces";
    final_line_break: bool = false, "final-line-break";
    new_encoding: Encoding = Encoding::Utf8, "new-file-encoding";
    new_line_ending: LineEnding = if cfg!(windows) { LineEnding::CrLf } else { LineEnding::Lf }, "new-file-line-ending";

    restore_session: bool = false, "restore-session";
    one_window: bool = true, "one-window";
    background: bool = false, "stay-in-background";
    check_updates: bool = true, "check-for-updates";
}

pub fn default_toolbar() -> Vec<Option<Action>> {
    use Action::*;
    [
        &[New, Open, Save][..],
        &[Undo, Redo],
        &[Cut, Copy, Paste],
        &[Find, Replace],
    ]
    .map(|group| group.iter().copied().map(Some).collect::<Vec<_>>())
    .join(&None)
}

/// Beside the program, if it is the portable one.
fn portable_folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            // Tests must not touch the files of the user.
            #[cfg(test)]
            return Some(std::env::temp_dir().join(format!("rwrite-data-{}", std::process::id())));
            #[cfg(not(test))]
            portable_beside_program()
        })
        .as_deref()
}

#[cfg(not(test))]
fn portable_beside_program() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let folder = program.parent()?;
    let is_portable = folder.join("portable.txt").exists();
    is_portable.then(|| folder.join("data"))
}

/// For files that belong to the user.
pub fn config_folder() -> Option<PathBuf> {
    portable_folder()
        .map(Path::to_owned)
        .or_else(platform::config_folder)
}

/// For files that belong to this computer.
pub fn state_folder() -> Option<PathBuf> {
    portable_folder()
        .map(Path::to_owned)
        .or_else(platform::state_folder)
}

pub fn file() -> Option<PathBuf> {
    Some(config_folder()?.join("settings.ini"))
}

fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with(['#', ';']))
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.trim(), value.trim()))
}

/// The old file stays complete if something goes wrong.
pub fn write_file(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&new, text)?;
    fs::rename(&new, path).inspect_err(|_| {
        let _ = fs::remove_file(&new);
    })
}

impl Settings {
    pub fn load() -> Self {
        let text = file().and_then(|path| fs::read_to_string(path).ok());
        Self::parse(&text.unwrap_or_default())
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (name, value) in lines(text) {
            let action = name.strip_prefix("shortcut.").and_then(Action::from_id);
            if let Some(action) = action {
                settings.shortcuts.read(action, value);
            } else {
                settings.read(name, value);
            }
        }
        settings.font_size = settings.font_size.clamp(5.0, 72.0);
        settings.background_brightness = settings.background_brightness.clamp(0.0, 200.0);
        settings.text_contrast = settings.text_contrast.clamp(50.0, 200.0);
        settings.toolbar_size = settings.toolbar_size.clamp(50.0, 200.0);
        settings.line_spacing = settings.line_spacing.clamp(0.8, 3.0);
        settings.tab_width = settings.tab_width.clamp(1, 16);
        settings.indent_width = settings.indent_width.clamp(1, 16);
        settings.ruler = settings.ruler.min(1000);
        settings
    }

    pub fn text_colors(&self) -> TextColors {
        TextColors {
            scheme: self.scheme,
            brightness: self.background_brightness,
            contrast: self.text_contrast,
        }
    }

    fn to_text(&self) -> String {
        let mut text = String::from(
            "# Settings of rWrite. Only what differs from the defaults is here.\n\
             # The names are explained in docs/settings.md of the project.\n",
        );
        for (name, value) in self.changed() {
            let _ = writeln!(text, "{name} = {value}");
        }
        for (action, keys) in self.shortcuts.changed() {
            let _ = writeln!(text, "shortcut.{} = {keys}", action.id());
        }
        text
    }

    pub fn save(&self) -> io::Result<()> {
        match file() {
            Some(path) => write_file(&path, &self.to_text()),
            None => Ok(()),
        }
    }
}

/// What the program remembers by itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    pub placement: Option<Placement>,
    /// The last one first.
    pub recent: Vec<PathBuf>,
    /// The last search for a newer version, in seconds since 1970.
    pub update_check: u64,
    /// The newer version that was found, and the one that the user does not want to see.
    pub update_found: String,
    pub update_dismissed: String,
    pub zoom: i32,
}

const MOST_RECENT: usize = 15;

impl Memory {
    fn file() -> Option<PathBuf> {
        Some(state_folder()?.join("state.ini"))
    }

    pub fn load() -> Self {
        let text = Self::file().and_then(|path| fs::read_to_string(path).ok());
        Self::parse(&text.unwrap_or_default())
    }

    fn parse(text: &str) -> Self {
        let mut memory = Self::default();
        for (name, value) in lines(text) {
            match name {
                "window" => {
                    let numbers: Vec<i32> = value
                        .split_whitespace()
                        .filter_map(|number| number.parse().ok())
                        .collect();
                    if let [x, y, width, height, maximized] = numbers[..]
                        && 100 < width
                        && 100 < height
                    {
                        memory.placement = Some(Placement {
                            x,
                            y,
                            width,
                            height,
                            maximized: maximized != 0,
                        });
                    }
                }
                "recent" if memory.recent.len() < MOST_RECENT => memory.recent.push(value.into()),
                "update-check" => memory.update_check = value.parse().unwrap_or(0),
                "update-found" => value.clone_into(&mut memory.update_found),
                "update-dismissed" => value.clone_into(&mut memory.update_dismissed),
                "zoom" => memory.zoom = value.parse().unwrap_or(0).clamp(-10, 40),
                _ => {}
            }
        }
        memory
    }

    fn to_text(&self) -> String {
        let mut text = String::new();
        if let Some(p) = self.placement {
            let maximized = i32::from(p.maximized);
            let _ = writeln!(
                text,
                "window = {} {} {} {} {maximized}",
                p.x, p.y, p.width, p.height
            );
        }
        for path in &self.recent {
            let _ = writeln!(text, "recent = {}", path.display());
        }
        let _ = writeln!(text, "update-check = {}", self.update_check);
        let _ = writeln!(text, "update-found = {}", self.update_found);
        let _ = writeln!(text, "update-dismissed = {}", self.update_dismissed);
        let _ = writeln!(text, "zoom = {}", self.zoom);
        text
    }

    pub fn save(&self) {
        if let Some(path) = Self::file() {
            // Nothing important, and nobody could do anything about it.
            let _ = write_file(&path, &self.to_text());
        }
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|other| other != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MOST_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_being_written() {
        assert_eq!(Settings::default().to_text().lines().count(), 2);
        let mut settings = Settings {
            mode: Mode::Dark,
            font: Some(EditorFont {
                name: "Cascadia Mono".into(),
                file: FontFile {
                    path: r"C:\Windows\Fonts\a = b.ttf".into(),
                    index: 1,
                },
            }),
            font_size: 12.5,
            toolbar_size: 80.0,
            background_brightness: 130.0,
            text_contrast: 90.0,
            wrap: false,
            new_tabs: NewTabs::End,
            toolbar_buttons: vec![Some(Action::Save), None, Some(Action::Undo)],
            new_encoding: Encoding::ALL[6],
            new_line_ending: LineEnding::Cr,
            spelling_languages: vec!["de-DE".into(), "en-US".into()],
            ..Settings::default()
        };
        let keys = Shortcuts::default_for(Action::Open);
        settings.shortcuts.set(Action::Save, keys);
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn nonsense_is_ignored() {
        let text = "word-wrap = maybe\nnothing\n# tab-width = 2\nfont-size = 1000\ntoolbar-size = 7\ntab-width = 0\n\
                    toolbar-buttons = save nonsense | undo\n = \nline-spacing = NaN";
        let settings = Settings::parse(text);
        assert!(settings.wrap);
        assert_eq!(settings.font_size, 72.0);
        assert_eq!(settings.toolbar_size, 50.0);
        assert_eq!(settings.tab_width, 1);
        assert_eq!(settings.line_spacing, 1.2);
        let buttons = [Some(Action::Save), None, Some(Action::Undo)];
        assert_eq!(settings.toolbar_buttons, buttons);
    }

    #[test]
    fn memory_survives_being_written() {
        let mut memory = Memory {
            placement: Some(Placement {
                x: -5,
                y: 6,
                width: 700,
                height: 800,
                maximized: true,
            }),
            update_check: 123,
            zoom: -2,
            ..Memory::default()
        };
        for name in ["a", "b = c", "a"] {
            memory.add_recent(Path::new(name));
        }
        assert_eq!(memory.recent, [Path::new("a"), Path::new("b = c")]);
        assert_eq!(Memory::parse(&memory.to_text()), memory);
    }
}
