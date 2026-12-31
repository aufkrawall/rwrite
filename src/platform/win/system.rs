//! Settings of Windows, and small services.

#![expect(unsafe_code, reason = "Windows functions have no safe interface")]

use std::{
    cell::Cell,
    ffi::{OsStr, c_void},
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use egui::{Color32, epaint::text::SubpixelMode};
use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME, HWND, POINT},
        Globalization::{
            DATE_SHORTDATE, GetACP, GetDateFormatEx, GetTimeFormatEx, GetUserDefaultUILanguage,
            TIME_NOSECONDS,
        },
        Graphics::Gdi::{
            COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW,
            COLOR_WINDOWTEXT, DEVMODEW, DM_DISPLAYORIENTATION, DMDO_90, DMDO_270,
            ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, GetSysColor, HMONITOR,
            MONITOR_DEFAULTTOPRIMARY, MONITORINFOEXW, MonitorFromPoint, SYS_COLOR_INDEX,
        },
        Storage::FileSystem::{REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW},
        System::{
            LibraryLoader::{
                GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
                SetDefaultDllDirectories,
            },
            SystemInformation::GetSystemTimePreciseAsFileTime,
            Threading::{
                GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, HIGH_PRIORITY_CLASS,
                INFINITE, NORMAL_PRIORITY_CLASS, PROCESS_CREATION_FLAGS, SetPriorityClass,
                WaitForSingleObject,
            },
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Shell::{
                IsUserAnAdmin, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
                ShellExecuteW,
            },
            WindowsAndMessaging::{
                FE_FONTSMOOTHINGCLEARTYPE, FE_FONTSMOOTHINGORIENTATIONBGR, GetCaretBlinkTime,
                GetSystemMetrics, SM_REMOTESESSION, SPI_GETCLIENTAREAANIMATION,
                SPI_GETFONTSMOOTHING, SPI_GETFONTSMOOTHINGORIENTATION, SPI_GETFONTSMOOTHINGTYPE,
                SPI_GETHIGHCONTRAST, SPI_GETWHEELSCROLLLINES, SW_SHOWNORMAL,
                SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
                SystemParametersInfoW,
            },
        },
    },
    core::{HSTRING, PCSTR, PCWSTR, w},
};

use super::registry::{self, Root};
use crate::platform::{FontFile, HighContrast, SystemTheme, TextSmoothing};

/// The first of [`mono_fonts`].
pub const DEFAULT_FONT: &str = "Consolas";
/// Fonts with hair-thin strokes, which Windows draws stronger than others.
pub const THIN_FONTS: &[&str] = &[
    "Courier New",
    "Fixed Miriam Transparent",
    "Miriam Fixed",
    "Rod",
    "Rod Transparent",
    "Simplified Arabic Fixed",
];

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const ACCENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";

/// A start should be quick even if all cores are busy. See [`end_fast_start`].
pub fn begin_fast_start() {
    set_priority(HIGH_PRIORITY_CLASS);
    // From now on, libraries are only loaded from the folder of Windows.
    // SAFETY: no preconditions.
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

pub fn end_fast_start() {
    set_priority(NORMAL_PRIORITY_CLASS);
}

fn set_priority(class: PROCESS_CREATION_FLAGS) {
    // SAFETY: the handle stands for this process and needs no closing.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), class) };
}

/// How long this process exists.
pub fn process_age() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the targets live until the calls return.
    let now = unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user);
        GetSystemTimePreciseAsFileTime()
    };
    let ticks = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Duration::from_nanos(ticks(&now).saturating_sub(ticks(&times[0])) * 100)
}

