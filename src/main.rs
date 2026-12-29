#![windows_subsystem = "windows"]

mod actions;
mod editor;
mod i18n;
mod platform;
mod settings;
mod syntax;
mod text;
mod ui;

fn trace(message: std::fmt::Arguments<'_>) {
    if let Some(path) = std::env::var_os("RWRITE_TRACE") {
        use std::io::Write;
        let file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path);
        if let Ok(mut file) = file {
            let age = platform::process_age().as_secs_f64() * 1000.0;
            let _ = writeln!(file, "{age:8.1} ms  {message}");
        }
    }
}

struct Demo;
impl platform::Program for Demo {
    fn event(&mut self, event: platform::Event) {
        if matches!(event, platform::Event::CloseRequested) {
            std::process::exit(0);
        }
    }
    fn frame(&mut self, ui: &mut egui::Ui) {
        ui.label("Hello äöü World");
        if ui.button("button").clicked() {}
    }
    fn take_commands(&mut self) -> Vec<platform::Command> {
        Vec::new()
    }
    fn background(&self) -> egui::Color32 {
        egui::Color32::from_gray(32)
    }
}

fn main() {
    platform::begin_fast_start();
    trace(format_args!("main"));
    let options = platform::WindowOptions {
        placement: None,
        own_title_bar: false,
        on_top: false,
        colors: platform::Command::SetColors {
            dark: true,
            title_bar: egui::Color32::from_gray(32),
            text: egui::Color32::WHITE,
            border: egui::Color32::TRANSPARENT,
        },
    };
    let _ = platform::run(options, |context| {
        ui::fonts::install(context, None);
        ui::fonts::install_fallback(context);
        Box::new(Demo)
    });
}
