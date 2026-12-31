//! Runs the program in a window: input to egui, and its pictures to the screen.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use egui::{Pos2, Rect, Vec2, epaint::Color32};
use egui_software::{Painter, PixelFormat, PixelRect, ShapeContext, Target};
use windows::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{HDC, HMONITOR},
};

use super::{
    clipboard, dialogs, instance, keyboard,
    present::{Picture, Presenter},
    system,
    window::{self, Areas, Message, Waker, Window},
};
use crate::platform::{
    Command, Event, OpenRequest, Placement, Program, TitleBarAreas, WindowOptions, decode,
};

/// When the next frame is due, also from other threads.
struct Repaint {
    due: Mutex<Option<Instant>>,
    waker: Waker,
    thread: std::thread::ThreadId,
}

impl Repaint {
    fn request(&self, delay: Duration) {
        // Far in the future means never.
        let Some(time) = Instant::now().checked_add(delay) else {
            return;
        };
        let mut due = self.due.lock().unwrap_or_else(PoisonError::into_inner);
        if due.is_none_or(|old| time < old) {
            *due = Some(time);
            if std::thread::current().id() != self.thread {
                self.waker.wake();
            }
        }
    }

    fn due(&self) -> Option<Instant> {
        *self.due.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn clear(&self) {
        *self.due.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

struct Shell {
    window: Window,
    context: egui::Context,
    program: Box<dyn Program>,
    painter: Painter,
    presenter: Presenter,
    pixels: Vec<u32>,
    size: (u32, u32),
    /// The picture has to be drawn in full, because there is none of this size.
    redraw: bool,
    /// Of the pixels: with an opacity if the window may show Mica.
    format: PixelFormat,
    /// The last picture was made while the window was hidden, so it does not have it.
    unseen: bool,
    /// The window should be shown in front of all others, once the shell is not borrowed any more.
    /// Windows then lets the window paint itself before others see it.
    wants_front: bool,
    scale: f32,
    events: Vec<egui::Event>,
    pointer: Pos2,
    start: Instant,
    repaint: Arc<Repaint>,
    focused: bool,
    minimized: bool,
    own_title_bar: bool,
    /// The place before the full screen.
    full_screen: Option<Placement>,
    ime_active: bool,
    /// Those that show the window.
    monitors: Vec<HMONITOR>,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    /// To be run when nothing else is going on.
    static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
}

/// Does nothing if the shell is busy, for example when Windows sends a message to the window
/// while a frame is being made.
fn with_shell(action: impl FnOnce(&mut Shell)) {
    SHELL.with(|shell| {
        if let Ok(mut shell) = shell.try_borrow_mut()
            && let Some(shell) = shell.as_mut()
        {
            action(shell);
        }
    });
}

/// Pixels per unit of egui, with the larger text that the user may have chosen in Windows.
fn scale_of(window: Window) -> f32 {
    window.dpi() as f32 / 96.0 * system::theme().text_scale
}

/// Opens the window and runs until it is closed.
pub fn run(
    options: WindowOptions,
    create: impl FnOnce(&egui::Context) -> Box<dyn Program>,
) -> Result<(), String> {
    let context = egui::Context::default();
    let window = Window::new(&options).map_err(|error| error.message())?;
    crate::trace(format_args!("window created"));
    let repaint = Arc::new(Repaint {
        due: Mutex::new(None),
        waker: window.waker(),
        thread: std::thread::current().id(),
    });
    context.set_request_repaint_callback({
        let repaint = Arc::clone(&repaint);
        move |info| repaint.request(info.delay)
    });
    let program = create(&context);
    crate::trace(format_args!("program created"));
    let maximized = options.placement.is_some_and(|p| p.maximized);
    let has_opacity = system::knows_mica();
    let mut shell = Shell {
        window,
        context,
        program,
        painter: Painter::new(),
        presenter: Presenter::new(window.0, has_opacity),
        pixels: Vec::new(),
        size: (0, 0),
        redraw: true,
        format: if has_opacity {
            PixelFormat::Argb
        } else {
            PixelFormat::Xrgb
        },
        unseen: false,
        wants_front: false,
        scale: scale_of(window),
        events: Vec::new(),
        pointer: Pos2::ZERO,
        start: Instant::now(),
        repaint,
        focused: true,
        minimized: false,
        own_title_bar: options.own_title_bar,
        full_screen: None,
        ime_active: false,
        monitors: vec![system::main_monitor()],
    };
    shell.check_monitors();
    execute(options.colors);
    // The picture is ready before the window appears. If it opens maximized, its size is known
    // only then, and Windows asks for the picture while showing it.
    if !maximized {
        shell.frame();
        crate::trace(format_args!("first picture painted"));
    }
    SHELL.set(Some(shell));
    window.show(maximized);
    crate::trace(format_args!("window shown"));
    system::end_fast_start();

    while window::pump() {
        for command in COMMANDS.take() {
            execute(command);
        }
        let mut wait = None;
        let mut comes_to_front = false;
        with_shell(|shell| {
            let messages = window::take_messages();
            let now = Instant::now();
            let due = shell.repaint.due();
            if messages.is_empty() && due.is_none_or(|due| now < due) {
                wait = Some(due.map(|due| due - now));
            } else {
                shell.handle(messages);
                shell.frame();
            }
            comes_to_front = std::mem::take(&mut shell.wants_front);
        });
        if comes_to_front {
            window.come_to_front();
            continue;
        }
        if let Some(time) = wait
            && COMMANDS.with_borrow(Vec::is_empty)
        {
            window::wait(time);
        }
    }
    SHELL.take();
    Ok(())
}

/// Called by the window while Windows runs its own loop, such as during a resize.
pub fn frame_now() {
    with_shell(|shell| {
        let messages = window::take_messages();
        shell.handle(messages);
        shell.frame();
    });
}

/// For `WM_PAINT`.
pub fn repaint(context: HDC) {
    with_shell(|shell| {
        if shell.size != shell.window.client_size() {
            shell.frame();
        }
        let (width, height) = shell.size;
        shell.presenter.repaint(
            context,
            Picture {
                pixels: &shell.pixels,
                width,
                height,
                background: shell.program.background(),
            },
        );
    });
}

impl Shell {
    fn handle(&mut self, messages: Vec<Message>) {
        for message in messages {
            self.handle_message(message);
        }
    }

    fn position(&self, x: i32, y: i32) -> Pos2 {
        Pos2::new(x as f32, y as f32) / self.scale
    }

    fn handle_message(&mut self, message: Message) {
        use egui::Event as Input;
        match message {
            Message::PointerMoved(x, y) => {
                let position = self.position(x, y);
                if position == self.pointer
                    && self.context.input(|input| input.pointer.has_pointer())
                {
                    return; // Windows repeats the last position after many changes
                }
                self.pointer = position;
                self.events.push(Input::PointerMoved(position));
            }
            Message::PointerButton {
                x,
                y,
                button,
                pressed,
                modifiers,
            } => {
                self.pointer = self.position(x, y);
                self.events.push(Input::PointerButton {
                    pos: self.pointer,
                    button,
                    pressed,
                    modifiers,
                });
            }
            Message::PointerGone => self.events.push(Input::PointerGone),
            Message::Wheel(x, y, modifiers) => self.events.push(Input::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: Vec2::new(x, y) * system::scroll_lines(),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers,
            }),
            Message::Key {
                code,
                pressed,
                repeat,
                modifiers,
            } => {
                self.events.push(Input::ModifiersChanged(modifiers));
                if let Some(key) = keyboard::key(code) {
                    self.events.push(Input::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat,
                        modifiers,
                    });
                    if pressed && modifiers.command_only() || modifiers.shift_only() {
                        self.clipboard_key(key, modifiers, pressed);
                    }
                }
            }
            Message::Text(text) => self.events.push(Input::Text(text)),
            Message::Composition(text, cursor) => {
                if text.is_empty() && !self.ime_active {
                    return;
                }
                self.ime_active = !text.is_empty();
                self.events.push(Input::Ime(egui::ImeEvent::Preedit {
                    text,
                    active_range_chars: Some(cursor..cursor),
                }));
            }
            Message::Composed(text) => {
                self.ime_active = false;
                self.events.push(Input::Ime(egui::ImeEvent::Commit(text)));
            }
            Message::MenuKey => self.program.event(Event::MenuKey),
            Message::Resized => {
                self.check_monitors();
                self.context.request_repaint();
            }
            Message::Moved => {
                self.check_monitors();
                self.report_placement();
            }
            Message::DpiChanged => {
                self.scale = scale_of(self.window);
                self.context.request_repaint();
            }
            Message::Focus(focused) => {
                self.focused = focused;
                self.events.push(Input::WindowFocused(focused));
                self.program.event(Event::Focused(focused));
            }
            Message::Minimized(minimized) => {
                if self.minimized != minimized {
                    self.minimized = minimized;
                    if minimized {
                        self.presenter.release();
                    } else {
                        self.redraw = true;
                    }
                }
                self.report_placement();
            }
            Message::SettingsChanged => {
                self.scale = scale_of(self.window);
                self.context.request_repaint();
                self.monitors.clear();
                self.check_monitors();
            }
            Message::Files(files) => {
                let request = |path| OpenRequest {
                    path,
                    position: None,
                };
                self.program
                    .event(Event::Open(files.into_iter().map(request).collect()));
                self.wants_front = true;
            }
            Message::Passed(text) => {
                self.program.event(Event::Open(decode(&text)));
                self.wants_front = true;
            }
            Message::Close => self.program.event(Event::CloseRequested),
            Message::SessionEnding => self.program.event(Event::SessionEnding),
        }
    }

    /// Text fields expect the clipboard as events of its own.
    fn clipboard_key(&mut self, key: egui::Key, modifiers: egui::Modifiers, pressed: bool) {
        use egui::{Event as Input, Key};
        if !pressed {
            return;
        }
        match (key, modifiers.command) {
            (Key::C | Key::Insert, true) => self.events.push(Input::Copy),
            (Key::X, true) | (Key::Delete, false) => self.events.push(Input::Cut),
            (Key::V, true) | (Key::Insert, false) => {
                if let Some(text) = clipboard::text() {
                    self.events.push(Input::Paste(text));
                }
            }
            _ => {}
        }
    }

    /// Every monitor can have its own ClearType settings.
    fn check_monitors(&mut self) {
        if self.window.is_minimized() && !self.monitors.is_empty() {
            return;
        }
        let monitors = self.window.monitors();
        if monitors != self.monitors {
            let theme = system::theme_on(&monitors);
            self.monitors = monitors;
            self.program.event(Event::SystemThemeChanged(theme));
        }
    }

    fn report_placement(&mut self) {
        if self.full_screen.is_none()
            && let Some(placement) = self.window.placement()
        {
            self.program.event(Event::WindowMoved(placement));
        }
    }

    fn frame(&mut self) {
        let size = self.window.client_size();
        if self.minimized || size.0 == 0 || size.1 == 0 {
            self.repaint.clear();
            self.events.clear();
            self.collect_commands();
            return;
        }
        let screen = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(size.0 as f32, size.1 as f32) / self.scale,
        );
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            max_texture_side: Some(8192),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            focused: self.focused,
            ..egui::RawInput::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(self.scale);
            viewport.focused = Some(self.focused);
            viewport.maximized = Some(self.window.is_maximized());
            viewport.fullscreen = Some(self.full_screen.is_some());
        }
        self.repaint.clear();
        let program = &mut self.program;
        let output = self.context.run_ui(input, |ui| program.frame(ui));
        if let Some(viewport) = output.viewport_output.get(&egui::ViewportId::ROOT) {
            self.repaint.request(viewport.repaint_delay);
        }
        self.handle_output(output.platform_output);
        self.paint(
            size,
            output.textures_delta,
            output.shapes,
            output.pixels_per_point,
        );
        self.collect_commands();
    }

    fn collect_commands(&mut self) {
        let commands = self.program.take_commands();
        for command in &commands {
            if let Command::SetOwnTitleBar(own) = command {
                self.own_title_bar = *own;
            }
        }
        COMMANDS.with_borrow_mut(|waiting| waiting.extend(commands));
    }

    fn handle_output(&mut self, output: egui::PlatformOutput) {
        self.window.set_cursor(output.cursor_icon);
        for command in output.commands {
            match command {
                egui::OutputCommand::CopyText(text) => clipboard::set_text(&text),
                egui::OutputCommand::OpenUrl(url) => system::open_url(&url.url),
                _ => {}
            }
        }
        let scale = self.scale;
        self.window.set_text_input(output.ime.map(|ime| {
            let rect = ime.cursor_rect * scale;
            to_rect(rect)
        }));
    }

    fn paint(
        &mut self,
        size: (u32, u32),
        mut textures: egui::TexturesDelta,
        shapes: Vec<egui::epaint::ClippedShape>,
        scale: f32,
    ) {
        for (id, deltas) in &textures.set {
            for delta in deltas {
                self.painter.set_texture(*id, delta);
            }
        }
        let (width, height) = size;
        if self.size != size {
            self.size = size;
            self.redraw = true;
            self.pixels.clear();
            self.pixels.resize(width as usize * height as usize, 0);
            // A window that was maximized once should not keep that much memory.
            if self.pixels.capacity() / 2 > self.pixels.len() {
                self.pixels.shrink_to_fit();
            }
        }
        let background: Color32 = self.program.background();
        let options = self.context.fonts(|fonts| *fonts.options());
        self.painter.set_text_options(&options);
        let options = self.context.tessellation_options(|options| *options);
        let shape_context = self.context.fonts(|fonts| ShapeContext {
            pixels_per_point: scale,
            options,
            font_tex_size: fonts.font_image_resolution(),
            prepared_discs: fonts.texture_atlas().prepared_discs(),
        });
        if let Some(target) = Target::new(&mut self.pixels, width, height) {
            let mut target = target.with_format(self.format);
            let force = std::mem::take(&mut self.redraw);
            let damage = self.painter.paint_shapes_damaged(
                &mut target,
                &shape_context,
                shapes,
                background,
                force,
            );
            let is_visible = self.window.is_visible();
            let was_unseen = std::mem::replace(&mut self.unseen, !is_visible);
            let changed: Vec<RECT> = if was_unseen || self.presenter.needs_everything() {
                vec![pixel_rect(PixelRect {
                    min_x: 0,
                    min_y: 0,
                    max_x: width as i32,
                    max_y: height as i32,
                })]
            } else {
                damage.dirty_rects.iter().copied().map(pixel_rect).collect()
            };
            let picture = Picture {
                pixels: &self.pixels,
                width,
                height,
                background,
            };
            window::set_background(background);
            if is_visible {
                self.presenter.show(picture, &changed);
            }
        }
        for id in &textures.free {
            self.painter.free_texture(*id);
        }
        textures.clear(); // done with all of them
    }

    fn set_areas(&self, areas: TitleBarAreas) {
        let rect = |rect: Option<Rect>| rect.map_or(RECT::default(), |r| to_rect(r * self.scale));
        self.window.set_areas(Some(Areas {
            height: (areas.height * self.scale) as i32,
            minimize: rect(areas.minimize),
            maximize: rect(areas.maximize),
            close: rect(areas.close),
            content: areas.content.map(rect),
        }));
    }
}

