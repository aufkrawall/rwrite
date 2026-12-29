//! Text in the clipboard.

#![expect(unsafe_code, reason = "the clipboard has no safe interface")]

use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
};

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

pub fn text() -> Option<String> {
    let _open = Open::new()?;
    // SAFETY: the memory belongs to the clipboard and stays valid while it is open. `GlobalSize`
    // tells how much there is, so nothing behind it is read, even without a zero at the end.
    let text = unsafe {
        let memory = HGLOBAL(GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?.0);
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
        let length = units
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..length]);
        let _ = GlobalUnlock(memory);
        text
    };
    Some(text)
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
