//! The program: its open files, and what happens with them.

mod bars;
#[cfg(test)]
mod bench;
mod complete;
mod dialogs;
mod editorconfig;
mod files;
mod find;
mod menus;
mod preferences;
mod reader;
mod spelling;
mod store;
mod tab;
mod updates;

use std::{
    cell::OnceCell,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use egui::{Color32, Context, Id, Rect, Ui, UiBuilder};

use crate::{
    actions::{Action, Shortcut},
    editor::{Extras, Look},
    i18n::{self, fill, text},
    markup,
    platform::{self, Command, Event, OpenRequest, PrintJob, Program, SystemTheme},
    settings::{self, EditorFont, Memory, Mode, NewTabs, Settings, UiLanguage},
    syntax::Languages,
    text::{buffer::Buffer, encoding::Encoding, search::Matches},
    ui::{
        fonts,
        theme::{self, Theme},
        widgets,
    },
};
use complete::Completion;
use dialogs::Dialog;
use editorconfig::Rules;
pub use files::write_bytes;
use files::{Expected, Read_, SaveProblem, SaveRequest, Stamp};
use find::FindBar;
use menus::{MenuKind, OpenMenu};
use preferences::Page;
use spelling::Spelling;
use store::{Orphan, SavedTab, Session, Store};
use tab::{Loading, Notice, Tab, Target};
use updates::Updates;

/// Results of work on other threads.
pub enum Job {
    /// The beginning of a large file.
    Preview(u64, Buffer),
    Progress(u64, u8),
    Loaded(u64, Box<std::io::Result<(Read_, Rules)>>),
    Saved(u64, Box<SaveRequest>, Result<Stamp, SaveProblem>),
    /// The current state of files, or `None` if they do not exist.
    Stamps(Vec<(u64, Option<Stamp>)>),
    /// Texts were written to the recovery folder.
    Kept {
        /// The tabs and the versions of their texts.
        written: Vec<(u64, u64)>,
        failed: Vec<u64>,
    },
    Matches(u64, Option<Matches>),
    Fonts(Vec<EditorFont>),
    Update(Result<String, String>),
    /// The program is now offered for text files, or no longer.
    FileTypes(Result<(), String>),
}

/// Files that are saved one by one before their tabs are closed.
struct Closing {
    tabs: Vec<u64>,
    quit: bool,
}

/// How long the window may wait for a small file, so that it opens with its content.
const PATIENCE: Duration = Duration::from_millis(60);

/// How long to wait after a recovery copy could not be written, such as on a full disk.
const KEEP_AGAIN: Duration = Duration::from_secs(30);

pub struct App {
    context: Context,
    settings: Settings,
    memory: Memory,
    system: SystemTheme,
    theme: Theme,
    look: Look,
    languages: OnceCell<Languages>,

    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    /// Closed files, the last one at the end.
    closed: Vec<(PathBuf, Target)>,
    closing: Option<Closing>,
    on_top: bool,
    full_screen: bool,
    maximized: bool,
    focused: bool,
    hidden: bool,

    commands: Vec<Command>,
    jobs: Sender<Job>,
    results: Receiver<Job>,
    store: Option<Store>,
    keeping: bool,
    orphans: Vec<Orphan>,
    /// Reopened sessions whose texts are not in the own recovery folder yet.
    restored: Vec<Orphan>,

    menu: Option<OpenMenu>,
    /// The entry of the menu bar that the keyboard has reached with Alt.
    bar_entry: Option<usize>,
    find: FindBar,
    dialog: Option<Dialog>,
    page: Option<Page>,
    completion: Option<Completion>,
    spelling: Spelling,
    updates: Updates,
    fonts: Vec<EditorFont>,
    /// A short message in the status bar, until this time.
    message: Option<(String, f64)>,
    /// Problems that do not belong to a tab.
    errors: Vec<String>,

    editor_id: Option<Id>,
    focus_editor: bool,
    /// What was sent to the window last.
    title: String,
    areas: platform::TitleBarAreas,
    tab_scroll: f32,
    show_active_tab: bool,
    dragged_tab: Option<u64>,
    /// Where the names in the menu bar are.
    bar_anchors: Vec<Rect>,
    /// The menu that this frame has closed, so that the same click does not open it again.
    closed_bar_menu: Option<usize>,
    open_tab_menu: Option<egui::Pos2>,
    open_toolbar_menu: Option<egui::Pos2>,
}

/// The window needs the settings before the program exists.
pub struct Start {
    pub settings: Settings,
    pub memory: Memory,
    pub system: SystemTheme,
}

fn is_dark(settings: &Settings, system: &SystemTheme) -> bool {
    match settings.mode {
        Mode::System => system.dark,
        Mode::Light => false,
        Mode::Dark => true,
    }
}

fn make_theme(settings: &Settings, system: &SystemTheme) -> Theme {
    let theme = Theme::new(system, is_dark(settings, system), settings.text_colors());
    if settings.mica && system.mica {
        theme.with_mica()
    } else {
        theme
    }
}

fn window_colors(theme: &Theme) -> Command {
    Command::SetColors {
        dark: theme.dark,
        title_bar: theme.chrome,
        text: theme.text,
        border: Color32::TRANSPARENT,
        mica: theme.mica,
    }
}

pub fn set_language(settings: &Settings) {
    i18n::set_german(match settings.ui_language {
        UiLanguage::System => platform::language() == Some("de"),
        UiLanguage::English => false,
        UiLanguage::German => true,
    });
}

impl Start {
    pub fn load() -> Self {
        let settings = Settings::load();
        set_language(&settings);
        Self {
            memory: Memory::load(),
            system: platform::theme(),
            settings,
        }
    }

    pub fn window_options(&self) -> platform::WindowOptions {
        let theme = make_theme(&self.settings, &self.system);
        platform::WindowOptions {
            kind: platform::WindowKind::Editor,
            placement: self.memory.placement,
            own_title_bar: self.settings.compact,
            colors: window_colors(&theme),
            on_top: false,
        }
    }
}

/// Without the number of the error, which only helps programmers.
fn message(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error") {
        Some(end) => text[..end].to_owned(),
        None => text,
    }
}

impl App {
    /// `is_first` is `false` for a window that the user has opened in addition.
    pub fn new(context: &Context, start: Start, files: Vec<OpenRequest>, is_first: bool) -> Self {
        let Start {
            settings,
            memory,
            system,
        } = start;
        let theme = make_theme(&settings, &system);
        let look = make_look(&settings, &memory, &theme, &system);
        let smoothing = system.smoothing;
        theme.apply(context, &system);
        fonts::install(context, settings.font.as_ref(), smoothing.hinting);
        fonts::install_fallback(context, smoothing.hinting);
        crate::trace(format_args!("fonts installed"));
        let (jobs, results) = channel();
        let mut app = Self {
            context: context.clone(),
            settings,
            memory,
            system,
            theme,
            look,
            languages: OnceCell::new(),
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            closed: Vec::new(),
            closing: None,
            on_top: false,
            full_screen: false,
            maximized: false,
            focused: true,
            hidden: false,
            commands: Vec::new(),
            jobs,
            results,
            store: None,
            keeping: false,
            orphans: Vec::new(),
            restored: Vec::new(),
            menu: None,
            bar_entry: None,
            find: FindBar::default(),
            dialog: None,
            page: None,
            completion: None,
            spelling: Spelling::default(),
            updates: Updates::default(),
            fonts: Vec::new(),
            message: None,
            errors: Vec::new(),
            editor_id: None,
            focus_editor: true,
            title: String::new(),
            areas: platform::TitleBarAreas::default(),
            tab_scroll: 0.0,
            show_active_tab: true,
            dragged_tab: None,
            bar_anchors: Vec::new(),
            closed_bar_menu: None,
            open_tab_menu: None,
            open_toolbar_menu: None,
        };
        if is_first {
            app.take_over_sessions();
        }
        if app.tabs.is_empty() {
            app.new_tab();
        }
        app.open(files);
        app
    }

