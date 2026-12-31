//! Linux, through the window of eframe. Services of the desktop come from its usual programs, so
//! that no more libraries are needed.

use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    ops::Range,
    os::unix::{ffi::OsStringExt, net::UnixListener, net::UnixStream},
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    sync::{
        LazyLock, Mutex, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use egui::{ViewportBuilder, ViewportCommand, WindowLevel, epaint::text::SubpixelMode};

use super::{
    Command, Event, FontFile, Hinting, OpenRequest, Program, SystemTheme, TextSmoothing,
    TitleBarAreas, WindowKind, WindowOptions, decode, encode,
};
use crate::i18n::text;

pub const DEFAULT_FONT: &str = "Monospace";
/// Other programs on Linux do not draw any font stronger.
pub const THIN_FONTS: &[&str] = &[];

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// Waits for the files of other starts of the program.
static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

pub fn begin_fast_start() {
    LazyLock::force(&START);
}

pub fn process_age() -> Duration {
    START.elapsed()
}

/// What a program prints, or `None` if it is missing or fails.
fn ask(program: &str, arguments: &[&str]) -> Option<Vec<u8>> {
    let output = Process::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let mut text = output.stdout;
    while text.last() == Some(&b'\n') {
        text.pop();
    }
    (output.status.success() && !text.is_empty()).then_some(text)
}

fn ask_text(program: &str, arguments: &[&str]) -> Option<String> {
    ask(program, arguments).and_then(|text| String::from_utf8(text).ok())
}

/// Starts a program without waiting for it.
fn start(program: &str, arguments: &[&OsStr]) -> bool {
    let child = Process::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    // Somebody has to take its result.
    std::thread::spawn(move || child.wait());
    true
}

/// A setting of the desktop, in the notation of `gdbus`.
fn desktop_setting(name: &str) -> Option<String> {
    ask_text(
        "gdbus",
        &[
            "call",
            "--session",
            "--timeout",
            "1",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            name,
        ],
    )
}

fn accent_in(answer: &str) -> Option<egui::Color32> {
    let mut numbers = answer
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter_map(|part| part.parse::<f32>().ok())
        .filter(|value| (0.0..=1.0).contains(value))
        .map(|value| (value * 255.0).round() as u8);
    let (r, g, b) = (numbers.next()?, numbers.next()?, numbers.next()?);
    Some(egui::Color32::from_rgb(r, g, b))
}

pub fn theme() -> SystemTheme {
    // All at the same time, because each one takes a moment.
    let accent = std::thread::spawn(|| desktop_setting("accent-color"));
    let smoothing = std::thread::spawn(text_smoothing);
    let scheme = desktop_setting("color-scheme").unwrap_or_default();
    let accent = accent.join().ok().flatten();
    let dark = scheme.contains("uint32 1");
    let default = if dark {
        egui::Color32::from_rgb(0x60, 0xB0, 0xF0)
    } else {
        egui::Color32::from_rgb(0x1C, 0x6A, 0xB8)
    };
    SystemTheme {
        dark,
        high_contrast: None,
        accent: accent.and_then(|a| accent_in(&a)).unwrap_or(default),
        mica: false,
        text_scale: 1.0,
        animations: true,
        caret_blink: Some(Duration::from_millis(530)),
        smoothing: smoothing.join().unwrap_or_default(),
    }
}

/// The settings of Fontconfig, which the desktop sets.
fn text_smoothing() -> TextSmoothing {
    static SMOOTHING: LazyLock<TextSmoothing> = LazyLock::new(|| {
        let format = "%{antialias} %{rgba} %{hinting} %{hintstyle}";
        let answer = ask_text("fc-match", &["--format", format, "sans-serif"]);
        smoothing_in(&answer.unwrap_or_default())
    });
    *SMOOTHING
}

fn smoothing_in(answer: &str) -> TextSmoothing {
    let mut values = answer.split(' ');
    let mut next = || values.next().unwrap_or_default();
    let (antialias, rgba, hinting, style) = (next(), next(), next(), next());
    TextSmoothing {
        // Without a known order of the colors, letters could get colored edges.
        subpixel: match (antialias, rgba) {
            ("True", "1") => SubpixelMode::Rgb,
            ("True", "2") => SubpixelMode::Bgr,
            _ => SubpixelMode::Off,
        },
        hinting: match (hinting, style) {
            ("False", _) | (_, "0") => Hinting::None,
            (_, "1") => Hinting::Slight,
            (_, "2" | "3") => Hinting::Full,
            _ => Hinting::Normal,
        },
        // Other programs on Linux do not correct the strength of letters.
        gamma: 1.0,
        contrast: 0.0,
        grayscale_contrast: 0.0,
        cleartype_level: 1.0,
    }
}

pub fn language() -> Option<&'static str> {
    let language = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())?;
    language.to_string_lossy().starts_with("de").then_some("de")
}

