//! Runs the whole program without a window: for tests, and for pictures of all its parts.
//!
//! `RWRITE_PICTURES=<folder> cargo test pictures` writes the pictures as PPM files, which
//! `tools/pictures.py` turns into PNG files.

use std::path::{Path, PathBuf};

use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, pos2};

use super::App;
use crate::{
    actions::Action,
    platform::{Command, Program},
    settings::Settings,
};

pub struct Bench {
    pub app: App,
    pub context: Context,
    time: f64,
    size: Vec2,
    scale: f32,
    painter: egui_software::Painter,
    pixels: Vec<u32>,
    pub commands: Vec<Command>,
    focused: bool,
}

impl Bench {
    pub fn new(settings: Settings) -> Self {
        Self::with_size(settings, Vec2::new(900.0, 600.0), 1.0)
    }

    pub fn with_size(settings: Settings, size: Vec2, scale: f32) -> Self {
        let context = Context::default();
        let app = App::for_test(&context, settings);
        let mut bench = Self {
            app,
            context,
            time: 0.0,
            size,
            scale,
            painter: egui_software::Painter::new(),
            pixels: Vec::new(),
            commands: Vec::new(),
            focused: true,
        };
        bench.frame(Vec::new());
        bench.frame(Vec::new());
        bench
    }