    /// Without files, sessions and threads.
    #[cfg(test)]
    fn for_test(context: &Context, settings: Settings) -> Self {
        let start = Start {
            settings,
            memory: Memory::default(),
            system: SystemTheme {
                dark: true,
                high_contrast: None,
                accent: Color32::from_rgb(0x60, 0xCD, 0xFF),
                mica: false,
                text_scale: 1.0,
                animations: false,
                caret_blink: None,
                smoothing: platform::TextSmoothing::default(),
            },
        };
        Self::new(context, start, Vec::new(), false)
    }

    // Tabs.

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn by_id(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    fn activate(&mut self, index: usize) {
        self.active = index.min(self.tabs.len() - 1);
        self.completion = None;
        self.focus_editor = true;
        self.show_active_tab = true;
        self.context.request_repaint();
    }

    fn new_tab(&mut self) -> usize {
        let numbers: Vec<usize> = self
            .tabs
            .iter()
            .filter(|tab| tab.path.is_none())
            .map(|tab| tab.number)
            .collect();
        let number = (1..).find(|n| !numbers.contains(n)).unwrap_or(1);
        let tab = Tab::new(self.next_id, number, &self.settings);
        self.next_id += 1;
        let index = match self.settings.new_tabs {
            NewTabs::Next => (self.active + 1).min(self.tabs.len()),
            NewTabs::End => self.tabs.len(),
        };
        self.tabs.insert(index, tab);
        self.activate(index);
        index
    }

    /// Opens files in tabs, or goes to the tabs that have them already.
    fn open(&mut self, files: Vec<OpenRequest>) {
        for file in files {
            let target = file
                .position
                .map_or(Target::Start, |(line, column)| Target::Line(line, column));
            self.open_file(&file.path, target, None);
        }
        // Small files are there at once. This avoids an empty window for a moment.
        let deadline = Instant::now() + PATIENCE;
        while self.tab().loading.is_some()
            && let Some(time) = deadline.checked_duration_since(Instant::now())
            && let Ok(job) = self.results.recv_timeout(time)
        {
            let is_preview = matches!(job, Job::Preview(..));
            self.handle_job(job);
            if is_preview {
                break; // the rest of a large file takes longer
            }
        }
    }

    fn open_file(&mut self, path: &Path, target: Target, encoding: Option<Encoding>) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let same = |tab: &Tab| {
            tab.path
                .as_deref()
                .is_some_and(|other| same_path(other, &path))
        };
        if let Some(index) = self.tabs.iter().position(same) {
            self.activate(index);
            let tab = self.tab_mut();
            match (&mut tab.loading, target) {
                (Some(loading), target) => loading.target = target,
                (None, Target::Line(line, column)) => tab.editor.go_to(line, column),
                _ => {}
            }
            return;
        }
        if !self.tab().is_unused() || self.tab().loading.is_some() {
            self.new_tab();
        }
        let settings = &self.settings;
        let tab = &mut self.tabs[self.active];
        *tab = Tab::new(tab.id, 0, settings);
        tab.path = Some(path);
        self.load(self.active, target, encoding, false);
    }

    fn load(&mut self, index: usize, target: Target, encoding: Option<Encoding>, reload: bool) {
        let tab = &mut self.tabs[index];
        let Some(path) = tab.path.clone() else { return };
        let wanted = Arc::new(());
        let watch = Arc::downgrade(&wanted);
        tab.loading = Some(Loading {
            _wanted: wanted,
            percent: 0,
            target,
            reload,
            version: tab.editor.document.version(),
        });
        if !reload {
            // The file will take the place of this text, so nothing can be typed until then.
            tab.editor.read_only = true;
        }
        let id = tab.id;
        files::spawn(&self.jobs, &self.context, move |send| {
            let rules = Rules::for_file(&path);
            let encoding = encoding.or(rules.encoding);
            let result = files::load(&path, encoding, &watch, send, id);
            // Otherwise, there is a newer request.
            if watch.strong_count() != 0 {
                send(Job::Loaded(id, Box::new(result.map(|read| (read, rules)))));
            }
        });
    }

    fn languages(&self) -> &Languages {
        self.languages.get_or_init(|| {
            let folder = settings::config_folder().map(|folder| folder.join("languages"));
            Languages::load(folder.as_deref())
        })
    }

    /// Sets the syntax that was chosen, or the one that fits to the name of the file.
    fn update_language(&mut self, index: usize) {
        let tab = &self.tabs[index];
        let language = match tab.language.as_deref() {
            Some("") => None,
            Some(name) => self.languages().by_name(name),
            None => {
                let buffer = tab.editor.buffer();
                let end = buffer.floor(buffer.line_end(0).min(1000));
                let first_line = buffer.slice(0..end).into_owned();
                if tab.path.is_none() && !first_line.starts_with("#!") {
                    None
                } else {
                    self.languages().detect(tab.path.as_deref(), &first_line)
                }
            }
        };
        self.tabs[index].editor.set_language(language);
    }

