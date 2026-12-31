#![windows_subsystem = "windows"]
#![cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "the setup and parts of the window exist only on Windows"
    )
)]

mod actions;
mod app;
mod editor;
mod i18n;
mod markup;
mod platform;
mod settings;
#[cfg(windows)]
mod setup;
mod syntax;
mod text;
mod ui;

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::ExitCode,
};

use platform::OpenRequest;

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

/// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
struct Arguments {
    files: Vec<OpenRequest>,
    new_window: bool,
}

impl Arguments {
    /// An ordinary start opens the files of the last time, whether windows are shared or not.
    fn takes_over_sessions(&self) -> bool {
        !self.new_window
    }

    fn read(arguments: impl Iterator<Item = OsString>) -> Self {
        let mut result = Self::default();
        let mut position = None;
        let mut only_files = false;
        for argument in arguments {
            let text = argument.to_string_lossy();
            if !only_files {
                if text == "--" {
                    only_files = true;
                    continue;
                } else if text == "--new-window" {
                    result.new_window = true;
                    continue;
                } else if let Some(place) = text.strip_prefix("--goto=") {
                    position = parse_position(place);
                    continue;
                }
            }
            let path = PathBuf::from(&argument);
            // `file:12:3`, as compilers write it.
            if !path.exists()
                && let Some((name, place)) = split_position(&text)
                && Path::new(name).exists()
            {
                result.files.push(OpenRequest {
                    path: full(Path::new(name)),
                    position: Some(place),
                });
                continue;
            }
            result.files.push(OpenRequest {
                path: full(&path),
                position: position.take(),
            });
        }
        result
    }
}

/// Another process may have another current folder.
fn full(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// Line and column. The column can be left out.
fn parse_position(text: &str) -> Option<(usize, usize)> {
    let (line, column) = text.split_once(':').unwrap_or((text, "1"));
    Some((line.parse().ok()?, column.parse().ok()?))
}

fn split_position(text: &str) -> Option<(&str, (usize, usize))> {
    let (rest, last) = text.rsplit_once(':')?;
    let last = last.parse().ok()?;
    if let Some((name, line)) = rest.rsplit_once(':')
        && let Ok(line) = line.parse()
    {
        return Some((name, (line, last)));
    }
    Some((rest, (last, 1)))
}

/// The part that runs with the rights of an administrator: puts the text into the file.
fn write_file(from: &Path, to: &Path) -> std::io::Result<()> {
    app::write_bytes(to, &std::fs::read(from)?)
}

fn main() -> ExitCode {
    platform::begin_fast_start();
    trace(format_args!("main"));
    let raw: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let [command, from, to] = &raw[..]
        && command == "--write-file"
    {
        let result = write_file(Path::new(from), Path::new(to));
        let code = result.map_or_else(|error| error.raw_os_error().unwrap_or(1), |()| 0);
        std::process::exit(code);
    }
    #[cfg(windows)]
    if let Some(code) = setup::run(&raw) {
        std::process::exit(code);
    }
    let arguments = Arguments::read(raw.into_iter());
    let start = app::Start::load();
    trace(format_args!("settings read"));
    let passes_on = start.settings.one_window && !arguments.new_window;
    if passes_on && platform::pass_on(&arguments.files) {
        return ExitCode::SUCCESS;
    }
    let options = start.window_options();
    let is_first = arguments.takes_over_sessions();
    let result = platform::run(options, |context| {
        Box::new(app::App::new(context, start, arguments.files, is_first))
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            trace(format_args!("{error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines() {
        let read = |arguments: &[&str]| Arguments::read(arguments.iter().map(OsString::from));
        let here = full(Path::new("Cargo.toml"));
        let other = full(Path::new("missing"));
        let request = |path: &Path, position| OpenRequest {
            path: path.to_owned(),
            position,
        };
        assert_eq!(read(&[]), Arguments::default());
        assert!(read(&["Cargo.toml"]).takes_over_sessions());
        assert!(!read(&["--new-window"]).takes_over_sessions());
        let found = read(&["--new-window", "--goto=3:4", "missing", "Cargo.toml"]);
        assert!(found.new_window);
        let expected = [request(&other, Some((3, 4))), request(&here, None)];
        assert_eq!(found.files, expected);
        let found = read(&["Cargo.toml:12", "Cargo.toml:12:3"]);
        let expected = [request(&here, Some((12, 1))), request(&here, Some((12, 3)))];
        assert_eq!(found.files, expected);
        let found = read(&["--", "--goto=1"]);
        assert_eq!(found.files, [request(&full(Path::new("--goto=1")), None)]);
    }
}
