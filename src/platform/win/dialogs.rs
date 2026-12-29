//! The dialogs of Windows for files and printing.

#![expect(unsafe_code, reason = "COM and GDI have no safe interface")]

use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::GlobalFree,
        Graphics::Gdi::{
            CreateFontW, DEFAULT_CHARSET, DeleteDC, DeleteObject, FF_DONTCARE, FW_NORMAL,
            GetDeviceCaps, GetTextExtentExPointW, GetTextExtentPoint32W, GetTextMetricsW, HDC,
            HORZRES, LOGPIXELSX, LOGPIXELSY, SelectObject, TEXTMETRICW, TextOutW, VERTRES,
        },
        Storage::Xps::{DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree,
        },
        UI::{
            Controls::Dialogs::{
                PD_NOPAGENUMS, PD_NOSELECTION, PD_RESULT_PRINT, PD_RETURNDC,
                PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW, PrintDlgExW, START_PAGE_GENERAL,
            },
            Shell::{
                Common::COMDLG_FILTERSPEC, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog,
                IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
                SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
            },
        },
    },
    core::{HSTRING, Interface, PCWSTR, Result, w},
};

use super::window::Window;
use crate::{i18n::text, platform::PrintJob};

/// COM stays ready on this thread until the program ends.
pub fn start_com() {
    // SAFETY: no preconditions. An error means that it is ready already.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn path_of(item: &IShellItem) -> Result<PathBuf> {
    // SAFETY: the returned string ends with a zero. It is copied, and then freed once.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok(path.into())
    }
}

fn set_folder(dialog: &IFileDialog, folder: Option<&Path>) {
    if let Some(folder) = folder {
        // SAFETY: the string lives until the call returns.
        unsafe {
            let item: Result<IShellItem> =
                SHCreateItemFromParsingName(&HSTRING::from(folder), None);
            if let Ok(item) = item {
                let _ = dialog.SetFolder(&item);
            }
        }
    }
}

pub fn open_files(window: Window, folder: Option<&Path>) -> Vec<PathBuf> {
    start_com();
    let ask = || -> Result<Vec<PathBuf>> {
        // SAFETY: methods of live objects.
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog.SetOptions(
                options | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST,
            )?;
            set_folder(&dialog.cast()?, folder);
            dialog.Show(Some(window.0))?;
            let items = dialog.GetResults()?;
            (0..items.GetCount()?)
                .map(|index| path_of(&items.GetItemAt(index)?))
                .collect()
        }
    };
    ask().unwrap_or_default() // closing the dialog is an error, too
}

pub fn save_file(window: Window, folder: Option<&Path>, name: &str) -> Option<PathBuf> {
    start_com();
    let ask = || -> Result<PathBuf> {
        let all = HSTRING::from(text().all_files);
        let filter = [COMDLG_FILTERSPEC {
            pszName: PCWSTR(all.as_ptr()),
            pszSpec: w!("*.*"),
        }];
        // SAFETY: methods of live objects; the strings live until the end of the block.
        unsafe {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog.SetOptions(options | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
            dialog.SetFileTypes(&filter)?;
            dialog.SetFileName(&HSTRING::from(name))?;
            set_folder(&dialog.cast()?, folder);
            dialog.Show(Some(window.0))?;
            path_of(&dialog.GetResult()?)
        }
    };
    ask().ok()
}

/// Asks for the printer and prints the text with page numbers.
pub fn print(window: Window, job: &PrintJob) {
    start_com();
    let mut dialog = PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: window.0,
        Flags: PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..PRINTDLGEXW::default()
    };
    // SAFETY: `lStructSize` tells the size of the structure. The memory and the context that the
    // dialog returns are freed once.
    unsafe {
        let shown = PrintDlgExW(&mut dialog);
        for memory in [dialog.hDevMode, dialog.hDevNames] {
            if !memory.is_invalid() {
                let _ = GlobalFree(Some(memory));
            }
        }
        if dialog.hDC.is_invalid() {
            return;
        }
        if shown.is_ok() && dialog.dwResultAction == PD_RESULT_PRINT {
            print_pages(dialog.hDC, job);
        }
        let _ = DeleteDC(dialog.hDC);
    }
}