    fn handle_job(&mut self, job: Job) {
        match job {
            Job::Preview(id, buffer) => {
                let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return;
                };
                let tab = &mut self.tabs[index];
                if tab.loading.as_ref().is_some_and(|loading| !loading.reload) {
                    let options = tab.editor.options.clone();
                    tab.editor = crate::editor::Editor::new(buffer);
                    tab.editor.options = options;
                    tab.editor.read_only = true;
                    self.update_language(index);
                }
            }
            Job::Progress(id, percent) => {
                if let Some(loading) = self.by_id(id).and_then(|tab| tab.loading.as_mut()) {
                    loading.percent = percent;
                }
            }
            Job::Loaded(id, result) => self.loaded(id, *result),
            Job::Saved(id, request, result) => self.saved(id, *request, result),
            Job::Stamps(stamps) => self.compare_stamps(stamps),
            Job::Kept { written, failed } => {
                self.keeping = false;
                for (id, version) in written {
                    if let Some(tab) = self.by_id(id) {
                        tab.kept = Some(version);
                        tab.keep_at = None;
                    }
                }
                self.keep_later(&failed);
                self.delete_restored();
            }
            Job::Matches(number, matches) => self.find.take_matches(number, matches),
            Job::Fonts(fonts) => self.fonts = fonts,
            Job::Update(result) => self.update_answer(result),
            Job::FileTypes(result) => {
                if let Some(page) = &mut self.page {
                    page.file_types_changed(result);
                }
            }
        }
    }

    fn loaded(&mut self, id: u64, result: std::io::Result<(Read_, Rules)>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let settings = &self.settings;
        let tab = &mut self.tabs[index];
        let Some(loading) = tab.loading.take() else {
            return;
        };
        let (read, rules) = match result {
            Ok(result) => result,
            Err(error) if loading.reload => {
                tab.notify(Notice::CannotLoad(message(&error)));
                return;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                tab.notify(Notice::DoesNotExist);
                tab.editor.read_only = false;
                if let Some(path) = &tab.path {
                    tab.rules = Rules::for_file(path);
                    tab.line_ending = tab.rules.line_ending.unwrap_or(tab.line_ending);
                    tab.encoding = tab.rules.encoding.unwrap_or(tab.encoding);
                }
                tab.set_options(settings);
                self.update_language(index);
                return;
            }
            Err(error) => {
                let name = tab.path.as_deref().map(Path::display);
                let name = name.map(|name| name.to_string()).unwrap_or_default();
                let text = fill(text().cannot_open, &[&name]);
                self.errors.push(format!("{text} {}", message(&error)));
                self.remove_tabs(&[id]);
                return;
            }
        };
        if loading.reload && loading.version != tab.editor.document.version() {
            // Something was typed in the meantime. It must not disappear without asking.
            tab.notify(Notice::ChangedOnDisk);
            return;
        }
        let loaded = read.loaded;
        if loading.reload && loaded.buffer.len() < 64 << 20 {
            tab.editor.reload(&loaded.buffer);
        } else {
            // The beginning was visible before, and the user may have moved in it.
            let place = (tab.editor.primary(), tab.editor.view.top_line());
            tab.editor = crate::editor::Editor::new(loaded.buffer);
            let (selection, top) = place;
            tab.editor.select(selection.anchor, selection.head);
            tab.editor.view.set_top_line(top);
        }
        tab.rules = rules;
        tab.stamp = Some(read.stamp);
        tab.binary = loaded.binary;
        tab.encoding = loaded.encoding;
        tab.format_changed = false;
        tab.line_ending = loaded
            .line_ending
            .or(tab.rules.line_ending)
            .unwrap_or(settings.new_line_ending);
        tab.set_options(settings);
        tab.editor.read_only = read.read_only || loaded.binary;
        tab.notices.clear();
        if loaded.binary {
            tab.notify(Notice::Binary);
        } else if loaded.lossy {
            tab.notify(Notice::Lossy);
        }
        if loaded.mixed_endings && !loaded.binary {
            tab.notify(Notice::MixedEndings);
        }
        match loading.target {
            Target::Start => {}
            Target::Line(line, column) => tab.editor.go_to(line, column),
            Target::View(anchor, head, top) => {
                tab.editor.select(anchor, head);
                tab.editor.view.set_top_line(top);
            }
        }
        if let Some(path) = tab.path.clone() {
            self.memory.add_recent(&path);
        }
        self.update_language(index);
    }

    // Saving.

    fn save(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        let is_new = tab.loading.as_ref().is_some_and(|loading| !loading.reload);
        if tab.saving || is_new {
            return;
        }
        if tab.is_protected() {
            self.show_message(text().binary);
            return;
        }
        let Some(path) = tab.path.clone() else {
            self.save_as(index);
            return;
        };
        let rules = tab.rules.clone();
        tab.clean_up(&rules, &self.settings);
        let request = tab.save_request(path);
        self.start_saving(self.tabs[index].id, request);
    }

    fn save_as(&mut self, index: usize) {
        let tab = &self.tabs[index];
        let name = match &tab.path {
            Some(_) => tab.name(),
            None => format!("{}.txt", tab.name()),
        };
        let command = Command::ChooseFileToSave {
            id: tab.id,
            folder: self.folder(),
            name,
        };
        self.commands.push(command);
    }

    /// Where dialogs start: the folder of the current file.
    fn folder(&self) -> Option<PathBuf> {
        let folder = self.tab().path.as_ref()?.parent()?;
        Some(folder.to_owned())
    }

    fn start_saving(&mut self, id: u64, request: SaveRequest) {
        if let Some(tab) = self.by_id(id) {
            tab.saving = true;
            tab.loading = None; // what is saved is newer than what is read
            files::spawn(&self.jobs, &self.context, move |send| {
                let result = files::save(&request);
                send(Job::Saved(id, Box::new(request), result));
            });
        }
    }

    fn saved(&mut self, id: u64, request: SaveRequest, result: Result<Stamp, SaveProblem>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let tab = &mut self.tabs[index];
        tab.saving = false;
        match result {
            Ok(stamp) => {
                let is_new = tab.path.as_ref() != Some(&request.path);
                tab.stamp = Some(stamp);
                tab.editor.set_saved(request.state);
                tab.format_changed =
                    (tab.encoding, tab.line_ending) != (request.encoding, request.line_ending);
                tab.notices.clear();
                if is_new {
                    tab.path = Some(request.path.clone());
                    tab.rules = Rules::for_file(&request.path);
                }
                self.memory.add_recent(&request.path);
                if is_new {
                    self.update_language(index);
                }
                self.show_message(text().saved);
                self.continue_closing();
            }
            Err(problem) => {
                self.closing = None;
                self.activate(index);
                match problem {
                    SaveProblem::Io(error) => {
                        let tab = &mut self.tabs[index];
                        if error.kind() == std::io::ErrorKind::PermissionDenied {
                            // The name of a new file would be lost otherwise.
                            if tab.path.as_ref() != Some(&request.path) {
                                tab.path = Some(request.path);
                                tab.stamp = None;
                                tab.editor.document.set_never_saved();
                            }
                            tab.notify(Notice::NoPermission);
                        } else {
                            tab.notify(Notice::CannotSave(message(&error)));
                        }
                    }
                    SaveProblem::Changed => {
                        self.dialog = Some(Dialog::Overwrite(id, request));
                    }
                    SaveProblem::Unsupported(position, char) => {
                        let (line, _) = self.tabs[index].editor.line_and_column(position);
                        self.dialog = Some(Dialog::Unsupported {
                            tab: id,
                            request,
                            line,
                            char,
                        });
                    }
                }
            }
        }
    }

    /// Writes to a file that belongs to the system, after Windows has asked.
    fn save_as_administrator(&mut self) {
        let tab = self.tab();
        let Some(path) = tab.path.clone() else { return };
        let mut request = tab.save_request(path);
        request.allow_loss = true;
        let id = tab.id;
        let Some(folder) = settings::state_folder() else {
            return;
        };
        self.tab_mut().saving = true;
        files::spawn(&self.jobs, &self.context, move |send| {
            let copy = folder.join(format!("{id}-{}.copy", std::process::id()));
            let work = || -> Result<Stamp, SaveProblem> {
                std::fs::create_dir_all(&folder)?;
                files::save(&SaveRequest {
                    path: copy.clone(),
                    expected: Expected::Anything,
                    ..request.clone()
                })?;
                platform::run_as_administrator(&[
                    "--write-file".as_ref(),
                    copy.as_os_str(),
                    request.path.as_os_str(),
                ])?;
                Ok(Stamp::of(&request.path)?)
            };
            let result = work();
            let _ = std::fs::remove_file(&copy);
            send(Job::Saved(id, Box::new(request), result));
        });
    }

    /// Looks whether other programs have changed the open files.
    fn check_files(&mut self) {
        let files: Vec<(u64, PathBuf)> = self
            .tabs
            .iter()
            .filter(|tab| tab.stamp.is_some() && !tab.saving && tab.loading.is_none())
            .filter_map(|tab| Some((tab.id, tab.path.clone()?)))
            .collect();
        if files.is_empty() {
            return;
        }
        files::spawn(&self.jobs, &self.context, move |send| {
            let stamps = files
                .into_iter()
                .filter_map(|(id, path)| match Stamp::of(&path) {
                    Ok(stamp) => Some((id, Some(stamp))),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some((id, None)),
                    Err(_) => None, // a network drive that is away for a moment
                })
                .collect();
            send(Job::Stamps(stamps));
        });
    }

    fn compare_stamps(&mut self, stamps: Vec<(u64, Option<Stamp>)>) {
        for (id, stamp) in stamps {
            let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
                continue;
            };
            let tab = &mut self.tabs[index];
            if tab.saving || tab.loading.is_some() {
                continue;
            }
            match stamp {
                Some(stamp) if tab.stamp == Some(stamp) => {
                    tab.dismiss(&Notice::DeletedOnDisk);
                }
                Some(_) if tab.is_modified() => tab.notify(Notice::ChangedOnDisk),
                // Nothing is lost, and the old text can be brought back with Undo.
                Some(_) => self.reload(index, None),
                None => tab.notify(Notice::DeletedOnDisk),
            }
        }
    }

    fn reload(&mut self, index: usize, encoding: Option<Encoding>) {
        let encoding = encoding.or(Some(self.tabs[index].encoding));
        let editor = &self.tabs[index].editor;
        let target = if editor.buffer().len() < 64 << 20 {
            Target::Start // the cursor stays where it is
        } else {
            let primary = editor.primary();
            Target::View(primary.anchor, primary.head, editor.view.top_line())
        };
        self.load(index, target, encoding, true);
    }

    // Closing.

    fn close_tabs(&mut self, tabs: Vec<u64>, quit: bool) {
        let modified: Vec<u64> = self
            .tabs
            .iter()
            .filter(|tab| tabs.contains(&tab.id) && tab.has_unsaved_text())
            .map(|tab| tab.id)
            .collect();
        if modified.is_empty() || quit && self.settings.restore_session {
            self.finish_closing(&tabs, quit);
        } else {
            if let [id] = modified[..]
                && let Some(index) = self.tabs.iter().position(|tab| tab.id == id)
            {
                self.activate(index);
            }
            self.dialog = Some(Dialog::SaveChanges {
                modified,
                closing: tabs,
                quit,
            });
        }
    }

    /// Saves the next file that is to be closed, or closes the tabs if all are saved.
    fn continue_closing(&mut self) {
        let Some(closing) = &self.closing else { return };
        let next = self
            .tabs
            .iter()
            .position(|tab| closing.tabs.contains(&tab.id) && tab.has_unsaved_text());
        match next {
            Some(index) if self.tabs[index].saving => {}
            Some(index) => {
                self.activate(index);
                self.save(index);
            }
            None => {
                if let Some(Closing { tabs, quit }) = self.closing.take() {
                    self.finish_closing(&tabs, quit);
                }
            }
        }
    }

    fn finish_closing(&mut self, tabs: &[u64], quit: bool) {
        if !quit {
            self.remove_tabs(tabs);
            return;
        }
        self.memory.save();
        if self.settings.background && !self.settings.restore_session {
            let all: Vec<u64> = self.tabs.iter().map(|tab| tab.id).collect();
            self.remove_tabs(&all);
            if let Some(store) = self.store.take() {
                store.delete();
            }
            self.restored.drain(..).for_each(Orphan::delete);
            self.closed.clear();
            self.page = None;
            self.find.close();
            self.hidden = true;
            self.commands.push(Command::StayInBackground);
            return;
        }
        if let Err(error) = self.end_session(true) {
            crate::trace(format_args!("session not kept: {error}"));
            let unsaved = self.tabs.iter().filter(|tab| tab.has_unsaved_text());
            let modified: Vec<u64> = unsaved.map(|tab| tab.id).collect();
            if !modified.is_empty() {
                // The texts exist only here, so this asks as without a session.
                let text = text().not_kept;
                self.errors.push(format!("{text} {}", message(&error)));
                self.dialog = Some(Dialog::SaveChanges {
                    modified,
                    closing: tabs.to_vec(),
                    quit,
                });
                return;
            }
            // Only the list of the files is lost. An old one must not come back.
            if let Some(store) = self.store.take() {
                store.delete();
            }
        }
        self.commands.push(Command::Close);
    }

    fn remove_tabs(&mut self, tabs: &[u64]) {
        let current = self.tab().id;
        for tab in &self.tabs {
            if tabs.contains(&tab.id)
                && tab.stamp.is_some()
                && let Some(path) = &tab.path
            {
                let primary = tab.editor.primary();
                let target = Target::View(primary.anchor, primary.head, tab.editor.view.top_line());
                self.closed.push((path.clone(), target));
            }
        }
        let before = self.active - {
            let removed = self.tabs[..self.active].iter();
            removed.filter(|tab| tabs.contains(&tab.id)).count()
        };
        self.tabs.retain(|tab| !tabs.contains(&tab.id));
        if self.tabs.is_empty() {
            self.new_tab();
        }
        let index = self.tabs.iter().position(|tab| tab.id == current);
        self.activate(index.unwrap_or(before));
    }

    // Recovery.

    /// Reopens what the last program has left, or offers it after a crash.
    fn take_over_sessions(&mut self) {
        for orphan in store::orphans() {
            if self.settings.restore_session {
                self.restore(orphan);
            } else if orphan.has_unsaved_text() {
                // Also after a normal end, if sessions were on then and are off now.
                self.orphans.push(orphan);
            } else {
                orphan.delete();
            }
        }
    }

    fn restore(&mut self, orphan: Orphan) {
        let first = self.tabs.len();
        let mut is_complete = true;
        for saved in &orphan.session.tabs {
            if let Err(error) = self.restore_tab(&orphan, saved) {
                is_complete = false;
                let name = saved.path.as_deref().map(|path| path.display().to_string());
                let name = name.unwrap_or_else(|| text().untitled.to_owned());
                let text = fill(text().cannot_open, &[&name]);
                self.errors.push(format!("{text} {}", message(&error)));
            }
        }
        // Until the next backup, the texts exist only in this program.
        for tab in &mut self.tabs[first..] {
            tab.keep_at = tab.is_modified().then(Instant::now);
        }
        if first < self.tabs.len() {
            let last = self.tabs.len() - 1;
            self.activate((first + orphan.session.active).min(last));
        }
        self.keep_now();
        // A text that could not be read stays on the disk.
        if is_complete {
            self.restored.push(orphan);
            self.delete_restored();
        }
    }

    /// Deletes the copies of reopened sessions once their texts are in the own folder.
    fn delete_restored(&mut self) {
        let is_kept = |tab: &Tab| !tab.has_unsaved_text() || tab.kept.is_some();
        if self.tabs.iter().all(is_kept) {
            self.restored.drain(..).for_each(Orphan::delete);
        }
    }

    fn restore_tab(&mut self, orphan: &Orphan, saved: &SavedTab) -> std::io::Result<()> {
        let text = saved.text.as_ref().map(|name| orphan.text(name));
        let text = text.transpose()?;
        if text.is_none() && saved.path.is_none() {
            return Ok(());
        }
        let mut tab = Tab::new(self.next_id, saved.number, &self.settings);
        self.next_id += 1;
        tab.path = saved.path.clone();
        tab.encoding = saved.encoding;
        tab.line_ending = saved.line_ending;
        tab.language = saved.language.clone();
        let index = self.tabs.len();
        let target = Target::View(saved.anchor, saved.head, saved.top_line);
        if let Some(buffer) = text {
            tab.editor = crate::editor::Editor::new(buffer);
            tab.editor.document.set_never_saved();
            if let Some(path) = &tab.path {
                tab.rules = Rules::for_file(path);
                // Other programs may have worked on the file since then.
                tab.stamp = saved.stamp;
                match Stamp::of(path) {
                    Ok(now) if saved.stamp != Some(now) => tab.notify(Notice::ChangedOnDisk),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        tab.notify(match saved.stamp {
                            Some(_) => Notice::DeletedOnDisk,
                            None => Notice::DoesNotExist,
                        });
                    }
                    _ => {}
                }
            }
            tab.set_options(&self.settings);
            tab.editor.select(saved.anchor, saved.head);
            tab.editor.view.set_top_line(saved.top_line);
            self.tabs.push(tab);
            self.update_language(index);
        } else if tab.path.is_some() {
            self.tabs.push(tab);
            self.load(index, target, Some(saved.encoding), false);
        }
        Ok(())
    }

    fn session(&self, clean: bool) -> Session {
        Session {
            clean,
            active: self.active,
            tabs: self
                .tabs
                .iter()
                .filter(|tab| !tab.is_unused())
                .map(Tab::saved_tab)
                .collect(),
        }
    }

    /// Writes texts that are not saved to the recovery folder, a while after they were changed.
    fn keep(&mut self) {
        const DELAY: Duration = Duration::from_secs(4);
        const DELAY_LARGE: Duration = Duration::from_secs(60);
        let now = Instant::now();
        let mut is_due = false;
        for tab in &mut self.tabs {
            let version = tab.editor.document.version();
            if !tab.has_unsaved_text() || tab.kept == Some(version) {
                tab.keep_at = None;
                continue;
            }
            let delay = if tab.editor.buffer().len() < 16 << 20 {
                DELAY
            } else {
                DELAY_LARGE
            };
            let due = *tab.keep_at.get_or_insert(now + delay);
            if due <= now {
                is_due = true;
            } else {
                self.context.request_repaint_after(due - now);
            }
        }
        if is_due {
            self.keep_now();
        }
    }

    /// Tries it again after an error, but not all the time.
    fn keep_later(&mut self, tabs: &[u64]) {
        if tabs.is_empty() {
            return;
        }
        let time = Instant::now() + KEEP_AGAIN;
        for tab in self.tabs.iter_mut().filter(|tab| tabs.contains(&tab.id)) {
            tab.keep_at = Some(time);
        }
        self.context.request_repaint_after(KEEP_AGAIN);
    }

    fn keep_now(&mut self) {
        if self.keeping || !self.tabs.iter().any(Tab::has_unsaved_text) {
            return;
        }
        let session = self.session(false);
        let writer = self.open_store().and_then(|store| {
            store.write_list(&session)?;
            Ok(store.writer())
        });
        let texts: Vec<(u64, u64, Buffer)> = self
            .tabs
            .iter()
            .filter(|tab| tab.has_unsaved_text())
            .map(|tab| (tab.id, tab.editor.document.version(), tab))
            .filter(|(_, version, tab)| tab.kept != Some(*version))
            .map(|(id, version, tab)| (id, version, tab.editor.buffer().clone()))
            .collect();
        let writer = match writer {
            Ok(writer) => writer,
            Err(error) => {
                crate::trace(format_args!("no recovery folder: {error}"));
                let tabs: Vec<u64> = texts.iter().map(|(id, ..)| *id).collect();
                self.keep_later(&tabs);
                return;
            }
        };
        self.keeping = true;
        files::spawn(&self.jobs, &self.context, move |send| {
            let (mut written, mut failed) = (Vec::new(), Vec::new());
            for (id, version, buffer) in texts {
                match writer.write(&format!("{id}.txt"), &buffer) {
                    Ok(()) => written.push((id, version)),
                    Err(error) => {
                        crate::trace(format_args!("no recovery copy of tab {id}: {error}"));
                        failed.push(id);
                    }
                }
            }
            send(Job::Kept { written, failed });
        });
    }

    fn open_store(&mut self) -> std::io::Result<&Store> {
        let store = match self.store.take() {
            Some(store) => store,
            None => Store::create()?,
        };
        Ok(self.store.insert(store))
    }

    /// The last work before the process ends. After an error, the program can go on.
    fn end_session(&mut self, asked: bool) -> std::io::Result<()> {
        let restore = self.settings.restore_session;
        let has_text = self.tabs.iter().any(Tab::has_unsaved_text);
        // Without a chance to ask, the texts are kept as after a crash.
        if restore || !asked && has_text {
            let session = self.session(restore);
            let texts: Vec<(String, Buffer)> = self
                .tabs
                .iter()
                .filter_map(|tab| Some((tab.saved_tab().text?, tab.editor.buffer().clone())))
                .collect();
            self.open_store()?.write_all(&session, &texts)?;
            if let Some(store) = self.store.take() {
                store.leave();
            }
        } else if let Some(store) = self.store.take() {
            store.delete();
        }
        self.restored.drain(..).for_each(Orphan::delete);
        Ok(())
    }

    // Look.

    fn show_message(&mut self, text: &str) {
        let time = self.context.input(|input| input.time);
        self.message = Some((text.to_owned(), time + 4.0));
        self.context.request_repaint_after(Duration::from_secs(4));
    }

    /// Applies changed settings and writes them to the file.
    fn settings_changed(&mut self, old: &Settings) {
        set_language(&self.settings);
        self.restyle();
        if self.settings.font != old.font {
            let hinting = self.system.smoothing.hinting;
            fonts::install(&self.context, self.settings.font.as_ref(), hinting);
        }
        if self.settings.compact != old.compact {
            let command = Command::SetOwnTitleBar(self.settings.compact);
            self.commands.push(command);
            self.areas = platform::TitleBarAreas::default();
        }
        let options = |s: &Settings| {
            let widths = (s.tab_width, s.indent_width, s.indent_with_tabs);
            (widths, s.detect_indentation, s.auto_indent, s.auto_close)
        };
        if options(&self.settings) != options(old) {
            for tab in &mut self.tabs {
                tab.set_options(&self.settings);
            }
        }
        if self.settings.spelling_languages != old.spelling_languages {
            self.spelling = Spelling::default();
        }
        if let Err(error) = self.settings.save() {
            let file = settings::file().unwrap_or_default();
            let text = fill(text().cannot_save, &[&file.display()]);
            self.errors = vec![format!("{text} {}", message(&error))];
        }
        self.context.request_repaint();
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let old = self.settings.clone();
        change(&mut self.settings);
        if self.settings != old {
            self.settings_changed(&old);
        }
    }

    fn restyle(&mut self) {
        self.theme = make_theme(&self.settings, &self.system);
        if !self.focused {
            self.theme = self.theme.clone().without_focus();
        }
        self.look = make_look(&self.settings, &self.memory, &self.theme, &self.system);
        self.theme.apply(&self.context, &self.system);
        self.commands.push(window_colors(&self.theme));
    }

    fn zoom(&mut self, change: Option<i32>) {
        self.memory.zoom = change.map_or(0, |step| (self.memory.zoom + step).clamp(-10, 40));
        self.look = make_look(&self.settings, &self.memory, &self.theme, &self.system);
    }

    fn fonts_wanted(&mut self) {
        if self.fonts.is_empty() {
            files::spawn(&self.jobs, &self.context, |send| {
                send(Job::Fonts(fonts::monospaced()));
            });
        }
    }

    // Actions.

    fn is_enabled(&self, action: Action) -> bool {
        let tab = self.tab();
        let editor = &tab.editor;
        let has_path = tab.path.is_some();
        // Nothing changes while it cannot be seen.
        let read_only = editor.read_only || tab.reader.is_some();
        match action {
            Action::Undo => editor.document.can_undo() && !read_only,
            Action::Redo => editor.document.can_redo() && !read_only,
            Action::Preview => self.has_preview(),
            Action::Copy => tab.reader.as_ref().is_none_or(|r| r.has_selection()),
            Action::Save => {
                // Nothing to write, and writing could still change line endings.
                let is_same = editor.read_only && !tab.is_modified() && tab.stamp.is_some();
                tab.loading.is_none() && !tab.saving && !is_same
            }
            Action::ReadOnly => tab.loading.is_none(),
            Action::SaveAll => self.tabs.iter().any(Tab::is_modified),
            Action::SaveAs => tab.loading.is_none() && !tab.is_protected(),
            Action::Print | Action::Statistics => tab.loading.is_none(),
            Action::Reload => has_path && tab.loading.is_none(),
            Action::CopyPath | Action::ShowInFolder => has_path,
            Action::CloseOthers | Action::NextTab | Action::PreviousTab => 1 < self.tabs.len(),
            Action::ReopenTab => !self.closed.is_empty(),
            Action::NextBookmark | Action::PreviousBookmark | Action::ClearBookmarks => {
                editor.has_bookmarks()
            }
            Action::ToggleComment => {
                !read_only && editor.language().is_some_and(|l| l.has_comments())
            }
            Action::Cut
            | Action::Paste
            | Action::PasteMarkdown
            | Action::DuplicateLines
            | Action::DeleteLines
            | Action::MoveLinesUp
            | Action::MoveLinesDown
            | Action::JoinLines
            | Action::Indent
            | Action::Outdent
            | Action::SortLines
            | Action::SortLinesDescending
            | Action::RemoveDuplicateLines
            | Action::RemoveEmptyLines
            | Action::TrimTrailing
            | Action::Uppercase
            | Action::Lowercase
            | Action::Capitalize
            | Action::TabsToSpaces
            | Action::SpacesToTabs
            | Action::InsertDateTime
            | Action::CompleteWord => !read_only,
            _ => true,
        }
    }

    /// Whether a setting is on, for the mark in the menu.
    fn is_on(&self, action: Action) -> bool {
        match action {
            Action::ToggleWrap => self.settings.wrap,
            Action::ToggleLineNumbers => self.settings.line_numbers,
            Action::ToggleWhitespace => self.settings.whitespace,
            Action::ToggleToolbar => self.settings.toolbar && !self.settings.compact,
            Action::ToggleStatusBar => self.settings.status_bar,
            Action::FullScreen => self.full_screen,
            Action::AlwaysOnTop => self.on_top,
            Action::ReadOnly => self.tab().editor.read_only,
            Action::SpellCheck => self.settings.spelling,
            Action::Preview => self.tab().reader.is_some(),
            _ => false,
        }
    }

    fn run(&mut self, ui: &Ui, action: Action) {
        if !self.is_enabled(action) {
            let can_change = !self.tab().editor.read_only && self.tab().reader.is_none();
            if action == Action::ToggleComment && can_change {
                // The keys give no other sign that this is not possible.
                self.show_message(text().no_comments);
            }
            return;
        }
        self.focus_editor = true;
        self.completion = None;
        let active = self.active;
        if needs_text(action) {
            self.tab_mut().reader = None;
        }
        if let Some(reader) = &mut self.tab_mut().reader {
            match action {
                Action::SelectAll => return reader.select_all(),
                Action::Copy => return ui.ctx().copy_text(reader.selected_text()),
                _ => {}
            }
        }
        match action {
            Action::New => {
                self.new_tab();
            }
            Action::NewWindow => self.commands.push(Command::NewWindow(Vec::new())),
            Action::Open => self.commands.push(Command::ChooseFilesToOpen {
                folder: self.folder(),
                encoding: None,
            }),
            Action::Save => self.save(active),
            Action::SaveAs => self.save_as(active),
            Action::SaveAll => {
                for index in 0..self.tabs.len() {
                    if self.tabs[index].is_modified() {
                        self.save(index);
                    }
                }
            }
            Action::Reload => {
                if self.tab().is_modified() {
                    self.dialog = Some(Dialog::Reload(self.tab().id));
                } else {
                    self.reload(active, None);
                }
            }
            Action::Print => {
                let tab = self.tab();
                let font = self.settings.font.as_ref();
                let job = PrintJob {
                    name: tab.name(),
                    text: tab.editor.buffer().clone(),
                    font: font.map_or("Consolas", |font| &font.name).to_owned(),
                    tab_width: tab.editor.options.tab_width,
                    line_numbers: self.settings.line_numbers,
                };
                self.commands.push(Command::Print(job));
            }
            Action::CopyPath => {
                if let Some(path) = &self.tab().path {
                    self.context.copy_text(path.display().to_string());
                }
            }
            Action::ShowInFolder => {
                if let Some(path) = self.tab().path.clone() {
                    self.commands.push(Command::ShowInFolder(path));
                }
            }
            Action::CloseTab => self.close_tabs(vec![self.tab().id], false),
            Action::CloseOthers => {
                let current = self.tab().id;
                let ids = self.tabs.iter().map(|tab| tab.id);
                self.close_tabs(ids.filter(|id| *id != current).collect(), false);
            }
            Action::ReopenTab => {
                if let Some((path, target)) = self.closed.pop() {
                    self.open_file(&path, target, None);
                }
            }
            Action::Quit => self.quit(),
            Action::Copy => self.tab().editor.copy_to_clipboard(ui),
            Action::Cut => {
                let editor = &mut self.tab_mut().editor;
                editor.copy_to_clipboard(ui);
                editor.cut();
            }
            Action::Paste => self.commands.push(Command::Paste),
            Action::PasteMarkdown => self.commands.push(Command::ReadFormatted),
            Action::Find => self.open_find(false),
            Action::Replace => self.open_find(true),
            Action::FindNext => self.find_next(false),
            Action::FindPrevious => self.find_next(true),
            Action::GoToLine => self.dialog = Some(Dialog::GoToLine(String::new())),
            Action::AddCaretAbove | Action::AddCaretBelow => {
                let up = action == Action::AddCaretAbove;
                let painter = ui.painter();
                let editor = &mut self.tabs[active].editor;
                editor.add_cursor(painter, &self.look, up);
            }
            Action::InsertDateTime => {
                let time = platform::date_and_time();
                self.tab_mut().editor.insert(&time);
            }
            Action::CompleteWord => self.start_completion(),
            Action::ToggleWrap => self.change_settings(|s| s.wrap = !s.wrap),
            Action::ToggleLineNumbers => {
                self.change_settings(|s| s.line_numbers = !s.line_numbers);
            }
            Action::ToggleWhitespace => self.change_settings(|s| s.whitespace = !s.whitespace),
            Action::ZoomIn => self.zoom(Some(1)),
            Action::ZoomOut => self.zoom(Some(-1)),
            Action::ZoomReset => self.zoom(None),
            Action::FullScreen => {
                self.full_screen = !self.full_screen;
                self.commands.push(Command::SetFullScreen(self.full_screen));
            }
            Action::AlwaysOnTop => {
                self.on_top = !self.on_top;
                self.commands.push(Command::SetOnTop(self.on_top));
            }
            Action::ToggleToolbar => self.change_settings(|s| {
                if s.compact {
                    (s.compact, s.toolbar) = (false, true);
                } else {
                    s.toolbar = !s.toolbar;
                }
            }),
            Action::ToggleStatusBar => self.change_settings(|s| s.status_bar = !s.status_bar),
            Action::NextTab => self.activate((active + 1) % self.tabs.len()),
            Action::PreviousTab => {
                self.activate((active + self.tabs.len() - 1) % self.tabs.len());
            }
            Action::ReadOnly => {
                let editor = &mut self.tab_mut().editor;
                editor.read_only = !editor.read_only;
            }
            Action::Preview => self.toggle_preview(),
            Action::SpellCheck => self.change_settings(|s| s.spelling = !s.spelling),
            Action::Statistics => self.open_statistics(),
            Action::Settings => {
                self.page = match self.page {
                    Some(_) => None,
                    None => Some(Page::default()),
                };
                self.fonts_wanted();
            }
            Action::About => self.dialog = Some(Dialog::About),
            _ => {
                self.tab_mut().editor.run(action);
            }
        }
    }

    fn paste_markdown(&mut self, html: Option<&str>) {
        let text = html.map(|html| markup::write::markdown(&markup::html::read(html)));
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            // The text that everything else would get.
            self.commands.push(Command::Paste);
            return;
        };
        if !self.is_enabled(Action::PasteMarkdown) {
            return;
        }
        let was_unused = self.tab().is_unused();
        self.completion = None;
        self.tab_mut().editor.paste(text.trim_end(), false);
        if was_unused && self.tab().language.is_none() {
            self.tab_mut().language = Some("Markdown".to_owned());
            self.update_language(self.active);
        }
    }

    fn quit(&mut self) {
        let tabs = self.tabs.iter().map(|tab| tab.id).collect();
        self.close_tabs(tabs, true);
    }

    /// Runs the actions of pressed keys and takes the keys away from everything else.
    fn shortcuts(&mut self, ui: &Ui) {
        if self.menu.is_some() || self.dialog.is_some() || self.bar_entry.is_some() {
            return;
        }
        if self.page.as_ref().is_some_and(Page::wants_keys) {
            return;
        }
        let focus = ui.memory(egui::Memory::focused);
        let in_field = focus.is_some() && focus != self.editor_id;
        let mut actions = Vec::new();
        let mut letter = None;
        ui.input_mut(|input| {
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                let shortcut = Shortcut::new(*key, *modifiers);
                if let Some(action) = self.settings.shortcuts.action(shortcut) {
                    // Text fields have their own ones, and the clipboard comes as other events.
                    let is_text = matches!(
                        action,
                        Action::Undo
                            | Action::Redo
                            | Action::SelectAll
                            | Action::Cut
                            | Action::Copy
                            | Action::Paste
                            | Action::PasteMarkdown
                    );
                    let is_clipboard = is_clipboard_key(shortcut);
                    if is_text && in_field || is_clipboard {
                        return true;
                    }
                    actions.push(action);
                    return false;
                }
                if modifiers.alt && !modifiers.command && !modifiers.shift {
                    letter = letter.or(Some(*key));
                }
                true
            });
        });
        for action in actions {
            if self.page.is_some() {
                self.page = None;
                self.focus_editor = true;
                if matches!(action, Action::Settings | Action::CloseTab) {
                    continue;
                }
            }
            self.run(ui, action);
        }
        if let Some(key) = letter {
            self.open_bar_menu_by_letter(key.name());
        }
    }

    // The window.

    fn update_window(&mut self) {
        let tab = self.tab();
        let mark = if tab.is_modified() { "*" } else { "" };
        let mut title = format!("{mark}{} – rWrite", tab.name());
        if tab.editor.read_only && tab.loading.is_none() {
            title = format!("{} [{}] – rWrite", tab.name(), text().read_only);
        }
        if self.title != title {
            self.title.clone_from(&title);
            self.commands.push(Command::SetTitle(title));
        }
    }

    fn editor_ui(&mut self, ui: &mut Ui, rect: Rect) {
        let mut ui = ui.new_child(
            UiBuilder::new()
                .id_salt(("editor", self.tab().id))
                .max_rect(rect),
        );
        let ui = &mut ui;
        if self.tab().reader.is_some() {
            self.reader_ui(ui, rect);
            return;
        }
        self.completion_keys(ui);
        let version = self.tab().editor.document.version();
        let cursor = self.tab().editor.primary().head;
        let spelling_on = self.settings.spelling && self.tab().loading.is_none();
        if spelling_on {
            self.spelling.start(&self.settings.spelling_languages);
        }
        // The match that was found last must be visible while the field has the keyboard.
        let colors = &self.theme.editor;
        self.look.selection_inactive = if self.find.is_open() && self.focused {
            colors.selection
        } else {
            colors.selection_inactive
        };
        let mut check = |line: &str| self.spelling.wrong_words(line);
        let mut extras = Extras {
            found: self.find.shown(),
            spelling: spelling_on.then_some(&mut check),
        };
        let editor = &mut self.tabs[self.active].editor;
        let output = editor.ui(ui, &self.look, &mut extras);
        self.editor_id = output.id;
        if let Some(id) = output.id {
            let focus = ui.memory(egui::Memory::focused);
            let is_free = self.menu.is_none() && self.dialog.is_none() && self.page.is_none();
            if is_free && (self.focus_editor || focus.is_none()) {
                ui.memory_mut(|memory| memory.request_focus(id));
                self.focus_editor = false;
            }
        }
        if output.zoom != 0.0 {
            self.zoom(Some(if 0.0 < output.zoom { 1 } else { -1 }));
        }
        if let Some(url) = output.open_url {
            self.commands.push(Command::OpenUrl(url));
        }
        if let Some(pos) = output.context_menu {
            let entries = self.context_menu();
            let anchor = Rect::from_min_size(pos, egui::Vec2::ZERO);
            self.menu = Some(OpenMenu::new(MenuKind::Context, anchor, entries, false));
        }
        self.show_completion(ui, output.caret, version, cursor);
    }
}