/// For settings that are a number or a truth value.
fn parameter(action: SYSTEM_PARAMETERS_INFO_ACTION) -> Option<u32> {
    let mut value = 0u32;
    let target = Some((&raw mut value).cast());
    // SAFETY: only used for settings whose value has 32 bits.
    unsafe { SystemParametersInfoW(action, 0, target, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }
        .ok()?;
    Some(value)
}

/// How many lines one notch of the wheel scrolls.
pub fn scroll_lines() -> f32 {
    const WHOLE_PAGE: u32 = u32::MAX;
    match parameter(SPI_GETWHEELSCROLLLINES) {
        Some(WHOLE_PAGE) => 30.0,
        Some(lines) => lines.min(100) as f32,
        None => 3.0,
    }
}

pub fn main_monitor() -> HMONITOR {
    // SAFETY: no preconditions.
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

/// Before there is a window.
pub fn theme() -> SystemTheme {
    theme_on(&[main_monitor()])
}

pub fn theme_on(monitors: &[HMONITOR]) -> SystemTheme {
    let dark = registry::number(Root::User, PERSONALIZE, "AppsUseLightTheme") == Some(0);
    // Eight colors with 4 bytes, from light to dark; the fourth is the chosen one.
    let palette = registry::bytes(Root::User, ACCENT, "AccentPalette").unwrap_or_default();
    let shade = |index: usize| {
        let color = palette.get(index * 4..index * 4 + 3)?;
        Some(Color32::from_rgb(color[0], color[1], color[2]))
    };
    let accent = if dark {
        shade(1).unwrap_or(Color32::from_rgb(0x60, 0xCD, 0xFF))
    } else {
        shade(4).unwrap_or(Color32::from_rgb(0x00, 0x5F, 0xB8))
    };
    let scale = registry::number(
        Root::User,
        r"Software\Microsoft\Accessibility",
        "TextScaleFactor",
    );
    // SAFETY: no preconditions.
    let blink = unsafe { GetCaretBlinkTime() };
    SystemTheme {
        dark,
        high_contrast: high_contrast(),
        accent,
        mica: has_mica(),
        text_scale: scale.unwrap_or(100).clamp(100, 225) as f32 / 100.0,
        animations: parameter(SPI_GETCLIENTAREAANIMATION) != Some(0),
        caret_blink: (blink != 0 && blink != u32::MAX)
            .then(|| Duration::from_millis(u64::from(blink))),
        smoothing: common_smoothing(monitors.iter().map(|monitor| text_smoothing(*monitor))),
    }
}

/// Windows 11 has Mica for every program since version 22H2.
pub fn knows_mica() -> bool {
    const FIRST_BUILD: u32 = 22621;
    let build = registry::string(
        Root::Machine,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    );
    let build = build.and_then(|build| build.parse().ok());
    build.is_some_and(|build: u32| FIRST_BUILD <= build)
}

/// Whether it would be more than a plain color.
fn has_mica() -> bool {
    // SAFETY: no preconditions.
    let remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
    knows_mica()
        && registry::number(Root::User, PERSONALIZE, "EnableTransparency") != Some(0)
        && !remote
}

fn high_contrast() -> Option<HighContrast> {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: `cbSize` tells the size of the structure.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    if !info.dwFlags.contains(HCF_HIGHCONTRASTON) {
        return None;
    }
    let color = |index: SYS_COLOR_INDEX| {
        // SAFETY: no preconditions.
        let [r, g, b, _] = unsafe { GetSysColor(index) }.to_le_bytes();
        Color32::from_rgb(r, g, b)
    };
    Some(HighContrast {
        background: color(COLOR_WINDOW),
        text: color(COLOR_WINDOWTEXT),
        selection: color(COLOR_HIGHLIGHT),
        selected_text: color(COLOR_HIGHLIGHTTEXT),
        disabled: color(COLOR_GRAYTEXT),
        link: color(COLOR_HOTLIGHT),
    })
}

/// Colored edges only where they are right for every monitor that shows the window.
fn common_smoothing(mut all: impl Iterator<Item = TextSmoothing>) -> TextSmoothing {
    let mut result = all.next().unwrap_or_default();
    if all.any(|other| other != result) {
        result.subpixel = SubpixelMode::Off;
    }
    result
}

/// The name of the monitor, such as `DISPLAY1`, and whether it stands upright. The parts of its
/// pixels are then above each other instead of side by side.
fn monitor_details(monitor: HMONITOR) -> Option<(String, bool)> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `cbSize` tells that `info` is the larger one of the two possible structures.
    unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) }
        .ok()
        .ok()?;
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..DEVMODEW::default()
    };
    // SAFETY: the name ends with a zero, and `dmSize` tells the size of `mode`.
    let is_known = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut mode,
        )
    };
    let is_upright = is_known.as_bool() && mode.dmFields.contains(DM_DISPLAYORIENTATION) && {
        // SAFETY: for displays, Windows fills in this part of the union.
        let orientation = unsafe { mode.Anonymous1.Anonymous2.dmDisplayOrientation };
        orientation == DMDO_90 || orientation == DMDO_270
    };
    let end = info.szDevice.iter().position(|unit| *unit == 0)?;
    let name = String::from_utf16_lossy(&info.szDevice[..end]);
    let name = name.trim_start_matches(r"\\.\").to_owned();
    Some((name, is_upright))
}

