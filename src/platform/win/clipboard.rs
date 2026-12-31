//! Text in the clipboard.

#![expect(unsafe_code, reason = "the clipboard has no safe interface")]

use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard,
            RegisterClipboardFormatW, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
};
use windows::core::w;

/// The clipboard is open as long as this exists.
struct Open;

impl Open {
    fn new() -> Option<Self> {
        // Another program may have it open for a moment.
        for _ in 0..10 {
            // SAFETY: no preconditions. Closed when `Open` is dropped.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by `new`.
        let _ = unsafe { CloseClipboard() };
    }
}

fn data(format: u32) -> Option<Vec<u8>> {
    let _open = Open::new()?;
    // SAFETY: the memory belongs to the clipboard and stays valid while it is open. `GlobalSize`
    // tells how much there is, so nothing behind it is read, even without a zero at the end.
    unsafe {
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let start = GlobalLock(memory).cast::<u8>();
        if start.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }
}

pub fn text() -> Option<String> {
    let bytes = data(u32::from(CF_UNICODETEXT.0))?;
    let units = bytes.as_chunks::<2>().0.iter();
    let units = units.map(|pair| u16::from_le_bytes(*pair));
    let units: Vec<u16> = units.take_while(|unit| *unit != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

/// The copied part of a website or a document.
pub fn html() -> Option<String> {
    // SAFETY: no preconditions. The same name always gives the same number.
    let format = unsafe { RegisterClipboardFormatW(w!("HTML Format")) };
    crate::markup::html::from_clipboard(&data(format)?)
}

/// Run by `tools/clipboard.py`, which gives it a clipboard of its own.
#[cfg(test)]
#[test]
fn html_of_another_program_is_read() {
    if let Ok(expected) = std::env::var("RWRITE_CLIPBOARD") {
        // Without its content, which could be that of the user if the tool does not work.
        assert!(html().as_ref() == Some(&expected), "HTML");
        assert!(text() == Some(expected), "text");
    }
}

pub fn set_text(text: &str) {
    // Other programs expect the line breaks of Windows.
    let units: Vec<u16> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    let Some(_open) = Open::new() else { return };
    // SAFETY: the memory has the size of `units` and is filled before it is given to the clipboard,
    // which owns it from then on. If it does not take it, it is freed here.
    unsafe {
        let _ = EmptyClipboard();
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, size_of_val(units.as_slice())) else {
            return;
        };
        let start = GlobalLock(memory).cast::<u16>();
        if !start.is_null() {
            start.copy_from_nonoverlapping(units.as_ptr(), units.len());
            let _ = GlobalUnlock(memory);
        }
        if SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))).is_err() {
            let _ = GlobalFree(Some(memory));
        }
    }
}