    pub fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            max_texture_side: Some(8192),
            time: Some(self.time),
            events,
            focused: self.focused,
            ..egui::RawInput::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(self.scale);
        }
        let app = &mut self.app;
        let output = self.context.run_ui(input, |ui| app.frame(ui));
        self.paint(output);
        self.commands.extend(self.app.take_commands());
        // What the shell would do right after the frame.
        for command in &self.commands {
            if let Command::Close = command {
                return;
            }
        }
    }

    fn paint(&mut self, output: egui::FullOutput) {
        let mut textures = output.textures_delta;
        for (id, deltas) in &textures.set {
            for delta in deltas {
                self.painter.set_texture(*id, delta);
            }
        }
        let width = (self.size.x * self.scale) as u32;
        let height = (self.size.y * self.scale) as u32;
        self.pixels.resize(width as usize * height as usize, 0);
        let options = self.context.fonts(|fonts| *fonts.options());
        self.painter.set_text_options(&options);
        let options = self.context.tessellation_options(|options| *options);
        let context = self.context.fonts(|fonts| egui_software::ShapeContext {
            pixels_per_point: self.scale,
            options,
            font_tex_size: fonts.font_image_resolution(),
            prepared_discs: fonts.texture_atlas().prepared_discs(),
        });
        let mut target =
            egui_software::Target::new(&mut self.pixels, width, height).expect("right size");
        let background = self.app.background();
        if !background.is_opaque() {
            target = target.with_format(egui_software::PixelFormat::Argb);
        }
        self.painter
            .paint_shapes_damaged(&mut target, &context, output.shapes, background, true);
        for id in &textures.free {
            self.painter.free_texture(*id);
        }
        textures.clear();
    }

    pub fn focus(&mut self, focused: bool) {
        self.focused = focused;
        self.app.event(crate::platform::Event::Focused(focused));
        self.frame(vec![Event::WindowFocused(focused)]);
        self.settle();
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    }

    pub fn text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
    }

    pub fn click_with(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(Vec::new());
    }

    pub fn click(&mut self, x: f32, y: f32) {
        self.click_with(pos2(x, y), PointerButton::Primary);
    }

    pub fn run(&mut self, action: Action) {
        let shortcut = self.app.settings.shortcuts.of(action).first().copied();
        let shortcut = shortcut.expect("has a shortcut");
        self.key(
            shortcut.key,
            Modifiers {
                alt: shortcut.alt,
                ctrl: shortcut.ctrl,
                shift: shortcut.shift,
                mac_cmd: false,
                command: shortcut.ctrl,
            },
        );
    }

    /// Lets animations and other threads finish.
    pub fn settle(&mut self) {
        for _ in 0..200 {
            self.frame(Vec::new());
            let busy = |tab: &super::Tab| tab.loading.is_some() || tab.saving;
            if !self.app.tabs.iter().any(busy) && !self.app.keeping {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    pub fn open(&mut self, path: &Path) {
        self.app.event(crate::platform::Event::Open(vec![
            crate::platform::OpenRequest {
                path: path.to_owned(),
                position: None,
            },
        ]));
        self.settle();
    }

    pub fn content(&self) -> String {
        self.app.tab().editor.buffer().to_string()
    }

    fn save(&self, folder: &Path, name: &str) {
        let width = (self.size.x * self.scale) as usize;
        let mut bytes = format!("P6\n{width} {}\n255\n", self.pixels.len() / width).into_bytes();
        for pixel in &self.pixels {
            let [b, g, r, _] = pixel.to_le_bytes();
            bytes.extend([r, g, b]);
        }
        std::fs::write(folder.join(format!("{name}.ppm")), bytes).expect("folder exists");
    }
}

#[test]
fn pictures() {
    let Some(folder) = std::env::var_os("RWRITE_PICTURES").map(PathBuf::from) else {
        return;
    };
    use crate::settings::Mode;
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/tab.rs");
    let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md");
    let base = |mode| Settings {
        mode,
        check_updates: false,
        ..Settings::default()
    };
    let size = Vec2::new(860.0, 560.0);
    for (name, mode) in [("dark", Mode::Dark), ("light", Mode::Light)] {
        let start = |settings| {
            let mut bench = Bench::with_size(settings, size, 1.5);
            bench.open(&sample);
            bench
        };
        let mut bench = start(base(mode));
        bench.save(&folder, &format!("{name}-one-file"));
        bench.focus(false);
        bench.save(&folder, &format!("{name}-one-file-without-focus"));
        bench.focus(true);
        bench.open(&other);
        bench.run(Action::New);
        bench.text("Some text that is not saved");
        bench.run(Action::PreviousTab);
        bench.run(Action::PreviousTab);
        bench.run(Action::Replace);
        bench.text("tab");
        bench.settle();
        bench.save(&folder, &format!("{name}-replace"));
        bench.focus(false);
        bench.save(&folder, &format!("{name}-replace-without-focus"));
        bench.focus(true);
        bench.key(Key::Escape, Modifiers::NONE);

        bench.click(27.0, 16.0);
        bench.frame(vec![Event::PointerMoved(pos2(60.0, 140.0))]);
        for _ in 0..10 {
            bench.frame(Vec::new());
        }
        bench.save(&folder, &format!("{name}-menu"));
        bench.key(Key::Escape, Modifiers::NONE);
        bench.key(Key::Escape, Modifiers::NONE);

        bench.run(Action::Quit);
        bench.settle();
        bench.save(&folder, &format!("{name}-dialog"));
        bench.key(Key::Escape, Modifiers::NONE);
        bench.run(Action::About);
        bench.settle();
        bench.save(&folder, &format!("{name}-about"));
        bench.key(Key::Escape, Modifiers::NONE);

        bench.app.settings.spelling = false;
        bench.run(Action::Settings);
        for (index, section) in ["look", "text", "editing", "files", "program", "keys"]
            .iter()
            .enumerate()
        {
            bench.click(60.0, 180.0 + index as f32 * 38.0);
            bench.settle();
            bench.save(&folder, &format!("{name}-settings-{section}"));
        }

        let bench = Bench::with_size(
            Settings {
                always_show_tabs: true,
                ..base(mode)
            },
            size,
            1.5,
        );
        bench.save(&folder, &format!("{name}-empty"));

        let mut bench = Bench::with_size(base(mode), Vec2::new(860.0, 900.0), 1.5);
        bench.open(&sample.with_file_name("preview.md"));
        bench.run(Action::Preview);
        bench.settle();
        bench.save(&folder, &format!("{name}-markdown"));
        bench.run(Action::SelectAll);
        bench.settle();
        bench.save(&folder, &format!("{name}-markdown-selected"));

        let mut bench = start(Settings {
            wrap: false,
            ..base(mode)
        });
        bench.open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/i18n.rs"));
        bench.run(Action::ToggleBookmark);
        bench.settle();
        bench.save(&folder, &format!("{name}-bars"));
        bench.frame(vec![Event::PointerMoved(pos2(820.0, 300.0))]);
        bench.save(&folder, &format!("{name}-preview"));

        let mut bench = start(Settings {
            compact: true,
            ..base(mode)
        });
        bench.open(&other);
        bench.settle();
        bench.save(&folder, &format!("{name}-compact"));
        bench.app.tab_mut().notify(super::Notice::ChangedOnDisk);
        bench.app.tab_mut().notify(super::Notice::MixedEndings);
        bench.settle();
        bench.save(&folder, &format!("{name}-notices"));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Dialog, Notice, Target, store},
        *,
    };
    use crate::settings::NewTabs;

    fn bench() -> Bench {
        Bench::new(Settings {
            check_updates: false,
            ..Settings::default()
        })
    }

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let name = format!("rwrite-bench-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).expect("temporary folder");
            Self(folder)
        }

        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text).expect("written");
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn typing_and_undoing() {
        let mut bench = bench();
        bench.text("Hello");
        bench.key(Key::Enter, Modifiers::NONE);
        bench.text("World");
        assert_eq!(bench.content(), "Hello\nWorld");
        assert!(bench.app.tab().is_modified());
        while bench.app.tab().editor.document.can_undo() {
            bench.run(Action::Undo);
        }
        assert_eq!(bench.content(), "");
        assert!(!bench.app.tab().is_modified());
    }

    #[test]
    fn a_file_is_changed_and_saved() {
        let temp = Temp::new("save");
        let path = temp.file("a.txt", "one\r\ntwo\r\n");
        let mut bench = bench();
        bench.open(&path);
        assert_eq!(bench.app.tabs.len(), 1, "takes the place of the empty tab");
        bench.text("x");
        bench.run(Action::Save);
        bench.settle();
        assert_eq!(std::fs::read(&path).expect("exists"), b"xone\r\ntwo\r\n");
        assert!(!bench.app.tab().is_modified());
        // Another program changes the file while it is open, unchanged here.
        std::fs::write(&path, "new").expect("written");
        bench.app.event(crate::platform::Event::Focused(true));
        for _ in 0..100 {
            bench.settle();
            if bench.content() == "new" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(bench.content(), "new");
    }

    #[test]
    fn changes_of_two_programs_are_not_lost() {
        let temp = Temp::new("conflict");
        let path = temp.file("a.txt", "one");
        let mut bench = bench();
        bench.open(&path);
        bench.text("mine ");
        std::fs::write(&path, "theirs").expect("written");
        bench.run(Action::Save);
        bench.settle();
        assert!(matches!(
            bench.app.dialog,
            Some(super::super::Dialog::Overwrite(..))
        ));
        assert_eq!(std::fs::read(&path).expect("exists"), b"theirs");
        bench.key(Key::Enter, Modifiers::NONE); // "Cancel" is the default
        assert!(bench.app.dialog.is_none());
        assert_eq!(std::fs::read(&path).expect("exists"), b"theirs");
        assert!(bench.app.tab().is_modified());
    }

    /// Opens a file, but holds its content back.
    fn open_slowly(bench: &mut Bench, path: &Path) -> std::sync::mpsc::Receiver<super::super::Job> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let jobs = std::mem::replace(&mut bench.app.jobs, sender);
        bench.app.open_file(path, Target::Start, None);
        bench.app.jobs = jobs;
        receiver
    }

    const LONG: std::time::Duration = std::time::Duration::from_secs(10);

    #[test]
    fn nothing_is_typed_into_a_file_that_is_not_there_yet() {
        let temp = Temp::new("slow");
        let path = temp.file("a.txt", "from disk");
        let mut bench = bench();
        let jobs = open_slowly(&mut bench, &path);
        bench.frame(Vec::new());
        bench.text("draft");
        assert_eq!(bench.content(), "");
        assert!(!bench.app.is_enabled(Action::ReadOnly), "it would unlock");
        bench
            .app
            .handle_job(jobs.recv_timeout(LONG).expect("loaded"));
        bench.text("x");
        assert_eq!(bench.content(), "xfrom disk");

        let jobs = open_slowly(&mut bench, &temp.0.join("new.txt"));
        bench
            .app
            .handle_job(jobs.recv_timeout(LONG).expect("answered"));
        bench.frame(Vec::new()); // gives the text the keyboard
        bench.text("y");
        assert_eq!(bench.content(), "y", "a new file can be edited");
    }

    #[test]
    fn typing_while_a_file_is_read_again_is_kept() {
        let temp = Temp::new("reload");
        let path = temp.file("a.txt", "old");
        let mut bench = bench();
        bench.open(&path);
        std::fs::write(&path, "theirs").expect("written");
        let (sender, receiver) = std::sync::mpsc::channel();
        let jobs = std::mem::replace(&mut bench.app.jobs, sender);
        bench.app.reload(0, None);
        bench.app.jobs = jobs;
        bench.text("mine ");
        assert!(bench.app.tab().has_unsaved_text());
        let job = receiver.recv_timeout(LONG).expect("loaded");
        bench.app.handle_job(job);
        assert_eq!(bench.content(), "mine old");
        assert_eq!(bench.app.tab().notices, [Notice::ChangedOnDisk]);
        bench.run(Action::Save);
        bench.settle();
        assert!(matches!(bench.app.dialog, Some(Dialog::Overwrite(..))));
        assert_eq!(std::fs::read(&path).expect("exists"), b"theirs");
    }

    #[test]
    fn a_file_that_another_program_creates_is_not_overwritten() {
        let temp = Temp::new("created");
        let path = temp.0.join("new.txt");
        let mut bench = bench();
        bench.open(&path);
        bench.text("mine");
        std::fs::write(&path, "theirs").expect("written");
        bench.run(Action::Save);
        bench.settle();
        assert!(matches!(bench.app.dialog, Some(Dialog::Overwrite(..))));
        assert_eq!(std::fs::read(&path).expect("exists"), b"theirs");
    }

    #[test]
    fn binary_files_stay_as_they_are() {
        let temp = Temp::new("binary");
        let bytes = "abc\0def\r\nghi\njkl";
        let path = temp.file("a.bin", bytes);
        let mut bench = bench();
        bench.open(&path);
        bench.run(Action::Save);
        bench.run(Action::SaveAs);
        bench.app.save(0);
        bench.settle();
        assert_eq!(std::fs::read(&path).expect("exists"), bytes.as_bytes());
        let asks = |command: &Command| matches!(command, Command::ChooseFileToSave { .. });
        assert!(!bench.commands.iter().any(asks));
        // After "Edit anyway", it is a file like others.
        bench.app.tab_mut().editor.read_only = false;
        bench.text("x");
        bench.run(Action::Save);
        bench.settle();
        assert!(std::fs::read(&path).expect("exists").starts_with(b"xabc"));
    }

    #[test]
    fn a_new_file_is_cleaned_up_when_it_is_saved_first() {
        let temp = Temp::new("clean-up");
        let mut bench = bench();
        bench.app.settings.trim_trailing = true;
        bench.app.settings.final_line_break = true;
        bench.app.settings.new_line_ending = crate::text::encoding::LineEnding::Lf;
        bench.app.new_tab();
        bench.frame(Vec::new()); // gives the text the keyboard
        bench.text("text   ");
        let path = temp.0.join("new.txt");
        let id = bench.app.tab().id;
        let chosen = crate::platform::Event::SaveChosen(id, path.clone());
        bench.app.event(chosen);
        bench.settle();
        assert_eq!(std::fs::read(&path).expect("exists"), b"text\n");
        assert!(!bench.app.tab().is_modified());
    }

    /// Tests that reopen sessions would take those of each other.
    fn sessions() -> std::sync::MutexGuard<'static, ()> {
        static SESSIONS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let guard = SESSIONS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for orphan in store::orphans() {
            orphan.delete();
        }
        guard
    }

    fn closes(bench: &Bench) -> bool {
        bench.commands.iter().any(|c| matches!(c, Command::Close))
    }

    #[test]
    fn a_restored_text_does_not_overwrite_other_programs() {
        let _guard = sessions();
        let temp = Temp::new("restore");
        let path = temp.file("a.txt", "old");
        let same = temp.file("b.txt", "same");
        let mut first = bench();
        first.app.settings.restore_session = true;
        first.open(&path);
        first.text("mine ");
        first.open(&same);
        first.text("my ");
        first.run(Action::Quit);
        assert!(closes(&first));
        drop(first);
        std::fs::write(&path, "other program").expect("written");

        let mut second = bench();
        second.app.settings.restore_session = true;
        second.app.take_over_sessions();
        second.settle();
        assert!(second.app.restored.is_empty(), "the new copies are there");
        assert!(second.app.tab().notices.is_empty(), "nobody changed it");
        second.run(Action::Save);
        second.settle();
        assert_eq!(std::fs::read(&same).expect("exists"), b"my same");
        second.run(Action::PreviousTab);
        assert_eq!(second.content(), "mine old");
        assert_eq!(second.app.tab().notices, [Notice::ChangedOnDisk]);
        second.run(Action::Save);
        second.settle();
        assert!(matches!(second.app.dialog, Some(Dialog::Overwrite(..))));
        assert_eq!(std::fs::read(&path).expect("exists"), b"other program");
        second.app.store.take().expect("in use").delete();
    }

    #[test]
    fn kept_texts_are_offered_when_sessions_were_turned_off() {
        let _guard = sessions();
        let mut first = bench();
        first.app.settings.restore_session = true;
        first.text("draft");
        first.run(Action::Quit);
        assert!(closes(&first));
        drop(first);
        let mut second = bench();
        second.app.take_over_sessions();
        assert_eq!(second.app.orphans.len(), 1);
        second.app.orphans.remove(0).delete();
    }

    /// A recovery folder where the text of the current tab cannot be written.
    fn block_store(bench: &mut Bench) -> PathBuf {
        let store = store::Store::create().expect("temporary folder");
        let name = bench.app.tab().saved_tab().text.expect("not saved");
        let blocked = store.folder().join(format!("{name}.new"));
        std::fs::create_dir(&blocked).expect("created");
        bench.app.store = Some(store);
        blocked
    }

    #[test]
    fn closing_asks_if_the_text_cannot_be_kept() {
        let _guard = sessions();
        let mut bench = bench();
        bench.app.settings.restore_session = true;
        bench.text("only copy");
        let blocked = block_store(&mut bench);
        bench.run(Action::Quit);
        assert!(!closes(&bench));
        assert!(matches!(bench.app.dialog, Some(Dialog::SaveChanges { .. })));
        assert_eq!(bench.app.errors.len(), 1);
        bench.key(Key::Escape, Modifiers::NONE);
        assert_eq!(bench.content(), "only copy");
        std::fs::remove_dir(&blocked).expect("exists");
        bench.run(Action::Quit);
        assert!(closes(&bench));
        let mut orphans = store::orphans();
        let orphan = orphans.pop().expect("left behind");
        let name = orphan.session.tabs[0].text.clone().expect("not saved");
        assert_eq!(orphan.text(&name).expect("exists").to_string(), "only copy");
        orphan.delete();
    }

    #[test]
    fn a_failed_recovery_copy_is_tried_again() {
        let _guard = sessions();
        let mut bench = bench();
        bench.text("only copy");
        let blocked = block_store(&mut bench);
        bench.app.keep_now();
        bench.settle();
        assert_eq!(bench.app.tab().kept, None);
        let again = bench.app.tab().keep_at.expect("planned");
        assert!(std::time::Instant::now() < again, "but not all the time");
        std::fs::remove_dir(&blocked).expect("exists");
        bench.app.tab_mut().keep_at = Some(std::time::Instant::now());
        bench.settle();
        assert!(bench.app.tab().kept.is_some());
        assert!(blocked.with_extension("").is_file());
        bench.app.store.take().expect("in use").delete();
    }

    #[test]
    fn new_tabs_open_where_the_user_wants() {
        for (place, expected) in [(NewTabs::Next, 1), (NewTabs::End, 3)] {
            let mut bench = bench();
            bench.app.settings.new_tabs = place;
            bench.run(Action::New);
            bench.run(Action::New);
            bench.app.activate(0);
            bench.run(Action::New);
            assert_eq!(bench.app.active, expected, "{place:?}");
        }
    }

    #[test]
    fn the_middle_button_brings_the_last_tab_back() {
        let temp = Temp::new("middle");
        let path = temp.file("a.txt", "text");
        for compact in [false, true] {
            let mut bench = Bench::new(Settings {
                check_updates: false,
                always_show_tabs: true,
                compact,
                ..Settings::default()
            });
            let free = pos2(600.0, if compact { 20.0 } else { 90.0 });
            bench.click_with(free, PointerButton::Middle);
            assert_eq!(bench.app.tabs.len(), 1, "nothing was closed yet");
            bench.open(&path);
            bench.run(Action::CloseTab);
            bench.text("other");
            bench.click_with(free, PointerButton::Secondary);
            assert_eq!(bench.app.tabs.len(), 1);
            bench.click_with(free, PointerButton::Middle);
            bench.settle();
            assert_eq!(bench.app.tabs.len(), 2, "compact: {compact}");
            assert_eq!(bench.content(), "text");
            // On a tab, it still closes.
            let tab = pos2(60.0, free.y);
            bench.app.activate(0);
            bench.app.close_tabs(vec![bench.app.tabs[0].id], false);
            bench.key(Key::Escape, Modifiers::NONE);
            bench.app.activate(1);
            let count = bench.app.tabs.len();
            bench.click_with(tab, PointerButton::Middle);
            assert!(bench.app.dialog.is_some() && bench.app.tabs.len() == count);
        }
    }

    #[test]
    fn closing_asks_for_unsaved_text() {
        let mut bench = bench();
        bench.text("text");
        bench.run(Action::Quit);
        assert!(bench.app.dialog.is_some());
        let closes = |bench: &Bench| bench.commands.iter().any(|c| matches!(c, Command::Close));
        assert!(!closes(&bench));
        bench.text("lost");
        assert_eq!(bench.content(), "text", "the dialog has the keyboard");
        bench.key(Key::Escape, Modifiers::NONE);
        assert!(bench.app.dialog.is_none() && !closes(&bench));
        bench.run(Action::CloseTab);
        assert!(bench.app.dialog.is_some());
        bench.key(Key::Enter, Modifiers::NONE); // saves, which asks for a name
        let asks = |command: &Command| matches!(command, Command::ChooseFileToSave { .. });
        assert!(bench.commands.iter().any(asks));
        let id = bench.app.tab().id;
        bench.app.event(crate::platform::Event::SaveCancelled);
        assert_eq!(bench.content(), "text");

        let temp = Temp::new("closing");
        let path = temp.0.join("new.txt");
        bench.run(Action::CloseTab);
        bench.key(Key::Enter, Modifiers::NONE);
        bench
            .app
            .event(crate::platform::Event::SaveChosen(id, path.clone()));
        bench.settle();
        assert_eq!(std::fs::read(&path).expect("exists"), b"text");
        assert_eq!(bench.content(), "", "the tab was closed after saving");
    }

    #[test]
    fn finding_while_typing() {
        let mut bench = bench();
        bench.text("one two three two");
        bench.key(Key::Home, Modifiers::NONE);
        bench.run(Action::Find);
        bench.text("two");
        bench.frame(Vec::new());
        let selection = |bench: &Bench| bench.app.tab().editor.primary().range();
        assert_eq!(selection(&bench), 4..7);
        bench.key(Key::Enter, Modifiers::NONE);
        assert_eq!(selection(&bench), 14..17);
        bench.key(Key::Enter, Modifiers::SHIFT);
        assert_eq!(selection(&bench), 4..7);
        assert_eq!(
            bench.content(),
            "one two three two",
            "typing went into the field"
        );
        bench.key(Key::Escape, Modifiers::NONE);
        bench.text("2");
        assert_eq!(
            bench.content(),
            "one 2 three two",
            "the text has the keyboard again"
        );
    }

    #[test]
    fn the_buttons_for_wildcards_and_regular_expressions_exclude_each_other() {
        use crate::{text::search::Syntax, ui::icons::Icon};
        let mut bench = bench();
        bench.text("a.b axxb");
        bench.run(Action::Find);
        bench.text("a*b");
        bench.frame(Vec::new());
        assert_eq!(bench.app.find.shown(), []);
        let mut seen = Vec::new();
        for icon in [Icon::Wildcards, Icon::Regex, Icon::Regex] {
            let id = egui::Id::unique("find bar").with(icon as u8);
            let place = bench.context.read_response(id).expect("is shown").rect;
            bench.click(place.center().x, place.center().y);
            bench.frame(Vec::new());
            seen.push((bench.app.find.syntax(), bench.app.find.shown().to_vec()));
        }
        let expected = [
            (Syntax::Wildcards, vec![0..3, 4..8]),
            (Syntax::Regex, vec![2..3, 7..8]),
            (Syntax::Plain, vec![]),
        ];
        assert_eq!(seen, expected);
    }

    #[test]
    fn files_without_comments_say_so() {
        let mut bench = bench();
        bench.text("a");
        assert!(!bench.app.is_enabled(Action::ToggleComment));
        bench.run(Action::ToggleComment);
        assert_eq!(bench.content(), "a");
        let message = bench.app.message.as_ref().map(|(text, _)| text.as_str());
        assert_eq!(message, Some(crate::i18n::text().no_comments));
        let rust = crate::syntax::Languages::load(None).by_name("Rust");
        bench.app.tab_mut().editor.set_language(rust);
        assert!(bench.app.is_enabled(Action::ToggleComment));
        bench.run(Action::ToggleComment);
        assert_eq!(bench.content(), "// a");
    }

    #[test]
    fn the_preview_shows_selects_and_follows_links() {
        let folder = Temp::new("preview");
        folder.file("other file.md", "other");
        let text = format!(
            "# Title\n\nsome *text*\n\n- [x] done\n- open\n\n| a | b |\n|---|---|\n| c | d |\n\n\
             [web](https://example.org/a)\n\n[file](other%20file.md)\n\n[none](//host/share/x.md)\n\n\
             [end](#the-end)\n\n{}## The end\n\nlast",
            "word\n\n".repeat(100)
        );
        let file = folder.file("a.md", &text);
        let mut bench = bench();
        bench.open(&file);
        let before = bench.pixels.clone();
        bench.run(Action::Preview);
        bench.settle();
        assert!(bench.pixels != before);

        // Nothing changes the text while it cannot be seen.
        bench.text("x");
        bench.frame(vec![Event::Paste("y".to_owned())]);
        bench.key(Key::Backspace, Modifiers::NONE);
        for action in [Action::Paste, Action::PasteMarkdown, Action::SortLines] {
            assert!(!bench.app.is_enabled(action), "{action:?}");
        }
        assert_eq!(bench.content(), text);
        assert!(!bench.app.is_enabled(Action::Copy), "nothing is selected");

        let reader = |bench: &Bench| bench.app.tab().reader.is_some();
        bench.run(Action::SelectAll);
        let selected = bench
            .app
            .tab()
            .reader
            .as_ref()
            .expect("open")
            .selected_text();
        let start = "Title\n\nsome text\n\n[x] done\n• open\n\na\tb\nc\td\n\nweb\n\nfile\n\n";
        assert!(selected.starts_with(start), "{selected}");
        assert!(selected.ends_with("word\n\nThe end\n\nlast"));

        // Links. The page begins at the left edge of the text area plus its margin.
        let click = |bench: &mut Bench, name: &str| {
            let place = bench.app.tab().reader.as_ref().expect("open").find(name);
            let place = place.expect("on the page");
            let top = crate::ui::theme::MENU_BAR + toolbar_height(bench) + 5.0;
            let left = {
                let view = 900.0 - crate::ui::scroll::SCROLL_BAR;
                let margin = (view * 0.05f32).clamp(12.0, 48.0);
                let width = (view - 2.0 * margin).min(860.0);
                ((view - width) / 2.0).max(margin)
            };
            bench.commands.clear();
            bench.click(left + place.x, top + place.y);
        };
        click(&mut bench, "web");
        let opens =
            |c: &Command| matches!(c, Command::OpenUrl(url) if url == "https://example.org/a");
        assert!(bench.commands.iter().any(opens));
        click(&mut bench, "none");
        assert!(bench.commands.is_empty() && bench.app.tabs.len() == 1);
        let last = |bench: &Bench| {
            bench
                .app
                .tab()
                .reader
                .as_ref()
                .expect("open")
                .find("last")
                .expect("there")
                .y
        };
        assert!(1000.0 < last(&bench));
        click(&mut bench, "end");
        assert!((0.0..600.0).contains(&last(&bench)), "{}", last(&bench));
        bench.key(Key::Home, Modifiers::NONE);
        assert!(1000.0 < last(&bench));
        bench.key(Key::End, Modifiers::NONE);
        assert!((0.0..600.0).contains(&last(&bench)));
        bench.key(Key::Home, Modifiers::NONE);
        click(&mut bench, "file");
        bench.settle();
        assert_eq!((bench.content().as_str(), reader(&bench)), ("other", false));

        // The other tab still has its preview. Looking for something shows the text.
        bench.run(Action::PreviousTab);
        assert!(reader(&bench));
        bench.run(Action::Find);
        assert!(!reader(&bench) && bench.app.find.is_open());
        bench.key(Key::Escape, Modifiers::NONE);
        bench.run(Action::Preview);
        assert!(reader(&bench));
        bench.settle();
        bench.key(Key::Escape, Modifiers::NONE);
        assert!(!reader(&bench));
        bench.text("x");
        assert!(
            bench.content().starts_with('x'),
            "the text has the keyboard again"
        );
    }

    #[test]
    fn the_preview_reads_html_but_no_programs() {
        let folder = Temp::new("preview-html");
        let mut bench = bench();
        bench.open(&folder.file("a.html", "<h1>A</h1><p>b<br>c</p><script>d</script>"));
        bench.run(Action::Preview);
        bench.run(Action::SelectAll);
        let selected = bench
            .app
            .tab()
            .reader
            .as_ref()
            .map(|reader| reader.selected_text());
        assert_eq!(selected.as_deref(), Some("A\n\nb\nc"));
        bench.open(&folder.file("a.rs", "# no heading"));
        assert!(!bench.app.is_enabled(Action::Preview));
        bench.run(Action::New);
        bench.text(&"long ".repeat(300_000));
        bench.run(Action::Preview);
        assert!(bench.app.tab().reader.is_none() && bench.app.message.is_some());
    }

    #[test]
    fn formatted_text_is_pasted_as_markdown() {
        use crate::platform::Event;
        let mut bench = bench();
        let wants = |bench: &mut Bench, wanted: fn(&Command) -> bool| {
            let found = bench.commands.iter().any(wanted);
            bench.commands.clear();
            found
        };
        bench.run(Action::PasteMarkdown);
        assert!(wants(&mut bench, |c| matches!(c, Command::ReadFormatted)));
        let html = "<h2>A</h2><ul><li>b <b>c</b></li></ul>".to_owned();
        bench.app.event(Event::Formatted(Some(html)));
        bench.settle();
        assert_eq!(bench.content(), "## A\n\n- b **c**");
        let language = |bench: &Bench| bench.app.tab().editor.language().map(|l| l.name.clone());
        assert_eq!(language(&bench).as_deref(), Some("Markdown"));
        bench.run(Action::Undo);
        assert_eq!(bench.content(), "");

        // Without formatted text, the usual one is asked for.
        for html in [None, Some("<p></p>".to_owned())] {
            bench.app.event(Event::Formatted(html));
            bench.frame(Vec::new());
            assert!(wants(&mut bench, |c| matches!(c, Command::Paste)));
        }

        // A text keeps its language, and a protected one stays as it is.
        bench.run(Action::New);
        bench.text("a");
        bench
            .app
            .event(Event::Formatted(Some("<i>b</i>".to_owned())));
        assert_eq!(
            (bench.content(), language(&bench)),
            ("a*b*".to_owned(), None)
        );
        bench.app.tab_mut().editor.read_only = true;
        bench
            .app
            .event(Event::Formatted(Some("<i>c</i>".to_owned())));
        assert_eq!(bench.content(), "a*b*");
    }

    #[test]
    fn menus_with_the_keyboard() {
        let mut bench = bench();
        bench.app.event(crate::platform::Event::MenuKey);
        bench.frame(Vec::new());
        bench.key(Key::ArrowRight, Modifiers::NONE);
        bench.key(Key::ArrowRight, Modifiers::NONE);
        bench.key(Key::ArrowDown, Modifiers::NONE);
        let before = bench.app.settings.wrap;
        bench.key(Key::Enter, Modifiers::NONE); // the first entry of "View"
        assert_eq!(bench.app.settings.wrap, !before);
        assert!(bench.app.menu.is_none());
        bench.text("x");
        assert_eq!(bench.content(), "x");
    }

    #[test]
    fn menus_with_the_mouse() {
        let mut bench = bench();
        let file = bench.app.bar_anchors[0].center();
        let edit = bench.app.bar_anchors[1].center();
        bench.click(file.x, file.y);
        assert!(bench.app.menu.is_some());
        let kind = |bench: &Bench| bench.app.menu.as_ref().map(|menu| menu.kind);
        bench.frame(vec![Event::PointerMoved(edit)]);
        assert_eq!(kind(&bench), Some(super::super::MenuKind::Bar(1)));
        // The mouse rests on the name and does not undo what the keyboard does.
        bench.key(Key::ArrowRight, Modifiers::NONE);
        bench.frame(Vec::new());
        assert_eq!(kind(&bench), Some(super::super::MenuKind::Bar(2)));
        bench.frame(vec![Event::PointerMoved(edit + egui::vec2(1.0, 0.0))]);
        assert_eq!(kind(&bench), Some(super::super::MenuKind::Bar(1)));
        bench.click(edit.x, edit.y);
        assert!(bench.app.menu.is_none(), "a second click closes it");
        bench.click(file.x, file.y);
        bench.click(600.0, 400.0);
        assert!(bench.app.menu.is_none());
        bench.click(file.x, file.y);
        // "New" is the first entry.
        bench.click(file.x + 40.0, file.y + 35.0);
        assert_eq!(bench.app.tabs.len(), 2);
    }

    #[test]
    fn every_action_runs_everywhere() {
        let mut bench = bench();
        bench.text("fn main() {\n    let a = 1;\n}\nb\na");
        for page in [false, true] {
            for action in Action::ALL.iter().copied() {
                if matches!(action, Action::Quit | Action::Settings) {
                    continue;
                }
                if page {
                    bench.app.page = Some(super::super::Page::default());
                }
                let context = bench.context.clone();
                let ui = egui::Ui::new(context, egui::Id::unique("test"), egui::UiBuilder::new());
                bench.app.run(&ui, action);
                bench.frame(Vec::new());
                bench.key(Key::Escape, Modifiers::NONE);
                bench.key(Key::Escape, Modifiers::NONE);
            }
        }
        assert!(bench.app.dialog.is_none());
    }

    #[test]
    fn tabs_are_moved_with_the_mouse() {
        let mut bench = bench();
        bench.text("1");
        bench.run(Action::New);
        bench.text("2");
        let ids: Vec<u64> = bench.app.tabs.iter().map(|tab| tab.id).collect();
        let (from, to) = (pos2(60.0, 98.0), pos2(210.0, 98.0));
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        bench.frame(vec![Event::PointerMoved(from)]);
        bench.frame(vec![button(from, true)]);
        for step in 1..=10 {
            let pos = from + (to - from) * step as f32 / 10.0;
            bench.frame(vec![Event::PointerMoved(pos)]);
        }
        bench.frame(vec![button(to, false)]);
        let moved: Vec<u64> = bench.app.tabs.iter().map(|tab| tab.id).collect();
        assert_eq!(moved, [ids[1], ids[0]]);
        assert_eq!(bench.content(), "1", "the moved tab is the active one");
    }

    #[test]
    fn small_windows_do_not_break_the_layout() {
        for (width, height) in [(380.0, 240.0), (200.0, 100.0), (50.0, 30.0)] {
            for compact in [false, true] {
                let settings = Settings {
                    compact,
                    check_updates: false,
                    ..Settings::default()
                };
                let mut bench = Bench::with_size(settings, Vec2::new(width, height), 1.0);
                bench.text("text\ntext");
                bench.run(Action::New);
                bench.text("# a\n\n> - b\n\n| c | d |\n|---|---|\n| e | f |\n\n```\ng\n```");
                bench.run(Action::Preview);
                bench.settle();
                bench.run(Action::Replace);
                bench
                    .app
                    .tab_mut()
                    .notify(super::super::Notice::ChangedOnDisk);
                bench.frame(Vec::new());
                bench.run(Action::Settings);
                bench.run(Action::Settings);
                bench.run(Action::About);
                bench.frame(Vec::new());
            }
        }
    }
}