/// Keys that the shell turns into events for the clipboard.
fn is_clipboard_key(shortcut: Shortcut) -> bool {
    use egui::Key;
    let Shortcut {
        key,
        ctrl,
        shift,
        alt,
    } = shortcut;
    !alt && match key {
        Key::C | Key::X | Key::V | Key::Insert if ctrl => !shift,
        Key::Insert | Key::Delete => shift && !ctrl,
        _ => false,
    }
}

/// Actions that show a place in the text, so that the preview has to go.
fn needs_text(action: Action) -> bool {
    use Action::*;
    matches!(
        action,
        Find | Replace
            | FindNext
            | FindPrevious
            | GoToLine
            | AddNextOccurrence
            | SelectOccurrences
            | AddCaretAbove
            | AddCaretBelow
            | SelectLine
            | GoToBracket
            | ToggleBookmark
            | NextBookmark
            | PreviousBookmark
            | ToggleFold
            | FoldAll
            | UnfoldAll
    )
}

/// Names of files on Windows do not care about upper and lower case.
fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || cfg!(windows)
            && a.as_os_str().len() == b.as_os_str().len()
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// From printer's points to the units of egui.
fn font_size(settings: &Settings, memory: &Memory) -> f32 {
    (settings.font_size + memory.zoom as f32).clamp(4.0, 96.0) * 4.0 / 3.0
}