/// Old files without Unicode mostly come from Windows.
pub fn code_page() -> u32 {
    1252
}

fn home(variable: &str, default: &str) -> Option<PathBuf> {
    let own = std::env::var_os(variable).map(PathBuf::from);
    own.filter(|path| path.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(default)))
}

pub fn config_folder() -> Option<PathBuf> {
    Some(home("XDG_CONFIG_HOME", ".config")?.join("rwrite"))
}

pub fn state_folder() -> Option<PathBuf> {
    Some(home("XDG_STATE_HOME", ".local/state")?.join("rwrite"))
}

pub fn font_folders() -> Vec<PathBuf> {
    let own = home("XDG_DATA_HOME", ".local/share").map(|folder| folder.join("fonts"));
    let mut folders = vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into()];
    folders.extend(own);
    folders
}

/// The font that Fontconfig finds for a pattern.
fn font(pattern: &str) -> Vec<FontFile> {
    let find = || {
        let answer = ask("fc-match", &["--format", "%{index} %{file}", pattern])?;
        let space = answer.iter().position(|byte| *byte == b' ')?;
        let index: u32 = std::str::from_utf8(&answer[..space]).ok()?.parse().ok()?;
        let path = OsString::from_vec(answer[space + 1..].to_vec()).into();
        // The upper half stands for a style of a variable font.
        let index = index & 0xFFFF;
        Some(FontFile { path, index })
    };
    find().into_iter().collect()
}

pub fn ui_fonts() -> Vec<FontFile> {
    font("sans-serif")
}

pub fn bold_ui_fonts() -> Vec<FontFile> {
    font("sans-serif:bold")
}

pub fn mono_fonts() -> Vec<FontFile> {
    font("monospace")
}

pub fn fonts_for(char: char) -> Vec<FontFile> {
    font(&format!("sans-serif:charset={:x}", char as u32))
}

pub fn date_and_time() -> String {
    ask_text("date", &["+%x %H:%M"]).unwrap_or_default()
}

pub fn https_get(host: &str, path: &str) -> io::Result<String> {
    let url = format!("https://{host}{path}");
    let arguments = [
        "--disable",
        "--silent",
        "--fail",
        "--max-time",
        "15",
        "--proto",
        "=https",
        "--max-filesize",
        "1000000",
        "--user-agent",
        "rWrite",
        &url,
    ];
    ask_text("curl", &arguments).ok_or_else(|| io::Error::other("no answer"))
}

/// The new file gets the permissions of the old one.
pub fn replace_file(new: &Path, target: &Path) -> io::Result<()> {
    fs::set_permissions(new, fs::metadata(target)?.permissions())?;
    fs::rename(new, target)
}