fn toolbar_height(bench: &Bench) -> f32 {
    crate::ui::theme::ToolbarSize::new(bench.app.settings.toolbar_size).height
}

/// The buttons stay in their bar and can be clicked at every size.
#[test]
fn the_toolbar_has_the_chosen_size() {
    let mut heights = Vec::new();
    for toolbar_size in [50.0, 100.0, 125.0, 200.0] {
        let mut bench = Bench::new(Settings {
            toolbar_size,
            check_updates: false,
            ..Settings::default()
        });
        let height = toolbar_height(&bench);
        heights.push(height);
        // The first button makes a new tab, wherever it is hit.
        for part in [0.1, 0.8] {
            let count = bench.app.tabs.len();
            let button = crate::ui::theme::ToolbarSize::new(toolbar_size).button;
            bench.click(14.0, crate::ui::theme::MENU_BAR + 2.0 + button.y * part);
            assert_eq!(bench.app.tabs.len(), count + 1, "size {toolbar_size}");
        }
    }
    assert!(heights.is_sorted_by(|a, b| a < b), "{heights:?}");
    assert_eq!(heights[1], 40.0, "100 % is the size of earlier versions");
}

/// Both scroll bars are visible at rest, work with the mouse, and leave the last line free.
#[test]
fn scroll_bars() {
    let file = std::env::temp_dir().join(format!("rwrite-bars-{}.txt", std::process::id()));
    // The widest line is far below the first page.
    let mut text = "short\n".repeat(500);
    text.push_str(&"wide ".repeat(100));
    text.push_str("\n\nend");
    std::fs::write(&file, text).expect("temporary folder");
    let mut bench = Bench::new(Settings {
        wrap: false,
        minimap: false,
        check_updates: false,
        ..Settings::default()
    });
    bench.open(&file);
    std::fs::remove_file(&file).expect("exists");
    let colors = bench.app.theme.editor.scroll;
    let width = bench.size.x as usize;
    let is_thumb = |bench: &Bench, x: f32, y: f32| {
        let [b, g, r, _] = bench.pixels[y as usize * width + x as usize].to_le_bytes();
        let color = egui::Color32::from_rgb(r, g, b);
        color == colors.thumb || color == colors.active
    };
    let bottom = bench.size.y - crate::ui::theme::STATUS_BAR;
    let edge = bench.size.x;
    let (right, low) = (edge - 7.0, bottom - 7.0);
    let top = (0..600).find(|y| is_thumb(&bench, right, *y as f32));
    let top = top.expect("the vertical bar is visible") as f32;
    assert!(is_thumb(&bench, 20.0, low), "the horizontal bar is visible");
    assert!(!is_thumb(&bench, right, bottom - 30.0));

    let drag = |bench: &mut Bench, from: Pos2, to: Pos2| {
        bench.frame(vec![Event::PointerMoved(from)]);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        bench.frame(vec![button(from, true)]);
        bench.frame(vec![Event::PointerMoved(to)]);
        bench.frame(vec![button(to, false)]);
        bench.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))]);
    };
    drag(&mut bench, pos2(right, top + 5.0), pos2(right, bottom));
    assert!(is_thumb(&bench, right, bottom - 24.0), "the end is reached");
    assert!(450 < bench.app.tab().editor.view.top_line());
    drag(&mut bench, pos2(20.0, low), pos2(edge, low));
    assert!(is_thumb(&bench, edge - 24.0, low));
    assert!(!is_thumb(&bench, 20.0, low));
    drag(&mut bench, pos2(right, bottom - 24.0), pos2(right, 0.0));
    assert_eq!(bench.app.tab().editor.view.top_line(), 0);

    // Without the wide line, there is nothing to scroll to the side.
    bench.run(Action::SelectAll);
    bench.text("one line");
    bench.frame(Vec::new());
    assert!(!is_thumb(&bench, 20.0, low) && !is_thumb(&bench, right, top + 5.0));
}