/// The ClearType settings, without loading DirectWrite, which reads them from the same places.
fn text_smoothing(monitor: HMONITOR) -> TextSmoothing {
    let mut result = TextSmoothing::default();
    let (name, is_upright) = monitor_details(monitor).unwrap_or_default();
    let key = format!(r"Software\Microsoft\Avalon.Graphics\{name}");
    let value = |name| registry::number(Root::User, &key, name).map(|value| value as f32);
    if let Some(gamma) = value("GammaLevel") {
        result.gamma = (gamma / 1000.0).clamp(1.0, 2.2);
    }
    if let Some(contrast) = value("EnhancedContrastLevel") {
        result.contrast = (contrast / 100.0).clamp(0.0, 10.0);
    }
    if let Some(level) = value("ClearTypeLevel") {
        result.cleartype_level = (level / 100.0).clamp(0.0, 1.0);
    }
    // Remote sessions compress the picture, which makes the colored edges visible.
    // SAFETY: no preconditions.
    let remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
    let on = !remote
        && !is_upright
        && parameter(SPI_GETFONTSMOOTHING).is_some_and(|value| value != 0)
        && parameter(SPI_GETFONTSMOOTHINGTYPE) == Some(FE_FONTSMOOTHINGCLEARTYPE);
    if on {
        let is_reversed =
            parameter(SPI_GETFONTSMOOTHINGORIENTATION) == Some(FE_FONTSMOOTHINGORIENTATIONBGR);
        // The choice for this monitor comes first.
        result.subpixel = match value("PixelStructure") {
            Some(0.0) => SubpixelMode::Off,
            Some(2.0) => SubpixelMode::Bgr,
            None if is_reversed => SubpixelMode::Bgr,
            _ => SubpixelMode::Rgb,
        };
    }
    result
}

/// `Some("de")` for a German Windows.
pub fn language() -> Option<&'static str> {
    const GERMAN: u16 = 0x07;
    // SAFETY: no preconditions.
    let language = unsafe { GetUserDefaultUILanguage() };
    (language & 0x3FF == GERMAN).then_some("de")
}

/// The number of the encoding that old programs use.
pub fn code_page() -> u32 {
    // SAFETY: no preconditions.
    unsafe { GetACP() }
}

fn fonts_folder() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&windows).join("Fonts")
}

/// The one for all users, and the one for fonts that this user has installed.
pub fn font_folders() -> Vec<PathBuf> {
    let own = std::env::var_os("LOCALAPPDATA")
        .map(|folder| Path::new(&folder).join(r"Microsoft\Windows\Fonts"));
    std::iter::once(fonts_folder()).chain(own).collect()
}

fn font_files(names: &[(&str, u32)]) -> Vec<FontFile> {
    let folder = fonts_folder();
    names
        .iter()
        .map(|(name, index)| FontFile {
            path: folder.join(name),
            index: *index,
        })
        .collect()
}

/// The first one that exists is used.
pub fn ui_fonts() -> Vec<FontFile> {
    font_files(&[("SegUIVar.ttf", 0), ("segoeui.ttf", 0)])
}

/// Nothing if the font for the user interface has all weights.
pub fn bold_ui_fonts() -> Vec<FontFile> {
    if fonts_folder().join("SegUIVar.ttf").exists() {
        return Vec::new();
    }
    font_files(&[("seguisb.ttf", 0), ("segoeuib.ttf", 0)])
}

pub fn mono_fonts() -> Vec<FontFile> {
    font_files(&[("consola.ttf", 0), ("cour.ttf", 0)])
}

