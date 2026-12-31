//! What the program needs from the operating system, with one implementation per system.
//!
//! The program describes each frame with egui and leaves [`Command`]s behind. The shell runs
//! them after the frame and answers with [`Event`]s.

use std::path::PathBuf;

use crate::text::{buffer::Buffer, encoding::Encoding};

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod unix;
#[cfg(not(windows))]
pub use unix::*;

/// The program, as the shell sees it.
pub trait Program {
    fn event(&mut self, event: Event);
    fn frame(&mut self, ui: &mut egui::Ui);
    fn take_commands(&mut self) -> Vec<Command>;
    /// The color of the window where nothing is drawn, for the first moment and resizing. If it is
    /// transparent, the window is, too.
    fn background(&self) -> egui::Color32;
}

#[derive(Debug)]
pub enum Event {
    /// Another start of the program passed on its files, or files were dropped on the window.
    Open(Vec<OpenRequest>),
    CloseRequested,
    /// Alt or F10 was pressed and released.
    MenuKey,
    /// The user changed the look of the system.
    SystemThemeChanged(SystemTheme),
    /// The system shuts down or the user logs off. There is no time for questions.
    SessionEnding,
    WindowMoved(Placement),
    OpenChosen(Vec<PathBuf>, Option<Encoding>),
    SaveChosen(u64, PathBuf),
    /// The user has closed the dialog for saving.
    SaveCancelled,
    Focused(bool),
    /// The HTML on the clipboard, or `None` if there is only text.
    Formatted(Option<String>),
}

/// A file, and where the cursor should go: line and column, starting with 1.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenRequest {
    pub path: PathBuf,
    pub position: Option<(usize, usize)>,
}

pub enum Command {
    SetTitle(String),
    /// Colors of the title bar and dark system dialogs.
    SetColors {
        dark: bool,
        title_bar: egui::Color32,
        text: egui::Color32,
        border: egui::Color32,
        /// Windows' Mica shines through where the program draws nothing.
        mica: bool,
    },
    /// Whether the program draws the title bar itself.
    SetOwnTitleBar(bool),
    /// Which parts of its own title bar act like one.
    SetTitleBarAreas(TitleBarAreas),
    /// Moves the window with the mouse until its button is released.
    DragWindow,
    Minimize,
    ToggleMaximized,
    SetFullScreen(bool),
    SetOnTop(bool),
    /// Hides the window, keeps the process and shows the window again for the next file.
    StayInBackground,
    Close,
    ChooseFilesToOpen {
        folder: Option<PathBuf>,
        encoding: Option<Encoding>,
    },
    /// The number comes back with the answer.
    ChooseFileToSave {
        id: u64,
        folder: Option<PathBuf>,
        name: String,
    },
    Print(PrintJob),
    /// Sends the text of the clipboard to what has the keyboard.
    Paste,
    /// Asks for [`Event::Formatted`].
    ReadFormatted,
    ShowInFolder(PathBuf),
    OpenUrl(String),
    /// Starts another process with its own window.
    NewWindow(Vec<OpenRequest>),
}

pub struct PrintJob {
    pub name: String,
    pub text: Buffer,
    pub font: String,
    pub tab_width: usize,
    pub line_numbers: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TitleBarAreas {
    pub height: f32,
    pub minimize: Option<egui::Rect>,
    pub maximize: Option<egui::Rect>,
    pub close: Option<egui::Rect>,
    /// Where a click belongs to the program, such as on tabs.
    pub content: [Option<egui::Rect>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemTheme {
    pub dark: bool,
    pub high_contrast: Option<HighContrast>,
    pub accent: egui::Color32,
    /// Windows can draw Mica, and the user has not turned off transparency.
    pub mica: bool,
    /// Enlarged text in the accessibility settings.
    pub text_scale: f32,
    /// Whether the user wants animations.
    pub animations: bool,
    /// Time between showing and hiding the cursor, or `None` if it does not blink.
    pub caret_blink: Option<std::time::Duration>,
    /// For the monitors that show the window.
    pub smoothing: TextSmoothing,
}

/// The colors that the user chose for best legibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighContrast {
    pub background: egui::Color32,
    pub text: egui::Color32,
    pub selection: egui::Color32,
    pub selected_text: egui::Color32,
    pub disabled: egui::Color32,
    pub link: egui::Color32,
}

/// The place of the window when it is not maximized, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowKind {
    #[default]
    Editor,
    Setup,
}

/// How the window starts.
pub struct WindowOptions {
    pub kind: WindowKind,
    pub placement: Option<Placement>,
    pub own_title_bar: bool,
    pub colors: Command,
    pub on_top: bool,
}

/// How strongly letters are fitted to whole pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hinting {
    None,
    /// Only vertically, so that letters keep their width.
    Slight,
    #[default]
    Normal,
    /// Letters begin at whole pixels, too.
    Full,
}

/// How the system smooths text. The default is right for every display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSmoothing {
    pub hinting: Hinting,
    pub subpixel: egui::epaint::text::SubpixelMode,
    pub gamma: f32,
    pub contrast: f32,
    pub grayscale_contrast: f32,
    pub cleartype_level: f32,
}

impl Default for TextSmoothing {
    fn default() -> Self {
        Self {
            hinting: Hinting::default(),
            subpixel: egui::epaint::text::SubpixelMode::Off,
            gamma: 1.8,
            contrast: 0.5,
            grayscale_contrast: 1.0,
            cleartype_level: 1.0,
        }
    }
}

/// A font that is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFile {
    pub path: PathBuf,
    /// The number of the font in a file with several ones.
    pub index: u32,
}

/// One line per file: line, column and path. A path cannot have a line break.
fn encode(files: &[OpenRequest]) -> String {
    files
        .iter()
        .map(|file| {
            let (line, column) = file.position.unwrap_or_default();
            format!("{line} {column} {}\n", file.path.display())
        })
        .collect()
}

pub fn decode(text: &str) -> Vec<OpenRequest> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let position = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
            Some(OpenRequest {
                path: PathBuf::from(parts.next()?),
                position: (position != (0, 0)).then_some(position),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_way_to_another_process() {
        let request = |path: &str, position| OpenRequest {
            path: path.into(),
            position,
        };
        let files = [
            request(r"C:\a folder\ä 1.txt", None),
            request(r"\\server\share\b.txt", Some((12, 3))),
        ];
        assert_eq!(decode(&encode(&files)), files);
        assert_eq!(decode("nonsense\n1 x y\n"), []);
    }
}