/// The picture of the text shows where something is, and scrolls to it.
#[test]
fn minimap() {
    let folder = std::env::temp_dir();
    let file = folder.join(format!("rwrite-minimap-{}.txt", std::process::id()));
    // Text only at the start and at the end of a text that is longer than the picture.
    let text = format!("{0}{1}{0}", "MMMM MMMM\n".repeat(500), "\n".repeat(4000));
    std::fs::write(&file, text).expect("temporary folder");
    let mut bench = Bench::new(Settings {
        check_updates: false,
        ..Settings::default()
    });
    bench.open(&file);
    let width = bench.size.x as usize;
    let bottom = bench.size.y - crate::ui::theme::STATUS_BAR;
    let left = bench.size.x - crate::ui::theme::MINIMAP;
    let top = crate::ui::theme::MENU_BAR + toolbar_height(&bench) + 5.0;
    let at = |bench: &Bench, x: f32, part: f32| {
        let y = top + (bottom - top) * part;
        bench.pixels[y as usize * width + x as usize]
    };
    let empty = at(&bench, left + 8.0, 0.5);
    assert_ne!(at(&bench, left + 8.0, 0.05), empty, "the start");
    assert_ne!(at(&bench, left + 8.0, 0.95), empty, "the end");
    assert_eq!(at(&bench, bench.size.x - 8.0, 0.95), empty, "short lines");

    let line = |bench: &Bench| bench.app.tab().editor.view.top_line();
    bench.click(left + 40.0, (top + bottom) / 2.0);
    assert!((2300..2700).contains(&line(&bench)), "{}", line(&bench));
    bench.click(left + 40.0, bottom - 2.0);
    assert!(4900 < line(&bench), "{}", line(&bench));
    bench.click(left + 40.0, top + 1.0);
    assert_eq!(line(&bench), 0);

    // Beside the mouse is the text of that place, but not while a button is pressed.
    bench.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))]);
    let before = bench.pixels.clone();
    let changed = |bench: &Bench| {
        let differs = |y: &usize| {
            let row = y * width..y * width + left as usize - 1;
            bench.pixels[row.clone()] != before[row]
        };
        let rows: Vec<usize> = (0..bench.size.y as usize).filter(differs).collect();
        rows.first().copied().zip(rows.last().copied())
    };
    let over = pos2(left + 40.0, (top + bottom) / 2.0);
    bench.frame(vec![Event::PointerMoved(over)]);
    let (first, last) = changed(&bench).expect("the preview is there");
    assert!((first as f32) < over.y && over.y < last as f32);
    assert!(top <= first as f32 && (last as f32) < bottom);
    assert_eq!(line(&bench), 0, "nothing is scrolled");
    bench.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))]);
    assert_eq!(changed(&bench), None, "it is gone again");
    assert_eq!(
        bench.app.tab().editor.primary().head,
        0,
        "no click in the text"
    );

    // It follows the text.
    bench.run(Action::SelectAll);
    bench.text("a");
    bench.settle();
    let is_ready = |bench: &Bench| bench.app.tab().editor.view.minimap_is_ready();
    assert!(is_ready(&bench), "no work is left");
    assert_eq!(at(&bench, left + 8.0, 0.95), at(&bench, left + 8.0, 0.5));
    std::fs::remove_file(&file).expect("exists");
}