fn make_look(settings: &Settings, memory: &Memory, theme: &Theme, system: &SystemTheme) -> Look {
    let colors = &theme.editor;
    Look {
        font: egui::FontId::monospace(font_size(settings, memory)),
        is_thin: fonts::is_thin(settings.font.as_ref()),
        line_spacing: settings.line_spacing,
        wrap: settings.wrap,
        line_numbers: settings.line_numbers,
        whitespace: settings.whitespace,
        indent_guides: settings.indent_guides,
        highlight_line: settings.highlight_line,
        highlight_occurrences: settings.highlight_occurrences,
        fold_marks: settings.fold_marks,
        change_marks: settings.change_marks,
        minimap: settings.minimap,
        scroll_past_end: settings.scroll_past_end,
        smooth_scrolling: settings.smooth_scrolling && system.animations,
        ruler: Some(settings.ruler).filter(|column| *column != 0),
        caret_width: 1.5,
        caret_blink: system.caret_blink,
        text: colors.text,
        background: theme.content,
        gutter_text: colors.gutter,
        gutter_current: colors.gutter_current,
        current_line: colors.current_line,
        selection: colors.selection,
        selection_inactive: colors.selection_inactive,
        selected_text: colors.selected_text,
        caret: colors.text,
        found: colors.found,
        occurrence: colors.occurrence,
        bracket: colors.gutter,
        faint: colors.faint,
        changed: colors.changed,
        saved: colors.saved,
        accent: theme.accent,
        on_accent: theme.on_accent,
        misspelled: theme.error,
        scroll: colors.scroll,
        shadow: theme.shadow(),
        styles: colors.styles.clone(),
    }
}