pub fn run_as_administrator(arguments: &[&OsStr]) -> io::Result<()> {
    let program = std::env::current_exe()?;
    let status = Process::new("pkexec")
        .arg(program)
        .args(arguments)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// Not there yet. The program behaves as if no dictionary is installed.
pub struct SpellChecker;

pub fn spelling_languages() -> Vec<String> {
    Vec::new()
}

impl SpellChecker {
    pub fn start(_languages: &[String]) -> Vec<Self> {
        Vec::new()
    }

    pub fn check(&self, _text: &str) -> Vec<Range<usize>> {
        Vec::new()
    }

    pub fn suggestions(&self, _word: &str) -> Vec<String> {
        Vec::new()
    }

    pub fn add(&self, _word: &str) {}
}

fn socket() -> Option<PathBuf> {
    // Only this user can use the folder.
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    Some(folder.join("rwrite.socket"))
}

/// Whether another process has taken over the files. Otherwise, this one opens a window.
pub fn pass_on(files: &[OpenRequest]) -> bool {
    let Some(path) = socket() else { return false };
    if let Ok(mut stream) = UnixStream::connect(&path) {
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        return stream.write_all(encode(files).as_bytes()).is_ok();
    }
    // Left behind by a process that has ended without cleaning up.
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok();
    *LISTENER.lock().unwrap_or_else(PoisonError::into_inner) = listener;
    false
}

fn listen(events: Sender<Event>, context: egui::Context) {
    let listener = LISTENER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Some(listener) = listener else { return };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut text = String::new();
            let read = stream.take(1 << 20).read_to_string(&mut text);
            if read.is_ok() && events.send(Event::Open(decode(&text))).is_ok() {
                context.send_viewport_cmd(ViewportCommand::Visible(true));
                context.send_viewport_cmd(ViewportCommand::Minimized(false));
                context.send_viewport_cmd(ViewportCommand::Focus);
                context.request_repaint();
            }
        }
    });
}

/// `None` if the user has closed the dialog, or if there is no program for it.
fn choose(save: bool, folder: Option<&Path>, name: &str) -> Option<Vec<PathBuf>> {
    let folder = folder.map(Path::to_owned).or_else(std::env::home_dir)?;
    let place = folder.join(name).display().to_string();
    let folder = folder.display().to_string();
    let inside = format!("{folder}/");
    let is_kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|name| name.contains("KDE"));
    let kde: &[&str] = if save {
        &["--getsavefilename", &place]
    } else {
        &[
            "--getopenfilename",
            &folder,
            "--multiple",
            "--separate-output",
        ]
    };
    let start = format!("--filename={}", if save { &place } else { &inside });
    let gnome: &[&str] = if save {
        &["--file-selection", "--save", &start]
    } else {
        &["--file-selection", "--multiple", "--separator=\n", &start]
    };
    let mut programs = [("kdialog", kde), ("zenity", gnome)];
    if !is_kde {
        programs.reverse();
    }
    let exists = |name: &str| {
        let folders = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&folders).any(|folder| folder.join(name).exists())
    };
    let (program, arguments) = programs.into_iter().find(|(name, _)| exists(name))?;
    let answer = ask(program, arguments)?;
    let files = answer
        .split(|byte| *byte == b'\n')
        .filter(|name| !name.is_empty());
    Some(
        files
            .map(|name| OsString::from_vec(name.to_vec()).into())
            .collect(),
    )
}

struct Shell {
    program: Box<dyn Program>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    areas: TitleBarAreas,
    own_title_bar: bool,
    maximized: bool,
    on_top: bool,
    closing: bool,
    /// Alt was pressed, and nothing else since.
    alt: bool,
    system: SystemTheme,
}