/// The window looks different while another one has the keyboard, and the same afterwards.
#[test]
fn the_window_shows_whether_it_has_the_focus() {
    use crate::settings::Mode;
    for mode in [Mode::Dark, Mode::Light] {
        let mut bench = Bench::new(Settings {
            mode,
            check_updates: false,
            ..Settings::default()
        });
        bench.text(&"some text\n".repeat(200));
        bench.run(Action::SelectAll);
        bench.settle();
        let title = |bench: &Bench| {
            bench
                .commands
                .iter()
                .rev()
                .find_map(|command| match command {
                    Command::SetColors { text, .. } => Some(*text),
                    _ => None,
                })
        };
        let before = (bench.pixels.clone(), bench.app.theme.accent);
        bench.focus(false);
        let pale = title(&bench).expect("the title bar follows");
        let differs = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
            y.flat_map(|y| x.clone().map(move |x| y * 900 + x))
                .any(|at| bench.pixels[at] != before.0[at])
        };
        assert!(differs(0..300, 0..32), "menu");
        assert!(differs(0..300, 32..72), "toolbar");
        assert!(differs(60..200, 90..300), "selection");
        assert!(differs(820..900, 90..570), "scroll bar");
        assert!(differs(0..200, 576..600), "status bar");
        bench.focus(true);
        assert_ne!(title(&bench), Some(pale));
        assert_eq!(bench.app.theme.accent, before.1);
        assert!(bench.pixels == before.0, "the same as before");
    }
}