fn print_pages(context: HDC, job: &PrintJob) {
    let name = HSTRING::from(&job.name);
    let document = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: PCWSTR(name.as_ptr()),
        ..DOCINFOW::default()
    };
    // SAFETY: `context` is a valid printer. The font is selected only until it is deleted.
    unsafe {
        if StartDocW(context, &document) <= 0 {
            return;
        }
        let dpi = GetDeviceCaps(Some(context), LOGPIXELSY);
        let font = CreateFontW(
            -dpi * 10 / 72,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            Default::default(),
            Default::default(),
            Default::default(),
            u32::from(FF_DONTCARE.0),
            &HSTRING::from(&job.font),
        );
        let old = SelectObject(context, font.into());
        Pages::new(context).print(job);
        SelectObject(context, old);
        let _ = DeleteObject(font.into());
        EndDoc(context);
    }
}

struct Pages {
    context: HDC,
    left: i32,
    top: i32,
    width: i32,
    bottom: i32,
    line_height: i32,
    y: i32,
    page: usize,
}

impl Pages {
    fn new(context: HDC) -> Self {
        let mut metrics = TEXTMETRICW::default();
        // SAFETY: `context` is a valid printer, and `metrics` lives until the call returns.
        let (dpi_x, dpi_y, width, height) = unsafe {
            let _ = GetTextMetricsW(context, &mut metrics);
            (
                GetDeviceCaps(Some(context), LOGPIXELSX),
                GetDeviceCaps(Some(context), LOGPIXELSY),
                GetDeviceCaps(Some(context), HORZRES),
                GetDeviceCaps(Some(context), VERTRES),
            )
        };
        let (left, top) = (dpi_x * 2 / 3, dpi_y * 2 / 3);
        Self {
            context,
            left,
            top,
            width: width - 2 * left,
            bottom: height - top,
            line_height: metrics.tmHeight + metrics.tmExternalLeading,
            y: i32::MAX,
            page: 0,
        }
    }

    fn write(&self, x: i32, y: i32, text: &[u16]) {
        // SAFETY: `context` is a valid printer, and the slice has its length.
        let _ = unsafe { TextOutW(self.context, x, y, text) };
    }

    fn text_width(&self, text: &[u16]) -> i32 {
        let mut size = Default::default();
        // SAFETY: as above.
        let _ = unsafe { GetTextExtentPoint32W(self.context, text, &mut size) };
        size.cx
    }

    /// How many units fit into `width`.
    fn fitting(&self, text: &[u16], width: i32) -> usize {
        let mut count = 0;
        let mut size = Default::default();
        // SAFETY: the pointer and the length belong to the slice, and the targets live until the
        // call returns.
        let _ = unsafe {
            GetTextExtentExPointW(
                self.context,
                PCWSTR(text.as_ptr()),
                text.len() as i32,
                width,
                Some(&mut count),
                None,
                &mut size,
            )
        };
        (count.max(1) as usize).min(text.len())
    }

    fn next_page(&mut self, name: &[u16]) {
        // SAFETY: `context` is a valid printer with a document.
        unsafe {
            if self.page != 0 {
                EndPage(self.context);
            }
            StartPage(self.context);
        }
        self.page += 1;
        let number: Vec<u16> = self.page.to_string().encode_utf16().collect();
        self.write(self.left, self.top, name);
        let right = self.left + self.width - self.text_width(&number);
        self.write(right, self.top, &number);
        self.y = self.top + self.line_height * 2;
    }

    fn print(mut self, job: &PrintJob) {
        let name: Vec<u16> = job.name.encode_utf16().collect();
        let digits = job.text.line_count().to_string().len();
        let zeros: Vec<u16> = "0".repeat(digits + 2).encode_utf16().collect();
        let indent = if job.line_numbers {
            self.text_width(&zeros)
        } else {
            0
        };
        for index in 0..job.text.line_count() {
            let mut column = 0;
            let mut line = String::new();
            for char in job.text.line(index).chars() {
                let width = if char == '\t' {
                    job.tab_width - column % job.tab_width
                } else {
                    line.push(char);
                    column += 1;
                    continue;
                };
                line.extend(std::iter::repeat_n(' ', width));
                column += width;
            }
            let units: Vec<u16> = line.encode_utf16().collect();
            let mut rest = units.as_slice();
            let mut first = true;
            while first || !rest.is_empty() {
                if self.bottom < self.y.saturating_add(self.line_height) {
                    self.next_page(&name);
                }
                if first && job.line_numbers {
                    let number = format!("{:>digits$}", index + 1);
                    let number: Vec<u16> = number.encode_utf16().collect();
                    self.write(self.left, self.y, &number);
                }
                first = false;
                if !rest.is_empty() {
                    let count = self.fitting(rest, self.width - indent);
                    self.write(self.left + indent, self.y, &rest[..count]);
                    rest = &rest[count..];
                }
                self.y += self.line_height;
            }
        }
        // SAFETY: as above. The loop has started at least one page.
        unsafe { EndPage(self.context) };
    }
}