/// Opens the window and runs until it is closed.
pub fn run(
    options: WindowOptions,
    create: impl FnOnce(&egui::Context) -> Box<dyn Program>,
) -> Result<(), String> {
    let size = match options.kind {
        WindowKind::Editor => [960.0, 700.0],
        WindowKind::Setup => [560.0, 440.0],
    };
    let mut viewport = ViewportBuilder::default()
        .with_app_id("rwrite")
        .with_title("rWrite")
        .with_min_inner_size([380.0, 240.0])
        .with_decorations(!options.own_title_bar)
        .with_inner_size(size);
    // Wayland keeps the position for itself, but the size is known.
    if let Some(place) = options.placement {
        viewport = viewport
            .with_inner_size([place.width as f32, place.height as f32])
            .with_maximized(place.maximized);
    }
    let native = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Software,
        ..eframe::NativeOptions::default()
    };
    let (own_title_bar, on_top) = (options.own_title_bar, options.on_top);
    let owns_socket = LISTENER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some();
    let result = eframe::run_native(
        "rwrite",
        native,
        Box::new(move |creation| {
            let (sender, events) = channel();
            listen(sender.clone(), creation.egui_ctx.clone());
            Ok(Box::new(Shell {
                program: create(&creation.egui_ctx),
                sender,
                events,
                areas: TitleBarAreas::default(),
                own_title_bar,
                maximized: false,
                on_top,
                closing: false,
                alt: false,
                system: theme(),
            }))
        }),
    );
    if owns_socket && let Some(path) = socket() {
        let _ = fs::remove_file(path);
    }
    result.map_err(|error| error.to_string())
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if std::mem::take(&mut self.on_top) {
            self.execute(ui.ctx(), Command::SetOnTop(true));
        }
        while let Ok(event) = self.events.try_recv() {
            if let Event::SystemThemeChanged(system) = &event {
                if *system == self.system {
                    continue;
                }
                self.system = *system;
            }
            self.program.event(event);
        }
        self.translate(ui);
        let background = self.program.background();
        ui.painter().rect_filled(ui.max_rect(), 0.0, background);
        self.program.frame(ui);
        if self.own_title_bar {
            self.title_bar(ui);
        }
        for command in self.program.take_commands() {
            self.execute(ui.ctx(), command);
        }
    }
}

impl Shell {
    /// Input that the program gets as events of its own.
    fn translate(&mut self, ui: &egui::Ui) {
        let mut events = Vec::new();
        let close = ui.input(|input| {
            for event in &input.raw.events {
                match event {
                    egui::Event::WindowFocused(focused) => events.push(Event::Focused(*focused)),
                    egui::Event::ModifiersChanged(modifiers) => {
                        if self.alt && !modifiers.alt {
                            events.push(Event::MenuKey);
                        }
                        self.alt = modifiers.alt && !modifiers.ctrl && !modifiers.shift;
                    }
                    egui::Event::Key { .. }
                    | egui::Event::PointerButton { .. }
                    | egui::Event::MouseWheel { .. } => self.alt = false,
                    _ => {}
                }
            }
            let dropped = input.raw.dropped_files.iter();
            let files: Vec<OpenRequest> = dropped
                .map(|file| OpenRequest {
                    path: file.path().to_owned(),
                    position: None,
                })
                .collect();
            if !files.is_empty() {
                events.push(Event::Open(files));
            }
            let viewport = input.viewport();
            self.maximized = viewport.maximized.unwrap_or(false);
            if let Some(size) = viewport.inner_rect.map(|rect| rect.size()) {
                events.push(Event::WindowMoved(super::Placement {
                    x: 0,
                    y: 0,
                    width: size.x as i32,
                    height: size.y as i32,
                    maximized: self.maximized,
                }));
            }
            viewport.close_requested()
        });
        if close && !self.closing {
            // The program may ask to save first.
            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
            events.push(Event::CloseRequested);
        }
        if events.iter().any(|e| matches!(e, Event::Focused(true))) {
            // The user may come back from the settings of the desktop.
            self.later(ui.ctx(), || Some(Event::SystemThemeChanged(theme())));
        }
        for event in events {
            self.program.event(event);
        }
    }