fn to_rect(rect: Rect) -> RECT {
    RECT {
        left: rect.min.x.round() as i32,
        top: rect.min.y.round() as i32,
        right: rect.max.x.round() as i32,
        bottom: rect.max.y.round() as i32,
    }
}

fn pixel_rect(rect: PixelRect) -> RECT {
    RECT {
        left: rect.min_x,
        top: rect.min_y,
        right: rect.max_x,
        bottom: rect.max_y,
    }
}

/// Runs without a borrow of the shell, because system dialogs keep handling messages.
fn execute(command: Command) {
    let Some(window) = window::current() else {
        return;
    };
    let answer = |event: Event| {
        with_shell(|shell| {
            shell.program.event(event);
            shell.context.request_repaint();
        });
    };
    match command {
        Command::SetTitle(title) => window.set_title(&title),
        Command::SetColors {
            dark,
            title_bar,
            text,
            border,
            mica,
        } => {
            system::set_dark_dialogs(dark);
            window.set_colors(dark, text, border);
            window.set_mica(mica, title_bar);
        }
        Command::SetOwnTitleBar(own) => {
            window.set_own_title_bar(own);
            if !own {
                window.set_areas(None);
            }
        }
        Command::SetTitleBarAreas(areas) => with_shell(|shell| shell.set_areas(areas)),
        Command::DragWindow => window.drag(),
        Command::Minimize => window.minimize(),
        Command::ToggleMaximized => window.toggle_maximized(),
        Command::SetFullScreen(full) => {
            let mut change = None;
            with_shell(|shell| {
                if full != shell.full_screen.is_some() {
                    let back = if full {
                        shell.full_screen = shell.window.placement();
                        None
                    } else {
                        shell.full_screen.take()
                    };
                    change = Some((shell.own_title_bar, back));
                }
            });
            if let Some((own, back)) = change {
                window.set_full_screen(full, own, back);
            }
        }
        Command::SetOnTop(on_top) => window.set_on_top(on_top),
        Command::StayInBackground => window.hide(),
        Command::Close => window.close(),
        Command::ChooseFilesToOpen { folder, encoding } => {
            let files = dialogs::open_files(window, folder.as_deref());
            if !files.is_empty() {
                answer(Event::OpenChosen(files, encoding));
            }
        }
        Command::ChooseFileToSave { id, folder, name } => {
            answer(match dialogs::save_file(window, folder.as_deref(), &name) {
                Some(path) => Event::SaveChosen(id, path),
                None => Event::SaveCancelled,
            });
        }
        Command::Print(job) => dialogs::print(window, &job),
        Command::Paste => {
            if let Some(text) = clipboard::text() {
                with_shell(|shell| {
                    shell.events.push(egui::Event::Paste(text));
                    shell.context.request_repaint();
                });
            }
        }
        Command::ReadFormatted => answer(Event::Formatted(clipboard::html())),
        Command::ShowInFolder(path) => system::show_in_folder(&path),
        Command::OpenUrl(url) => system::open_url(&url),
        Command::NewWindow(files) => instance::start_another(&files),
    }
}