/// Mica is behind the bars at the top, and nothing shines through the rest of the window.
#[test]
fn only_the_bars_at_the_top_are_translucent() {
    use crate::{settings::Mode, ui::theme};
    for (scale, compact, always_show_tabs, mode) in [
        (1.0, false, false, Mode::Dark),
        (1.0, false, true, Mode::Light),
        (1.25, false, true, Mode::Dark),
        (1.35, true, false, Mode::Light),
        (1.5, true, false, Mode::Dark),
    ] {
        let settings = Settings {
            compact,
            always_show_tabs,
            mode,
            check_updates: false,
            ..Settings::default()
        };
        let mut bench = Bench::with_size(settings, Vec2::new(900.0, 600.0), scale);
        assert!(bench.app.background().is_opaque(), "Windows has no Mica");
        let system = crate::platform::SystemTheme {
            mica: true,
            ..bench.app.system
        };
        bench
            .app
            .event(crate::platform::Event::SystemThemeChanged(system));
        bench.text("text");
        bench.settle();
        let height = if compact {
            theme::TITLE_BAR
        } else {
            let tabs = if always_show_tabs {
                theme::TAB_BAR
            } else {
                0.0
            };
            theme::MENU_BAR + toolbar_height(&bench) + tabs
        };
        let end = (height * scale) as usize * (900.0 * scale) as usize;
        let check = |bench: &Bench, what: &str| {
            let is_opaque = |pixel: &&u32| **pixel >> 24 == 0xFF;
            let holes = bench.pixels[end..].iter().filter(|p| !is_opaque(p));
            assert_eq!(holes.count(), 0, "{what} at {scale}, compact {compact}");
            let clear = bench.pixels[..end].iter().filter(|pixel| **pixel == 0);
            assert!(end / 3 < clear.count(), "{what} at {scale}");
        };
        check(&bench, "text");
        bench.run(Action::Replace);
        bench.settle();
        check(&bench, "find bar");
        bench.focus(false);
        check(&bench, "without the focus");
        bench.focus(true);
        bench.run(Action::Settings);
        bench.settle();
        check(&bench, "settings");
        bench.app.change_settings(|settings| settings.mica = false);
        bench.settle();
        assert!(bench.app.background().is_opaque(), "switched off");
    }
}