    /// Moves and resizes the window that has no frame of the system.
    fn title_bar(&self, ui: &egui::Ui) {
        let (pressed, double, position) = ui.input(|input| {
            let pointer = &input.pointer;
            let double = pointer.button_double_clicked(egui::PointerButton::Primary);
            (pointer.primary_pressed(), double, pointer.interact_pos())
        });
        let Some(position) = position else { return };
        let areas = &self.areas;
        let screen = ui.max_rect();
        let parts = [areas.minimize, areas.maximize, areas.close];
        let is_content = |rect: &Option<egui::Rect>| rect.is_some_and(|r| r.contains(position));
        if !self.maximized
            && let Some(direction) = border(screen, position)
        {
            if pressed {
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::BeginResize(direction));
            }
        } else if position.y < areas.height
            && !parts.iter().any(is_content)
            && !areas.content.iter().any(is_content)
        {
            if double {
                let command = ViewportCommand::Maximized(!self.maximized);
                ui.ctx().send_viewport_cmd(command);
            } else if pressed {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }
    }

    fn execute(&mut self, context: &egui::Context, command: Command) {
        let send = |command| context.send_viewport_cmd(command);
        match command {
            Command::SetTitle(title) => send(ViewportCommand::Title(title)),
            Command::SetColors { dark, .. } => send(ViewportCommand::SetTheme(if dark {
                egui::SystemTheme::Dark
            } else {
                egui::SystemTheme::Light
            })),
            Command::SetOwnTitleBar(own) => {
                self.own_title_bar = own;
                send(ViewportCommand::Decorations(!own));
            }
            Command::SetTitleBarAreas(areas) => self.areas = areas,
            Command::DragWindow => send(ViewportCommand::StartDrag),
            Command::Minimize => send(ViewportCommand::Minimized(true)),
            Command::ToggleMaximized => send(ViewportCommand::Maximized(!self.maximized)),
            Command::SetFullScreen(full) => send(ViewportCommand::Fullscreen(full)),
            Command::SetOnTop(on_top) => send(ViewportCommand::WindowLevel(if on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            })),
            Command::StayInBackground => send(ViewportCommand::Visible(false)),
            Command::Close => {
                self.closing = true;
                send(ViewportCommand::Close);
            }
            Command::ChooseFilesToOpen { folder, encoding } => {
                self.later(context, move || {
                    let files = choose(false, folder.as_deref(), "")?;
                    Some(Event::OpenChosen(files, encoding))
                });
            }
            Command::ChooseFileToSave { id, folder, name } => {
                self.later(context, move || {
                    let files = choose(true, folder.as_deref(), &name);
                    let path = files.and_then(|files| files.into_iter().next());
                    Some(path.map_or(Event::SaveCancelled, |p| Event::SaveChosen(id, p)))
                });
            }
            Command::Print(job) => {
                std::thread::spawn(move || {
                    let printer = Process::new("lp")
                        .args(["-t", &job.name, "-"])
                        .stdin(Stdio::piped())
                        .spawn();
                    if let Ok(mut printer) = printer {
                        if let Some(mut input) = printer.stdin.take() {
                            for part in job.text.parts(0..job.text.len()) {
                                let _ = input.write_all(part.as_bytes());
                            }
                        }
                        let _ = printer.wait();
                    }
                });
            }
            Command::Paste => send(ViewportCommand::RequestPaste),
            Command::ReadFormatted => self.later(context, || {
                let html = ask_text("wl-paste", &["--no-newline", "--type", "text/html"]);
                let html = html.or_else(|| {
                    let arguments = ["-selection", "clipboard", "-t", "text/html", "-o"];
                    ask_text("xclip", &arguments)
                });
                Some(Event::Formatted(html))
            }),
            Command::ShowInFolder(path) => show_in_folder(&path),
            Command::OpenUrl(url) => {
                if ["https://", "http://", "mailto:"]
                    .iter()
                    .any(|s| url.starts_with(s))
                {
                    start("xdg-open", &[OsStr::new(&url)]);
                }
            }
            Command::NewWindow(files) => start_another(&files),
        }
    }

    /// Runs on another thread, because a dialog stays open for a long time.
    fn later(
        &self,
        context: &egui::Context,
        work: impl FnOnce() -> Option<Event> + Send + 'static,
    ) {
        let (sender, context) = (self.sender.clone(), context.clone());
        std::thread::spawn(move || {
            if let Some(event) = work()
                && sender.send(event).is_ok()
            {
                context.request_repaint();
            }
        });
    }
}