impl Program for App {
    fn event(&mut self, event: Event) {
        match event {
            Event::Open(files) => {
                let is_start = files.is_empty();
                self.dialog = None;
                self.page = None;
                if is_start && !self.tab().is_unused() {
                    self.new_tab();
                }
                self.hidden = false;
                self.focus_editor = true;
                self.open(files);
            }
            Event::CloseRequested => {
                self.page = None;
                self.quit();
            }
            Event::MenuKey => {
                if self.dialog.is_none() {
                    let is_open = self.menu.take().is_some() || self.bar_entry.is_some();
                    self.bar_entry = (!is_open).then_some(0);
                }
            }
            Event::SystemThemeChanged(system) => {
                if self.system != system {
                    self.system = system;
                    self.restyle();
                }
            }
            Event::SessionEnding => {
                self.memory.save();
                if let Err(error) = self.end_session(false) {
                    crate::trace(format_args!("session not kept: {error}"));
                }
            }
            Event::WindowMoved(placement) => {
                self.maximized = placement.maximized;
                self.memory.placement = Some(placement);
            }
            Event::OpenChosen(files, encoding) => {
                for file in files {
                    self.open_file(&file, Target::Start, encoding);
                }
                self.open(Vec::new());
            }
            Event::SaveChosen(id, path) => {
                let same = |tab: &Tab| {
                    tab.id != id && tab.path.as_deref().is_some_and(|p| same_path(p, &path))
                };
                if self.tabs.iter().any(same) {
                    // Two tabs with the same file would overwrite each other.
                    let name = path.display().to_string();
                    self.errors.push(fill(text().open_elsewhere, &[&name]));
                    self.closing = None;
                } else if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    tab.clean_up(&Rules::for_file(&path), &self.settings);
                    let request = tab.save_request(path);
                    self.start_saving(id, request);
                }
            }
            Event::SaveCancelled => self.closing = None,
            Event::Formatted(html) => self.paste_markdown(html.as_deref()),
            Event::Focused(focused) => {
                if self.focused != focused {
                    self.focused = focused;
                    self.restyle();
                }
                if focused {
                    self.check_files();
                }
            }
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        widgets::watch_keyboard(ui);
        while let Ok(job) = self.results.try_recv() {
            self.handle_job(job);
        }
        self.shortcuts(ui);
        self.show_menu(ui);
        self.show_dialog(ui);

        let mut rest = ui.max_rect();
        let many_tabs = 1 < self.tabs.len() || self.settings.always_show_tabs;
        let compact = self.settings.compact && !self.full_screen;
        let toolbar = theme::ToolbarSize::new(self.settings.toolbar_size).height;
        let mut colored = rest;
        if self.theme.mica {
            // Only what is below the bars has a color. It begins at a whole pixel, so that nothing
            // shines through between two areas.
            colored.min.y += if compact {
                theme::TITLE_BAR
            } else {
                let toolbar = if self.settings.toolbar { toolbar } else { 0.0 };
                let tabs = if many_tabs { theme::TAB_BAR } else { 0.0 };
                theme::MENU_BAR + toolbar + tabs
            };
            let scale = ui.pixels_per_point();
            colored.min.y = (colored.min.y * scale).floor() / scale;
        }
        ui.painter().rect_filled(colored, 0.0, self.theme.chrome);
        let mut take = |height: f32| {
            let part = rest.with_max_y(rest.min.y + height);
            rest.min.y += height;
            part
        };
        if compact {
            let rect = take(theme::TITLE_BAR);
            self.title_bar(ui, rect);
            let rect = take(theme::MENU_BAR + 4.0);
            ui.painter().rect_filled(rect, 0.0, self.theme.content);
            self.menu_bar(ui, rect);
        } else {
            let rect = take(theme::MENU_BAR);
            self.menu_bar(ui, rect);
            if self.settings.toolbar {
                let rect = take(toolbar);
                self.toolbar(ui, rect);
            }
            if many_tabs {
                let rect = take(theme::TAB_BAR);
                self.tab_bar(ui, rect);
            }
        }
        if self.page.is_some() {
            self.settings_page(ui, rest);
        } else {
            if self.settings.status_bar {
                let rect = rest.with_min_y(rest.max.y - theme::STATUS_BAR);
                rest.max.y = rect.min.y;
                self.status_bar(ui, rect);
            }
            let height = self.find.height();
            if height != 0.0 {
                let rect = rest.with_min_y(rest.max.y - height);
                rest.max.y = rect.min.y;
                self.find_bar(ui, rect);
            }
            rest.min.y = self.notices(ui, rest);
            // Some space above the first line.
            ui.painter().rect_filled(rest, 0.0, self.theme.content);
            self.editor_ui(ui, rest.with_min_y(rest.min.y + 5.0));
            let line = egui::Stroke::new(1.0, self.theme.divider);
            if self.settings.compact || !many_tabs {
                ui.painter().hline(rest.x_range(), rest.min.y + 0.5, line);
            }
            ui.painter().hline(rest.x_range(), rest.max.y - 0.5, line);
        }
        self.keep();
        self.check_for_updates();
        self.update_window();
    }

    fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    fn background(&self) -> Color32 {
        self.theme.background()
    }
}