/// Also a tab that is alone.
#[test]
fn the_selected_tab_has_a_line_in_the_accent_color() {
    for compact in [false, true] {
        let mut bench = Bench::new(Settings {
            always_show_tabs: true,
            compact,
            check_updates: false,
            ..Settings::default()
        });
        bench.settle();
        let accent = bench.app.theme.accent;
        let accent = egui_software::pack_rgb(accent.r(), accent.g(), accent.b());
        let bars = &bench.pixels[..120 * 900];
        let count = bars.iter().filter(|pixel| **pixel == accent).count();
        assert!(100 < count, "compact: {compact}, {count} pixels");
    }
}

/// Text is drawn at whole pixels vertically, so a letter cannot be sharp in one line and blurred
/// in the next, whatever the size of the font and the scale of the display.
#[test]
fn every_line_is_equally_sharp() {
    let path = std::env::temp_dir().join(format!("rwrite-lines-{}.txt", std::process::id()));
    std::fs::write(&path, "Hxgjp 0123 {Wave} illi\n".repeat(60)).expect("can write");
    for scale in [1.0f32, 1.1, 1.25, 1.35, 1.5, 1.75, 2.25] {
        for font_size in [8.0, 9.5, 11.0, 13.0] {
            let settings = Settings {
                font_size,
                line_numbers: false,
                highlight_line: false,
                check_updates: false,
                ..Settings::default()
            };
            let mut bench = Bench::with_size(settings, Vec2::new(500.0, 400.0), scale);
            bench.open(&path);
            let width = (500.0 * scale) as usize;
            let background = {
                let color = bench.app.theme.content;
                egui_software::pack_rgb(color.r(), color.g(), color.b())
            };
            // Only the text, without the margin on the left and the scroll bar.
            let area = (60.0 * scale) as usize..(300.0 * scale) as usize;
            let rows: Vec<&[u32]> = bench
                .pixels
                .chunks_exact(width)
                .map(|row| &row[area.clone()])
                .skip((130.0 * scale) as usize)
                .take((220.0 * scale) as usize)
                .collect();
            let is_empty = |row: &[u32]| row.iter().all(|pixel| *pixel == background);
            // Lines are separated by empty rows.
            let lines: Vec<&[&[u32]]> = rows
                .split(|row| is_empty(row))
                .filter(|line| !line.is_empty())
                .collect();
            assert!(lines.len() > 6, "{} lines at {scale}", lines.len());
            let whole = &lines[1..lines.len() - 1];
            assert!(
                whole.iter().all(|line| *line == whole[0]),
                "lines differ at scale {scale}, font size {font_size}"
            );
        }
    }
    let _ = std::fs::remove_file(path);
}