/// Which border of the window a position is at.
fn border(screen: egui::Rect, position: egui::Pos2) -> Option<egui::ResizeDirection> {
    use egui::ResizeDirection::*;
    const WIDTH: f32 = 5.0;
    let left = position.x < screen.min.x + WIDTH;
    let right = screen.max.x - WIDTH < position.x;
    let top = position.y < screen.min.y + WIDTH;
    let bottom = screen.max.y - WIDTH < position.y;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => NorthWest,
        (_, true, true, _) => NorthEast,
        (true, _, _, true) => SouthWest,
        (_, true, _, true) => SouthEast,
        (true, ..) => West,
        (_, true, ..) => East,
        (_, _, true, _) => North,
        (.., true) => South,
        _ => return None,
    })
}

fn show_in_folder(path: &Path) {
    // Characters that mean something in an address, or in the list for `gdbus`.
    let mut address = String::from("file://");
    for byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte) {
            address.push(char::from(*byte));
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
    }
    let shown = ask(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.FileManager1",
            "--object-path",
            "/org/freedesktop/FileManager1",
            "--method",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("['{address}']"),
            "",
        ],
    );
    if shown.is_none()
        && let Some(folder) = path.parent()
    {
        start("xdg-open", &[folder.as_os_str()]);
    }
}

fn start_another(files: &[OpenRequest]) {
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let mut arguments: Vec<OsString> = vec!["--new-window".into()];
    for file in files {
        if let Some((line, column)) = file.position {
            arguments.push(format!("--goto={line}:{column}").into());
        }
        arguments.push(file.path.clone().into());
    }
    let arguments: Vec<&OsStr> = arguments.iter().map(OsString::as_os_str).collect();
    if !start(&program.to_string_lossy(), &arguments) {
        crate::trace(format_args!("{}", text().cannot_open));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_of_the_desktop() {
        let answer = "(<<(0.2, 0.4, 1.0)>>,)";
        let expected = egui::Color32::from_rgb(51, 102, 255);
        assert_eq!(accent_in(answer), Some(expected));
        assert_eq!(accent_in("(<<uint32 0>>,)"), None);
    }

    #[test]
    fn smoothing_follows_fontconfig() {
        let read = |answer| {
            let smoothing = smoothing_in(answer);
            (smoothing.subpixel, smoothing.hinting)
        };
        assert_eq!(read("True 1 True 1"), (SubpixelMode::Rgb, Hinting::Slight));
        assert_eq!(read("True 2 True 3"), (SubpixelMode::Bgr, Hinting::Full));
        assert_eq!(read("True 5 False 3"), (SubpixelMode::Off, Hinting::None));
        assert_eq!(read("False 1 True"), (SubpixelMode::Off, Hinting::Normal));
        assert_eq!(read(""), (SubpixelMode::Off, Hinting::Normal));
    }

    #[test]
    fn borders_of_the_window() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 100.0));
        let at = |x, y| border(screen, egui::pos2(x, y));
        assert_eq!(at(50.0, 50.0), None);
        assert_eq!(at(1.0, 1.0), Some(egui::ResizeDirection::NorthWest));
        assert_eq!(at(99.0, 50.0), Some(egui::ResizeDirection::East));
        assert_eq!(at(50.0, 99.0), Some(egui::ResizeDirection::South));
    }
}