/// Fonts that probably have a character, the best first.
pub fn fonts_for(char: char) -> Vec<FontFile> {
    let names: &[(&str, u32)] = match char as u32 {
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE => {
            &[("segoeui.ttf", 0), ("arial.ttf", 0)]
        }
        0x0900..=0x0DFF | 0x1C50..=0x1C7F => &[("Nirmala.ttc", 0), ("Nirmala.ttf", 0)],
        0x0E00..=0x0EFF | 0x1780..=0x17FF => &[("LeelawUI.ttf", 0)],
        0x1000..=0x109F => &[("mmrtext.ttf", 0)],
        0x1200..=0x167F => &[("ebrima.ttf", 0), ("gadugi.ttf", 0)],
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7FF => &[("malgun.ttf", 0)],
        0x3040..=0x30FF | 0x31F0..=0x31FF => {
            &[("YuGothR.ttc", 0), ("msgothic.ttc", 0), ("msyh.ttc", 0)]
        }
        0x2E80..=0xA4CF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF
        | 0x2_0000..=0x3_FFFF => &[
            ("msyh.ttc", 0),
            ("YuGothR.ttc", 0),
            ("msgothic.ttc", 0),
            ("simsunb.ttf", 0),
            ("malgun.ttf", 0),
        ],
        0x1_F000..=0x1_FAFF => &[("seguiemj.ttf", 0), ("seguisym.ttf", 0)],
        0x1_0000.. => &[
            ("seguisym.ttf", 0),
            ("cambria.ttc", 1),
            ("seguihis.ttf", 0),
            ("seguiemj.ttf", 0),
        ],
        _ => &[
            ("segoeui.ttf", 0),
            ("seguisym.ttf", 0),
            ("seguiemj.ttf", 0),
            ("cambria.ttc", 1),
            ("msyh.ttc", 0),
        ],
    };
    font_files(names)
}

/// For the settings.
pub fn config_folder() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("APPDATA")?).join("rWrite"))
}

/// For recovery files, which should not travel to other computers.
pub fn state_folder() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("LOCALAPPDATA")?).join("rWrite"))
}

/// Makes system dialogs and the window menu dark. There is no documented way; the function has
/// had this number since Windows 10 1903, and without it, they just stay light.
pub fn set_dark_dialogs(dark: bool) {
    thread_local!(static CURRENT: Cell<Option<bool>> = const { Cell::new(None) });
    if CURRENT.replace(Some(dark)) == Some(dark) {
        return;
    }
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    // SAFETY: the library is part of Windows and stays loaded. The signatures are those that all
    // Windows versions since 1903 have, and older ones are not supported.
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return;
        };
        let function =
            |number: usize| GetProcAddress(library, PCSTR(std::ptr::without_provenance(number)));
        if let (Some(set), Some(flush)) = (
            function(SET_PREFERRED_APP_MODE),
            function(FLUSH_MENU_THEMES),
        ) {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: extern "system" fn() = std::mem::transmute(flush);
            set(if dark { FORCE_DARK } else { FORCE_LIGHT });
            flush();
        }
    }
}

