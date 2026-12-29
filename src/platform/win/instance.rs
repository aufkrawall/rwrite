//! Passes files on to a window that is already open.
//!
//! The first process of a user holds a mutex. Others look for its window and send it their
//! files. Windows keeps programs with fewer rights from sending to an elevated window, and
//! windows of other users cannot be found. All that a message can do is open files.

#![expect(unsafe_code, reason = "window messages have no safe interface")]

use std::path::PathBuf;

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM},
        System::{
            DataExchange::COPYDATASTRUCT,
            Threading::{CreateMutexW, WaitForSingleObject},
        },
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG,
            SendMessageTimeoutW, WM_COPYDATA,
        },
    },
    core::{PCWSTR, w},
};

use super::window::{CLASS, OPEN_FILES};
use crate::platform::OpenRequest;

/// Whether another process has taken over the files. Otherwise, this one opens a window.
pub fn pass_on(files: &[OpenRequest]) -> bool {
    // SAFETY: the name lives until the call returns. The handle stays open until the process ends.
    let mutex = unsafe { CreateMutexW(None, false, w!("Local\\rWrite-instance")) };
    // If several files are opened at once, the first process may not have its window yet.
    for _ in 0..200 {
        // SAFETY: the strings are constants.
        if let Ok(window) = unsafe { FindWindowW(CLASS, PCWSTR::null()) } {
            return send(window, files);
        }
        let Ok(mutex) = mutex else { return false };
        // SAFETY: the handle is open.
        let result = unsafe { WaitForSingleObject(mutex, 20) };
        if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED {
            return false;
        }
    }
    false
}

fn send(window: HWND, files: &[OpenRequest]) -> bool {
    let text = encode(files);
    let data = COPYDATASTRUCT {
        dwData: OPEN_FILES,
        cbData: text.len() as u32,
        lpData: text.as_ptr().cast_mut().cast(),
    };
    let mut answer = 0;
    // SAFETY: `data` and `text` live until the call returns, and the receiver only reads them.
    unsafe {
        // This process was started by the user, so it may pass on the foreground.
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let _ = AllowSetForegroundWindow(process);
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM((&raw const data) as isize),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut answer),
        );
    }
    answer == 1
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

/// Starts a process with a window of its own.
pub fn start_another(files: &[OpenRequest]) {
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let mut command = std::process::Command::new(program);
    command.arg("--new-window");
    for file in files {
        if let Some((line, column)) = file.position {
            command.arg(format!("--goto={line}:{column}"));
        }
        command.arg(&file.path);
    }
    let _ = command.spawn();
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
