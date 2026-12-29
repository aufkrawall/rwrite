#![windows_subsystem = "windows"]

mod actions;
mod editor;
mod i18n;
mod platform;
mod syntax;
mod text;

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
        let mut fonts = egui::FontDefinitions::empty();
        for (name, file, family) in [
            ("ui", "SegUIVar.ttf", egui::FontFamily::Proportional),
            ("mono", "consola.ttf", egui::FontFamily::Monospace),
        ] {
            let data = std::fs::read(platform::fonts_folder().join(file)).expect("font");
            fonts.font_data.insert(
                name.into(),
                std::sync::Arc::new(egui::FontData::from_owned(data)),
            );
            fonts.families.entry(family).or_default().push(name.into());
        }
        context.set_fonts(fonts);
        Box::new(Demo)
    });
}