fn shell_open(target: &str, parameters: Option<&str>) {
    let parameters = parameters.map(HSTRING::from);
    // SAFETY: the strings live until the call returns.
    unsafe {
        ShellExecuteW(
            Some(HWND(std::ptr::null_mut::<c_void>())),
            w!("open"),
            &HSTRING::from(target),
            parameters
                .as_ref()
                .map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
}

/// Only for web addresses, so that a text cannot start a program.
pub fn open_url(url: &str) {
    if ["https://", "http://", "mailto:"]
        .iter()
        .any(|s| url.starts_with(s))
    {
        shell_open(url, None);
    }
}

/// The page of Windows' settings where the program can become the default one.
pub fn open_default_apps(all_users: bool) {
    let scope = if all_users { "Machine" } else { "User" };
    shell_open(
        &format!("ms-settings:defaultapps?registeredApp{scope}=rWrite"),
        None,
    );
}

/// Whether this process may change what belongs to all users.
pub fn is_administrator() -> bool {
    // SAFETY: no preconditions.
    unsafe { IsUserAnAdmin() }.as_bool()
}

pub fn show_in_folder(path: &Path) {
    shell_open(
        "explorer.exe",
        Some(&format!("/select,\"{}\"", path.display())),
    );
}

/// Puts `new` in the place of `target`, which keeps its permissions and attributes.
pub fn replace_file(new: &Path, target: &Path) -> io::Result<()> {
    // SAFETY: the strings live until the call returns.
    let replaced = unsafe {
        ReplaceFileW(
            &HSTRING::from(target),
            &HSTRING::from(new),
            None,
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            None,
            None,
        )
    };
    Ok(replaced?)
}

/// Starts this program again with more rights, waits for it and returns whether it succeeded.
pub fn run_as_administrator(arguments: &[&OsStr]) -> io::Result<()> {
    let program = HSTRING::from(std::env::current_exe()?.as_os_str());
    // Names of files on Windows cannot have quotation marks.
    let quoted: Vec<String> = arguments
        .iter()
        .map(|argument| format!("\"{}\"", argument.to_string_lossy()))
        .collect();
    let parameters = HSTRING::from(quoted.join(" "));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..SHELLEXECUTEINFOW::default()
    };
    let mut code = 1;
    // SAFETY: `cbSize` tells the size of the structure, and the strings live until the end. The
    // handle is closed once.
    unsafe {
        ShellExecuteExW(&mut info)?;
        WaitForSingleObject(info.hProcess, INFINITE);
        let result = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        result?;
    }
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// The current time in the way the user has set up in Windows.
pub fn date_and_time() -> String {
    let mut date = [0u16; 100];
    let mut time = [0u16; 100];
    // SAFETY: the buffers live until the calls return. No time means the current one, and no name
    // of a language means that of the user.
    let (date_length, time_length) = unsafe {
        let user = PCWSTR::null();
        let format = PCWSTR::null();
        (
            GetDateFormatEx(user, DATE_SHORTDATE, None, format, Some(&mut date), None),
            GetTimeFormatEx(user, TIME_NOSECONDS, None, format, Some(&mut time)),
        )
    };
    // The length includes the zero at the end.
    let text = |buffer: &[u16], length: i32| {
        let length = (length.max(1) - 1) as usize;
        String::from_utf16_lossy(&buffer[..length])
    };
    format!("{} {}", text(&date, date_length), text(&time, time_length))
}

/// Asks a server with the program `curl`, which is part of Windows.
pub fn https_get(host: &str, path: &str) -> io::Result<String> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let output = std::process::Command::new(Path::new(&windows).join(r"System32\curl.exe"))
        // The first argument keeps it from reading settings of the user.
        .args(["--disable", "--silent", "--fail", "--max-time", "15"])
        .args(["--proto", "=https", "--max-filesize", "1000000"])
        .args(["--user-agent", "rWrite"])
        .arg(format!("https://{host}{path}"))
        .creation_flags(NO_WINDOW)
        .output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(io::Error::other(output.status.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colored_edges_only_if_right_for_every_monitor() {
        let usual = TextSmoothing {
            subpixel: SubpixelMode::Rgb,
            ..TextSmoothing::default()
        };
        let upright = TextSmoothing::default();
        let reversed = TextSmoothing {
            subpixel: SubpixelMode::Bgr,
            ..usual
        };
        let common = |all: &[TextSmoothing]| common_smoothing(all.iter().copied()).subpixel;
        assert_eq!(common(&[usual]), SubpixelMode::Rgb);
        assert_eq!(common(&[usual, usual]), SubpixelMode::Rgb);
        assert_eq!(common(&[usual, upright]), SubpixelMode::Off);
        assert_eq!(common(&[usual, reversed]), SubpixelMode::Off);
        assert_eq!(common(&[]), SubpixelMode::Off);
    }

    #[test]
    fn monitors_have_the_names_of_the_registry() {
        // A computer without a display has no name to check.
        if let Some((name, _)) = monitor_details(main_monitor()) {
            let number = name
                .strip_prefix("DISPLAY")
                .or(name.strip_prefix("WinDisc"));
            assert!(
                number.is_some_and(|n| n.chars().all(|c| c.is_ascii_digit())),
                "{name}"
            );
        }
    }
}
