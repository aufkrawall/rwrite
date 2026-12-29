//! The window of the setup.

use std::sync::mpsc::{Receiver, channel};

use egui::{Align, Color32, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::{Failure, Options, Places, Task};
use crate::{
    i18n::{fill, text},
    platform::{self, Command, Event, Program, SystemTheme, WindowKind, WindowOptions},
    ui::{
        fonts,
        icons::{self, Icon},
        theme::{CONTROL, Scheme, Theme, bold},
        widgets::{self, body},
    },
};

enum Page {
    Choose,
    /// The task comes back when it is done.
    Working(Receiver<(Task, Result<(), Failure>)>),
    Done,
    Failed(Failure),
}

pub struct SetupWindow {
    context: egui::Context,
    system: SystemTheme,
    theme: Theme,
    page: Page,
    /// `None` while it runs.
    task: Option<Task>,
    old_version: Option<String>,
    delete_settings: bool,
    commands: Vec<Command>,
}

fn colors(theme: &Theme) -> Command {
    Command::SetColors {
        dark: theme.dark,
        title_bar: theme.dialog_footer,
        text: theme.text,
        border: Color32::TRANSPARENT,
    }
}

pub fn show(task: Task) {
    let system = platform::theme();
    let theme = Theme::new(&system, system.dark, Scheme::Standard);
    let options = WindowOptions {
        placement: None,
        own_title_bar: false,
        colors: colors(&theme),
        on_top: false,
        kind: WindowKind::Setup,
    };
    // Nobody could see an error.
    let _ = platform::run(options, |context| {
        Box::new(SetupWindow::new(context, system, task))
    });
}

impl SetupWindow {
    pub fn new(context: &egui::Context, system: SystemTheme, task: Task) -> Self {
        let theme = Theme::new(&system, system.dark, Scheme::Standard);
        let smoothing = platform::text_smoothing();
        theme.apply(context, &smoothing, &system);
        fonts::install(context, None, smoothing.hinting);
        let is_install = matches!(task, Task::Install(..));
        let title = if is_install {
            text().setup_title
        } else {
            text().setup_remove_title
        };
        let mut window = Self {
            context: context.clone(),
            system,
            theme,
            page: Page::Choose,
            task: Some(task),
            old_version: None,
            delete_settings: false,
            commands: vec![Command::SetTitle(title.to_owned())],
        };
        window.find_old_version();
        window
    }

    fn places(&self) -> Option<Places> {
        Places::find(self.task.as_ref()?.all_users()).ok()
    }

    fn find_old_version(&mut self) {
        self.old_version = self.places().and_then(|places| places.installed_version());
    }

    fn start(&mut self) {
        let Some(mut task) = self.task.take() else {
            return;
        };
        let (sender, receiver) = channel();
        let context = self.context.clone();
        std::thread::spawn(move || {
            let result = task.run();
            let _ = sender.send((task, result));
            context.request_repaint();
        });
        self.page = Page::Working(receiver);
    }

    fn title(&self) -> String {
        let texts = text();
        let new = env!("CARGO_PKG_VERSION");
        match (&self.page, &self.task) {
            (Page::Failed(_), _) => texts.setup_failed.to_owned(),
            (_, Some(Task::Uninstall { .. })) => texts.setup_remove_title.to_owned(),
            (Page::Done, _) => texts.setup_done.to_owned(),
            _ => match &self.old_version {
                Some(old) if old != new => fill(texts.setup_welcome_update, &[old, &new]),
                _ => fill(texts.setup_welcome, &[&new]),
            },
        }
    }

    fn choose(&mut self, ui: &mut Ui) {
        let texts = text();
        let theme = self.theme.clone();
        let mut options = match &self.task {
            Some(Task::Install(_, options)) => *options,
            _ => {
                paragraph(ui, &theme, texts.setup_remove_question);
                ui.add_space(10.0);
                let label = texts.setup_remove_settings;
                widgets::checkbox(ui, &theme, &mut self.delete_settings, label);
                return;
            }
        };
        let old = options;
        let (me, all) = (texts.setup_for_me, texts.setup_for_all);
        if widgets::radio(ui, &theme, !old.all_users, me, texts.setup_for_me_hint).clicked() {
            options.all_users = false;
        }
        if widgets::radio(ui, &theme, old.all_users, all, texts.setup_for_all_hint).clicked() {
            options.all_users = true;
        }
        ui.add_space(12.0);
        widgets::checkbox(ui, &theme, &mut options.open_with, texts.setup_open_with);
        widgets::checkbox(ui, &theme, &mut options.desktop, texts.setup_desktop);
        ui.add_space(12.0);
        if let Some(places) = self.places() {
            let folder = format!("{}: {}", texts.setup_folder, places.folder.display());
            let folder = egui::RichText::new(folder).font(widgets::small());
            ui.label(folder.color(theme.text_secondary));
        }
        if options != old {
            if options.all_users != old.all_users
                && let Ok(places) = Places::find(options.all_users)
            {
                options = Options::suggested(&places, options.all_users);
            }
            if let Some(Task::Install(_, stored)) = &mut self.task {
                *stored = options;
            }
            self.find_old_version();
        }
    }

    fn content(&mut self, ui: &mut Ui) {
        let texts = text();
        let theme = self.theme.clone();
        match &self.page {
            Page::Choose => self.choose(ui),
            Page::Working(_) => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(theme.accent));
                    paragraph(ui, &theme, texts.setup_working);
                });
            }
            Page::Failed(failure) => paragraph(ui, &theme, &failure.text()),
            Page::Done => match &self.task {
                Some(Task::Install(_, options)) if options.open_with => {
                    let machine = options.all_users;
                    if widgets::link(ui, &theme, texts.setup_default_apps).clicked() {
                        platform::open_default_apps(machine);
                    }
                }
                Some(Task::Uninstall { .. }) => paragraph(ui, &theme, texts.setup_removed),
                _ => {}
            },
        }
    }

    /// The first one is the main button.
    fn buttons(&self) -> Vec<&'static str> {
        let texts = text();
        let is_install = matches!(self.task, Some(Task::Install(..)));
        match &self.page {
            Page::Choose if !is_install => vec![texts.setup_remove, texts.cancel],
            Page::Choose if self.old_version.is_some() => vec![texts.setup_update, texts.cancel],
            Page::Choose => vec![texts.setup_install, texts.cancel],
            Page::Working(_) => Vec::new(),
            Page::Done if is_install => vec![texts.setup_start, texts.close],
            Page::Done => vec![texts.close],
            Page::Failed(_) => vec![texts.setup_retry, texts.close],
        }
    }

    fn press(&mut self, button: usize) {
        match (&self.page, button) {
            (Page::Choose, 0) => self.start(),
            (Page::Failed(_), 0) => {
                self.page = Page::Choose;
                self.start();
            }
            (Page::Done, 0) => {
                if matches!(self.task, Some(Task::Install(..)))
                    && let Some(places) = self.places()
                {
                    let _ = std::process::Command::new(places.program()).spawn();
                }
                self.commands.push(Command::Close);
            }
            _ => self.commands.push(Command::Close),
        }
    }
}