/// Windows draws fonts with hair-thin strokes stronger than their outlines, and so do we.
#[cfg(windows)]
#[test]
fn thin_fonts_are_not_pale() {
    use crate::{settings::EditorFont, settings::Mode, ui::fonts};
    let path = std::env::temp_dir().join(format!("rwrite-thin-{}.txt", std::process::id()));
    std::fs::write(&path, "illi mwm Wave 0123 HTLE\n".repeat(20)).expect("can write");
    let all = fonts::monospaced();
    let courier = all.iter().find(|font| font.name == "Courier New");
    let courier = courier.expect("part of Windows");
    for mode in [Mode::Dark, Mode::Light] {
        let ink = |name: &str| {
            let font = EditorFont {
                name: name.to_owned(),
                file: courier.file.clone(),
            };
            let settings = Settings {
                font: Some(font),
                mode,
                line_numbers: false,
                highlight_line: false,
                check_updates: false,
                ..Settings::default()
            };
            let mut bench = Bench::with_size(settings, Vec2::new(500.0, 400.0), 1.0);
            bench.open(&path);
            let background = i32::from(bench.app.theme.content.g());
            let rows = bench.pixels.as_chunks::<500>().0.iter().skip(130).take(200);
            let pixels = rows.flat_map(|row| &row[60..300]);
            pixels
                .map(|pixel| f64::from((i32::from(pixel.to_le_bytes()[1]) - background).abs()))
                .sum::<f64>()
        };
        // The same file under another name is drawn as it is.
        let ratio = ink("Courier New") / ink("Another");
        assert!((1.12..1.4).contains(&ratio), "{mode:?}: {ratio:.2}");
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn free_space_in_the_bars_moves_the_window() {
    use crate::ui::theme;
    let settings = Settings {
        always_show_tabs: true,
        check_updates: false,
        ..Settings::default()
    };
    let mut bench = Bench::new(settings);
    let drags = |bench: &mut Bench, x: f32, y: f32| {
        bench.commands.clear();
        bench.click(x, y);
        let is_drag = |command: &&Command| matches!(command, Command::DragWindow);
        let count = bench.commands.iter().filter(is_drag).count();
        assert!(count < 2);
        count == 1
    };
    let menu = theme::MENU_BAR / 2.0;
    let height = toolbar_height(&bench);
    let toolbar = theme::MENU_BAR + height / 2.0;
    let tabs = theme::MENU_BAR + height + theme::TAB_BAR / 2.0;
    let status = 600.0 - theme::STATUS_BAR / 2.0;
    for (name, y) in [
        ("menu", menu),
        ("tool", toolbar),
        ("tab", tabs),
        ("status", status),
    ] {
        assert!(
            drags(&mut bench, 600.0, y) || name == "status",
            "{name} bar"
        );
    }
    assert!(drags(&mut bench, 300.0, status), "status bar");
    // Buttons, tabs and the text keep their clicks.
    assert!(!drags(&mut bench, 23.0, toolbar), "button");
    assert!(!drags(&mut bench, 60.0, tabs), "tab");
    assert!(!drags(&mut bench, 40.0, status), "position");
    bench.key(Key::Escape, Modifiers::NONE);
    bench.app.dialog = None;
    assert!(!drags(&mut bench, 400.0, 300.0), "text");
    // The first click only closes a menu.
    assert!(!drags(&mut bench, 20.0, menu), "name of a menu");
    assert!(bench.app.menu.is_some());
    assert!(!drags(&mut bench, 600.0, toolbar), "with an open menu");
    assert!(bench.app.menu.is_none());
    assert!(drags(&mut bench, 600.0, toolbar), "after the menu");
}

/// Lines that lie between two pixels look brighter on one side than on the other.
#[test]
fn borders_are_even_on_all_sides() {
    use crate::ui::widgets::outlined;
    use egui::Color32;
    for scale in [1.0f32, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5] {
        for shift in [0.0f32, 0.3, 0.5, 0.77] {
            let mut bench = Bench::with_size(Settings::default(), Vec2::new(60.0, 60.0), scale);
            let context = Context::default();
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, bench.size)),
                ..egui::RawInput::default()
            };
            if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
                viewport.native_pixels_per_point = Some(scale);
            }
            let mut output = context.run_ui(input, |ui| {
                let rect = Rect::from_min_size(pos2(10.0 + shift, 12.0 + shift), Vec2::splat(30.0));
                ui.painter()
                    .rect_filled(ui.max_rect().expand(9.0), 0.0, Color32::BLACK);
                let line = Color32::from_white_alpha(80);
                outlined(ui.painter(), rect, 4.0, Color32::from_gray(20), line);
            });
            bench.context = context;
            output.textures_delta.free.clear();
            bench.paint(output);
            let width = (60.0 * scale) as usize;
            // The black does not reach the edges of the picture.
            let near = (6.0 * scale) as usize..(46.0 * scale) as usize;
            let inked: Vec<(usize, usize)> = (0..bench.pixels.len())
                .filter(|index| bench.pixels[*index] & 0xFF_FFFF != 0)
                .map(|index| (index % width, index / width))
                .filter(|(x, y)| near.contains(x) && near.contains(y))
                .collect();
            let range = |values: &mut dyn Iterator<Item = usize>| {
                values.fold((usize::MAX, 0), |(low, high), v| (low.min(v), high.max(v)))
            };
            let (left, right) = range(&mut inked.iter().map(|at| at.0));
            let (top, bottom) = range(&mut inked.iter().map(|at| at.1));
            let pixel = |x: usize, y: usize| bench.pixels[y * width + x] & 0xFF;
            let middle = ((left + right) / 2, (top + bottom) / 2);
            for depth in 0..5 {
                let sides = [
                    pixel(left + depth, middle.1),
                    pixel(right - depth, middle.1),
                    pixel(middle.0, top + depth),
                    pixel(middle.0, bottom - depth),
                ];
                let is_line = depth < (scale as usize).max(1);
                assert!(
                    sides.iter().all(|side| *side == sides[0]) && (40 < sides[0]) == is_line,
                    "scale {scale}, shift {shift}, depth {depth}: {sides:?}"
                );
            }
        }
    }
}

/// An open menu inside a menu once covered the first one for the mouse.
#[test]
fn the_first_menu_reacts_beside_an_open_second_one() {
    let mut bench = Bench::new(Settings::default());
    bench.click(20.0, crate::ui::theme::MENU_BAR / 2.0);
    let marked = |bench: &Bench| bench.app.menu.as_ref().map(|m| m.path.marked().to_vec());
    let hover = |bench: &mut Bench, x: f32, y: f32| {
        for step in 0..3 {
            bench.frame(vec![Event::PointerMoved(pos2(x + step as f32, y))]);
        }
        for _ in 0..8 {
            bench.frame(Vec::new());
        }
    };
    // Finds the entries by their reaction.
    let mut levels = Vec::new();
    for row in 0..12 {
        hover(&mut bench, 60.0, 45.0 + 15.0 * row as f32);
        levels.push(marked(&bench).expect("stays open"));
    }
    let open = levels.iter().position(|marked| marked.len() == 2);
    let open = open.expect("one entry opens a second menu");
    let later = &levels[open..];
    assert!(
        later.iter().any(|marked| marked[0] != later[0][0]),
        "the mouse reaches entries below: {later:?}"
    );
    // And back up.
    hover(&mut bench, 60.0, 45.0);
    assert_eq!(marked(&bench), Some(levels[0].clone()));
}