fn paragraph(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(egui::RichText::new(text).font(body()).color(theme.text));
}

impl Program for SetupWindow {
    fn event(&mut self, event: Event) {
        match event {
            // An installation that has begun is finished.
            Event::CloseRequested if !matches!(self.page, Page::Working(_)) => {
                self.commands.push(Command::Close);
            }
            Event::SystemThemeChanged(system) if system != self.system => {
                self.system = system;
                self.theme = Theme::new(&system, system.dark, Scheme::Standard);
                let smoothing = platform::text_smoothing();
                self.theme.apply(&self.context, &smoothing, &system);
                self.commands.push(colors(&self.theme));
            }
            _ => {}
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        widgets::watch_keyboard(ui);
        if let Page::Working(receiver) = &self.page
            && let Ok((task, result)) = receiver.try_recv()
        {
            self.task = Some(task);
            self.page = match result {
                Ok(()) => {
                    if self.delete_settings {
                        super::delete_settings();
                    }
                    Page::Done
                }
                Err(failure) if failure.is_cancelled() => Page::Choose,
                Err(failure) => Page::Failed(failure),
            };
        }
        let theme = self.theme.clone();
        let screen = ui.max_rect();
        let footer = screen.with_min_y(screen.max.y - CONTROL - 32.0);
        ui.painter().rect_filled(screen, 0.0, theme.dialog);
        let line = Stroke::new(1.0, theme.divider);
        ui.painter().rect_filled(footer, 0.0, theme.dialog_footer);
        ui.painter().hline(footer.x_range(), footer.min.y, line);

        let area = Rect::from_min_max(
            screen.min + vec2(28.0, 24.0),
            pos2(screen.max.x - 28.0, footer.min.y - 8.0),
        );
        widgets::at(ui, area, "content", |ui| {
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                let (icon, color) = match &self.page {
                    Page::Failed(_) => (Icon::Error, theme.error),
                    Page::Done => (Icon::Check, theme.accent),
                    _ => (Icon::Pen, theme.accent),
                };
                icons::paint(ui.painter(), mark, icon, 26.0, color);
                ui.add_space(4.0);
                let title = egui::RichText::new(self.title()).size(20.0).family(bold());
                ui.label(title.color(theme.text));
            });
            ui.add_space(14.0);
            self.content(ui);
        });

        let mut pressed = None;
        let buttons = self.buttons();
        widgets::at(ui, footer.shrink2(vec2(24.0, 16.0)), "buttons", |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (index, label) in buttons.iter().enumerate().rev() {
                    let is_main = index == 0;
                    if widgets::button_with(ui, &theme, label, is_main, true, 120.0).clicked() {
                        pressed = Some(index);
                    }
                }
            });
        });
        let (enter, escape) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Escape),
            )
        });
        let nothing_focused = ui.memory(egui::Memory::focused).is_none();
        if enter && nothing_focused && !buttons.is_empty() {
            pressed = pressed.or(Some(0));
        } else if escape && !buttons.is_empty() {
            pressed = Some(usize::MAX);
        }
        if let Some(button) = pressed {
            self.press(button);
            ui.ctx().request_repaint();
        }
    }

    fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    fn background(&self) -> Color32 {
        self.theme.dialog
    }
}
