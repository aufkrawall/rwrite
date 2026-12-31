//! The window. Its messages are translated and queued, so that all other code is ordinary safe
//! Rust that takes them from the queue.

#![expect(unsafe_code, reason = "window functions have no safe interface")]

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

use egui::{Color32, Modifiers, PointerButton};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMSBT_MAINWINDOW, DWMSBT_NONE,
                DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAK, DWMWA_COLOR_DEFAULT,
                DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
                DWMWINDOWATTRIBUTE, DwmEnableBlurBehindWindow, DwmSetWindowAttribute,
            },
            Gdi::{
                BeginPaint, ClientToScreen, CreateRectRgn, DC_BRUSH, DeleteObject, EndPaint,
                FillRect, GetMonitorInfoW, GetStockObject, HBRUSH, HDC, HMONITOR,
                MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint,
                MonitorFromRect, MonitorFromWindow, PAINTSTRUCT, ScreenToClient, SetDCBrushColor,
                UpdateWindow,
            },
        },
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Input::{
                Ime::{
                    CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, GCS_COMPSTR,
                    GCS_CURSORPOS, GCS_RESULTSTR, HIMC, IACE_DEFAULT, IME_COMPOSITION_STRING,
                    ImmAssociateContextEx, ImmGetCompositionStringW, ImmGetContext,
                    ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow,
                },
                KeyboardAndMouse::{
                    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT,
                    TRACKMOUSEEVENT, TrackMouseEvent, VIRTUAL_KEY, VK_CONTROL, VK_F4, VK_F10,
                    VK_LBUTTON, VK_LCONTROL, VK_MENU, VK_RMENU, VK_SHIFT,
                },
            },
            Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PCWSTR, w},
};

use crate::platform::{Placement, WindowKind, WindowOptions};

pub const CLASS: PCWSTR = w!("rWriteWindow");
/// Marks a message with files from another start of the program.
pub const OPEN_FILES: usize = 0x7257_0001;
const WAKE: u32 = WM_APP + 1;

/// What happened. Positions and sizes are in pixels.
#[derive(Debug)]
pub enum Message {
    PointerMoved(i32, i32),
    PointerButton {
        x: i32,
        y: i32,
        button: PointerButton,
        pressed: bool,
        modifiers: Modifiers,
    },
    PointerGone,
    /// In notches, to the right and up.
    Wheel(f32, f32, Modifiers),
    Key {
        code: u16,
        pressed: bool,
        repeat: bool,
        modifiers: Modifiers,
    },
    Text(String),
    Composition(String, usize),
    Composed(String),
    MenuKey,
    Resized,
    Moved,
    DpiChanged,
    Focus(bool),
    Minimized(bool),
    SettingsChanged,
    Files(Vec<PathBuf>),
    Passed(String),
    Close,
    SessionEnding,
}

/// Where the own title bar has its parts, in pixels.
#[derive(Clone, Copy, Default)]
pub struct Areas {
    pub height: i32,
    pub minimize: RECT,
    pub maximize: RECT,
    pub close: RECT,
    pub content: [RECT; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    System,
    Own,
    FullScreen,
}

thread_local! {
    static WINDOW: Cell<Option<Window>> = const { Cell::new(None) };
    static QUEUE: RefCell<Vec<Message>> = const { RefCell::new(Vec::new()) };
    static FRAME: Cell<Frame> = const { Cell::new(Frame::System) };
    static AREAS: Cell<Option<Areas>> = const { Cell::new(None) };
    static CURSOR: Cell<HCURSOR> = const { Cell::new(HCURSOR(std::ptr::null_mut())) };
    /// Alt was used together with something else, so releasing it does not open the menu.
    static ALT_USED: Cell<bool> = const { Cell::new(false) };
    static HIGH_SURROGATE: Cell<u16> = const { Cell::new(0) };
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    static BACKGROUND: Cell<COLORREF> = const { Cell::new(COLORREF(0)) };
}

fn queue(message: Message) {
    QUEUE.with_borrow_mut(|queue| queue.push(message));
}

pub fn take_messages() -> Vec<Message> {
    QUEUE.with_borrow_mut(std::mem::take)
}

/// The color of new parts of the window until they are painted.
pub fn set_background(color: Color32) {
    BACKGROUND.set(color_ref(color));
}

fn color_ref(color: Color32) -> COLORREF {
    COLORREF(u32::from(color.r()) | u32::from(color.g()) << 8 | u32::from(color.b()) << 16)
}

/// The window of this process, once it exists.
pub fn current() -> Option<Window> {
    WINDOW.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(pub HWND);

/// Wakes the window up from another thread.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(self) {
        let window = HWND(self.0 as *mut _);
        // SAFETY: sending to a window that is gone only gives an error.
        let _ = unsafe { PostMessageW(Some(window), WAKE, WPARAM(0), LPARAM(0)) };
    }
}

impl Window {
    /// The window is hidden at first.
    pub fn new(options: &WindowOptions) -> windows::core::Result<Self> {
        let &WindowOptions {
            placement,
            own_title_bar,
            on_top,
            kind,
            ..
        } = options;
        // Other starts of the program look for the window of the editor.
        let (name, size) = match kind {
            WindowKind::Editor => (CLASS, (960, 700)),
            WindowKind::Setup => (w!("rWriteSetup"), (560, 470)),
        };
        if own_title_bar {
            FRAME.set(Frame::Own);
        }
        // SAFETY: the structures and strings live until the calls return, and `procedure` has the
        // right signature.
        let window = unsafe {
            let instance = GetModuleHandleW(None)?.into();
            // The icon is the resource with number 1.
            let icon = LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)));
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                // Without CS_HREDRAW and CS_VREDRAW, the old picture stays during a resize until
                // `WM_SIZE` paints the new one, and only the new parts are erased.
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hIcon: icon.unwrap_or_default(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: HBRUSH::default(),
                lpszClassName: name,
                ..WNDCLASSEXW::default()
            };
            RegisterClassExW(&class);
            CreateWindowExW(
                if on_top {
                    WS_EX_TOPMOST
                } else {
                    WINDOW_EX_STYLE::default()
                },
                name,
                w!("rWrite"),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                Some(instance),
                None,
            )?
        };
        // SAFETY: the window was made above.
        unsafe { DragAcceptFiles(window, true) };
        let window = Self(window);
        WINDOW.set(Some(window));
        window.place(placement, size);
        Ok(window)
    }

    /// Moves the hidden window to where it was, or to a good place on its monitor.
    fn place(self, placement: Option<Placement>, size: (i32, i32)) {
        let rect = |p: &Placement| RECT {
            left: p.x,
            top: p.y,
            right: p.x + p.width,
            bottom: p.y + p.height,
        };
        // SAFETY: no preconditions; the rectangle lives until the call returns.
        let is_visible = |p: &Placement| unsafe {
            !MonitorFromRect(&rect(p), MONITOR_DEFAULTTONULL).is_invalid()
        };
        let (x, y, width, height) = match placement.filter(is_visible) {
            Some(p) => (p.x, p.y, p.width, p.height),
            None => {
                let area = self.monitor().rcWork;
                let scale = self.dpi() as i32;
                let width = (size.0 * scale / 96).min((area.right - area.left) * 9 / 10);
                let height = (size.1 * scale / 96).min((area.bottom - area.top) * 9 / 10);
                let x = area.left + (area.right - area.left - width) / 2;
                let y = area.top + (area.bottom - area.top - height) / 2;
                (x, y, width, height)
            }
        };
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        self.set_position(None, x, y, width, height, flags);
    }

    fn set_position(
        self,
        after: Option<HWND>,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: SET_WINDOW_POS_FLAGS,
    ) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { SetWindowPos(self.0, after, x, y, width, height, flags) };
    }

    fn monitor(self) -> MONITORINFO {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..MONITORINFO::default()
        };
        // SAFETY: `cbSize` tells the size of `info`.
        unsafe {
            let monitor = MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST);
            let _ = GetMonitorInfoW(monitor, &mut info);
        }
        info
    }

    /// The monitors that show the content: at a border between monitors, more than one.
    pub fn monitors(self) -> Vec<HMONITOR> {
        let (width, height) = self.client_size();
        let mut start = POINT::default();
        // SAFETY: `start` lives until the call returns.
        let _ = unsafe { ClientToScreen(self.0, &mut start) };
        let (right, bottom) = (width.max(1) as i32 - 1, height.max(1) as i32 - 1);
        let mut found = Vec::new();
        for (x, y) in [(0, 0), (right, 0), (0, bottom), (right, bottom)] {
            let corner = POINT {
                x: start.x + x,
                y: start.y + y,
            };
            // SAFETY: no preconditions.
            let monitor = unsafe { MonitorFromPoint(corner, MONITOR_DEFAULTTONEAREST) };
            if !found.contains(&monitor) {
                found.push(monitor);
            }
        }
        found
    }

    pub fn waker(self) -> Waker {
        Waker(self.0.0 as isize)
    }

    pub fn dpi(self) -> u32 {
        // SAFETY: no preconditions; 0 for a window that does not exist.
        unsafe { GetDpiForWindow(self.0) }.max(48)
    }

    pub fn client_size(self) -> (u32, u32) {
        let mut rect = RECT::default();
        // SAFETY: `rect` lives until the call returns.
        let _ = unsafe { GetClientRect(self.0, &mut rect) };
        (rect.right.max(0) as u32, rect.bottom.max(0) as u32)
    }

    pub fn is_maximized(self) -> bool {
        // SAFETY: no preconditions.
        unsafe { IsZoomed(self.0) }.as_bool()
    }

    pub fn is_minimized(self) -> bool {
        // SAFETY: no preconditions.
        unsafe { IsIconic(self.0) }.as_bool()
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: no preconditions.
        unsafe { IsWindowVisible(self.0) }.as_bool()
    }

    pub fn is_foreground(self) -> bool {
        // SAFETY: no preconditions.
        unsafe { GetForegroundWindow() == self.0 }
    }

    /// The normal place, also while the window is maximized or minimized.
    pub fn placement(self) -> Option<Placement> {
        if FRAME.get() == Frame::FullScreen {
            return None;
        }
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..WINDOWPLACEMENT::default()
        };
        // SAFETY: `length` tells the size of the structure.
        unsafe { GetWindowPlacement(self.0, &mut placement) }.ok()?;
        let maximized = self.is_maximized()
            || (self.is_minimized() && placement.flags.contains(WPF_RESTORETOMAXIMIZED));
        // These positions do not count a taskbar at the left or at the top.
        let monitor = self.monitor();
        let rect = placement.rcNormalPosition;
        Some(Placement {
            x: rect.left + monitor.rcWork.left - monitor.rcMonitor.left,
            y: rect.top + monitor.rcWork.top - monitor.rcMonitor.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            maximized,
        })
    }

    pub fn set_title(self, title: &str) {
        // SAFETY: the string lives until the call returns.
        let _ = unsafe { SetWindowTextW(self.0, &super::wide(title)) };
    }

    fn set_attribute<T>(self, attribute: DWMWINDOWATTRIBUTE, value: T) {
        // SAFETY: only used below, with the types that the documentation names. Windows versions
        // that do not know an attribute return an error.
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.0,
                attribute,
                (&raw const value).cast(),
                size_of::<T>() as u32,
            )
        };
    }

    pub fn set_colors(self, dark: bool, text: Color32, border: Color32) {
        self.set_attribute(DWMWA_USE_IMMERSIVE_DARK_MODE, BOOL::from(dark));
        self.set_attribute(DWMWA_TEXT_COLOR, color_ref(text));
        // Fully transparent stands for the usual color.
        if border.a() != 0 {
            self.set_attribute(DWMWA_BORDER_COLOR, color_ref(border));
        }
    }

    /// Lets Windows draw Mica behind the title bar and behind everything that is not opaque, or
    /// gives the title bar a color.
    pub fn set_mica(self, mica: bool, title_bar: Color32) {
        thread_local!(static MICA: Cell<bool> = const { Cell::new(false) });
        let color = if mica {
            COLORREF(DWMWA_COLOR_DEFAULT)
        } else {
            color_ref(title_bar)
        };
        self.set_attribute(DWMWA_CAPTION_COLOR, color);
        if MICA.replace(mica) == mica {
            return;
        }
        let kind = if mica { DWMSBT_MAINWINDOW } else { DWMSBT_NONE };
        self.set_attribute(DWMWA_SYSTEMBACKDROP_TYPE, kind);
        // Without this, Windows ignores the opacity of the pixels. The region is empty, because
        // nothing should be blurred. Extending the frame into the window would do the same, but
        // then the buttons of Windows appear behind those of the own title bar.
        // SAFETY: the region outlives the call, which copies it, and is deleted once.
        let result = unsafe {
            let region = CreateRectRgn(0, 0, -1, -1);
            let result = DwmEnableBlurBehindWindow(
                self.0,
                &DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                    fEnable: mica.into(),
                    hRgnBlur: region,
                    ..DWM_BLURBEHIND::default()
                },
            );
            let _ = DeleteObject(region.into());
            result
        };
        crate::trace(format_args!("mica: {mica}, {result:?}"));
    }

    /// Shows the window, which was painted before, in front of all others.
    pub fn show(self, maximized: bool) {
        // Hidden from the screen until its content is there, which avoids a white flash.
        self.set_attribute(DWMWA_CLOAK, BOOL::from(true));
        // SAFETY: the window belongs to this thread.
        unsafe {
            // Windows applies the wish of the caller, such as "minimized" of a shortcut, to the
            // first call, unless it asks for something special.
            let _ = ShowWindow(
                self.0,
                if maximized {
                    SW_SHOWMAXIMIZED
                } else {
                    SW_SHOWNORMAL
                },
            );
        }
        self.uncover();
        self.come_to_front();
    }

    /// Ends the hiding once the window has its picture. A new window is white until then.
    fn uncover(self) {
        // SAFETY: the window belongs to this thread. The call sends `WM_PAINT` at once.
        let _ = unsafe { UpdateWindow(self.0) };
        self.set_attribute(DWMWA_CLOAK, BOOL::from(false));
    }

    /// Restores the window if it is minimized or hidden, and makes it the active one. The shell must
    /// not be borrowed, so that it can paint in between.
    pub fn come_to_front(self) {
        // SAFETY: the window belongs to this thread.
        unsafe {
            if self.is_minimized() {
                let _ = ShowWindow(self.0, SW_RESTORE);
            } else if !self.is_visible() {
                self.set_attribute(DWMWA_CLOAK, BOOL::from(true));
                let _ = ShowWindow(self.0, SW_SHOW);
                super::shell::frame_now();
                self.uncover();
            }
            if SetForegroundWindow(self.0).as_bool() && self.is_foreground() {
                return;
            }
        }
        // Windows did not allow it, because the user has done something else in the meantime.
        // At least, the window must not stay behind the others.
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
        if !self.is_on_top() {
            self.set_position(Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            self.set_position(Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        }
        // SAFETY: as above.
        let _ = unsafe { SetForegroundWindow(self.0) };
    }

    pub fn minimize(self) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { ShowWindow(self.0, SW_MINIMIZE) };
    }

    pub fn hide(self) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { ShowWindow(self.0, SW_HIDE) };
    }

    /// Lets Windows move the window as if the mouse had grabbed the title bar. Returns when the
    /// button is released.
    pub fn drag(self) {
        if !is_down(VK_LBUTTON) {
            return; // it was only a click
        }
        let mut pointer = POINT::default();
        // SAFETY: `pointer` lives until the calls return.
        let _ = unsafe { GetCursorPos(&mut pointer) };
        let position = LPARAM((pointer.y as isize) << 16 | (pointer.x as isize & 0xFFFF));
        let (x, y) = to_client(self.0, position);
        // Windows keeps the release of the button to itself.
        pointer_button(x, y, PointerButton::Primary, false);
        // SAFETY: the window belongs to this thread, and the shell is not borrowed.
        unsafe {
            let _ = ReleaseCapture();
            SendMessageW(
                self.0,
                WM_NCLBUTTONDOWN,
                Some(WPARAM(HTCAPTION as usize)),
                Some(position),
            );
        }
    }

    pub fn toggle_maximized(self) {
        let command = if self.is_maximized() {
            SW_RESTORE
        } else {
            SW_MAXIMIZE
        };
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { ShowWindow(self.0, command) };
    }

    fn is_on_top(self) -> bool {
        // SAFETY: the window belongs to this thread.
        let style = unsafe { GetWindowLongPtrW(self.0, GWL_EXSTYLE) };
        style as u32 & WS_EX_TOPMOST.0 != 0
    }

    pub fn set_on_top(self, on_top: bool) {
        let after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        self.set_position(Some(after), 0, 0, 0, 0, flags);
    }

    pub fn set_own_title_bar(self, own: bool) {
        if FRAME.get() != Frame::FullScreen {
            FRAME.set(if own { Frame::Own } else { Frame::System });
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        self.set_position(None, 0, 0, 0, 0, flags);
    }

    /// `back` is where the window goes when it leaves the full screen.
    pub fn set_full_screen(self, full: bool, own_title_bar: bool, back: Option<Placement>) {
        let style = if full {
            WS_POPUP | WS_VISIBLE
        } else {
            WS_OVERLAPPEDWINDOW | WS_VISIBLE
        };
        FRAME.set(match (full, own_title_bar) {
            (true, _) => Frame::FullScreen,
            (false, true) => Frame::Own,
            (false, false) => Frame::System,
        });
        // SAFETY: the window belongs to this thread and keeps its procedure.
        unsafe { SetWindowLongPtrW(self.0, GWL_STYLE, style.0 as isize) };
        let flags = SWP_NOZORDER | SWP_FRAMECHANGED;
        if full {
            let area = self.monitor().rcMonitor;
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            self.set_position(None, area.left, area.top, width, height, flags);
        } else if let Some(back) = back {
            self.set_position(None, back.x, back.y, back.width, back.height, flags);
            if back.maximized {
                // SAFETY: the window belongs to this thread.
                let _ = unsafe { ShowWindow(self.0, SW_MAXIMIZE) };
            }
        }
    }

    pub fn set_areas(self, areas: Option<Areas>) {
        AREAS.set(areas);
    }

    pub fn set_cursor(self, icon: egui::CursorIcon) {
        use egui::CursorIcon;
        let name = match icon {
            CursorIcon::None => {
                CURSOR.set(HCURSOR::default());
                return;
            }
            CursorIcon::Text => IDC_IBEAM,
            CursorIcon::PointingHand => IDC_HAND,
            CursorIcon::Crosshair => IDC_CROSS,
            CursorIcon::Wait => IDC_WAIT,
            CursorIcon::Progress => IDC_APPSTARTING,
            CursorIcon::NotAllowed | CursorIcon::NoDrop => IDC_NO,
            CursorIcon::Move | CursorIcon::AllScroll => IDC_SIZEALL,
            CursorIcon::ResizeHorizontal | CursorIcon::ResizeColumn => IDC_SIZEWE,
            CursorIcon::ResizeVertical | CursorIcon::ResizeRow => IDC_SIZENS,
            _ => IDC_ARROW,
        };
        // SAFETY: the name is one of the cursors of Windows, which are shared and never freed.
        let cursor = unsafe { LoadCursorW(None, name) }.unwrap_or_default();
        if CURSOR.replace(cursor) != cursor {
            // SAFETY: as above.
            unsafe { SetCursor(Some(cursor)) };
        }
    }

    /// Where the list of candidates opens, or `None` where nothing can be typed.
    pub fn set_text_input(self, cursor: Option<RECT>) {
        thread_local!(static ENABLED: Cell<bool> = const { Cell::new(true) });
        // SAFETY: the window belongs to this thread, and the context is given back.
        unsafe {
            if ENABLED.replace(cursor.is_some()) != cursor.is_some() {
                let flags = if cursor.is_some() { IACE_DEFAULT } else { 0 };
                let _ = ImmAssociateContextEx(self.0, HIMC::default(), flags);
            }
            let Some(cursor) = cursor else { return };
            let context = ImmGetContext(self.0);
            if context.is_invalid() {
                return;
            }
            let position = POINT {
                x: cursor.left,
                y: cursor.top,
            };
            let composition = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: position,
                rcArea: cursor,
            };
            let _ = ImmSetCompositionWindow(context, &composition);
            let candidates = CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_EXCLUDE,
                ptCurrentPos: position,
                rcArea: cursor,
            };
            let _ = ImmSetCandidateWindow(context, &candidates);
            let _ = ImmReleaseContext(self.0, context);
        }
    }

    pub fn close(self) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Handles all waiting messages. Returns `false` when the program should end.
pub fn pump() -> bool {
    let mut message = MSG::default();
    // SAFETY: `message` lives until the calls return.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

/// Sleeps until there is a message or the time is over.
pub fn wait(time: Option<std::time::Duration>) {
    const INFINITE: u32 = u32::MAX;
    // Rounded up, so that a short rest does not become a busy loop.
    let milliseconds = time.map_or(INFINITE, |time| {
        u32::try_from(time.as_micros().div_ceil(1000)).unwrap_or(INFINITE)
    });
    // SAFETY: there are no handles.
    unsafe { MsgWaitForMultipleObjectsEx(None, milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: no preconditions.
    unsafe { GetKeyState(i32::from(key.0)) < 0 }
}

fn modifiers() -> Modifiers {
    // AltGr arrives as Ctrl and Alt together, but it only types characters.
    let alt_gr = is_down(VK_RMENU) && is_down(VK_LCONTROL);
    let ctrl = is_down(VK_CONTROL) && !alt_gr;
    Modifiers {
        alt: is_down(VK_MENU) && !alt_gr,
        ctrl,
        shift: is_down(VK_SHIFT),
        mac_cmd: false,
        command: ctrl,
    }
}

fn low(value: isize) -> i32 {
    i32::from(value as i16)
}

fn high(value: isize) -> i32 {
    i32::from((value >> 16) as i16)
}

fn default(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: passes on the parameters that Windows gave to `procedure`.
    unsafe { DefWindowProcW(window, message, w, l) }
}

fn to_client(window: HWND, l: LPARAM) -> (i32, i32) {
    let mut point = POINT {
        x: low(l.0),
        y: high(l.0),
    };
    // SAFETY: `point` lives until the call returns.
    let _ = unsafe { ScreenToClient(window, &mut point) };
    (point.x, point.y)
}

fn contains(rect: &RECT, x: i32, y: i32) -> bool {
    (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y)
}

/// The invisible border at which the window can be resized.
fn frame_size(window: HWND) -> i32 {
    // SAFETY: no preconditions.
    unsafe {
        let dpi = GetDpiForWindow(window);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// What is at a position of the own title bar.
fn hit_test(window: Window, x: i32, y: i32) -> u32 {
    let Some(areas) = AREAS.get() else {
        return HTCLIENT;
    };
    if !window.is_maximized() && (0..frame_size(window.0) / 2 + 1).contains(&y) {
        return HTTOP;
    }
    for (rect, result) in [
        (&areas.minimize, HTMINBUTTON),
        (&areas.maximize, HTMAXBUTTON), // Windows shows the layouts for snapping here
        (&areas.close, HTCLOSE),
        (&areas.content[0], HTCLIENT),
        (&areas.content[1], HTCLIENT),
    ] {
        if contains(rect, x, y) {
            return result;
        }
    }
    if y < areas.height {
        HTCAPTION
    } else {
        HTCLIENT
    }
}

fn track_leaving(window: HWND, title_bar: bool) {
    if TRACKING.replace(true) {
        return;
    }
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: if title_bar {
            TME_LEAVE | TME_NONCLIENT
        } else {
            TME_LEAVE
        },
        hwndTrack: window,
        dwHoverTime: 0,
    };
    // SAFETY: `cbSize` tells the size of the structure.
    let _ = unsafe { TrackMouseEvent(&mut track) };
}

fn pointer_button(x: i32, y: i32, button: PointerButton, pressed: bool) {
    if is_down(VK_MENU) {
        ALT_USED.set(true);
    }
    queue(Message::PointerButton {
        x,
        y,
        button,
        pressed,
        modifiers: modifiers(),
    });
}

/// A part of the text that an input method is composing.
fn composition(window: HWND, part: IME_COMPOSITION_STRING) -> Option<String> {
    // SAFETY: the first call returns the size in bytes, and the buffer has this size. The context
    // is given back.
    unsafe {
        let context = ImmGetContext(window);
        if context.is_invalid() {
            return None;
        }
        let size = ImmGetCompositionStringW(context, part, None, 0).max(0) as u32;
        let mut text = vec![0u16; size as usize / 2];
        ImmGetCompositionStringW(context, part, Some(text.as_mut_ptr().cast()), size);
        let _ = ImmReleaseContext(window, context);
        Some(String::from_utf16_lossy(&text))
    }
}

fn composition_cursor(window: HWND) -> usize {
    // SAFETY: this part is a number that the call returns. The context is given back.
    unsafe {
        let context = ImmGetContext(window);
        let cursor = ImmGetCompositionStringW(context, GCS_CURSORPOS, None, 0);
        let _ = ImmReleaseContext(window, context);
        cursor.max(0) as usize
    }
}

fn dropped_files(drop: HDROP) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    // SAFETY: the handle comes with `WM_DROPFILES` and is freed once. Without a buffer, the call
    // returns the length.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        let files = (0..count)
            .map(|index| {
                let length = DragQueryFileW(drop, index, None) as usize;
                let mut name = vec![0u16; length + 1];
                DragQueryFileW(drop, index, Some(&mut name));
                PathBuf::from(std::ffi::OsString::from_wide(&name[..length]))
            })
            .collect();
        DragFinish(drop);
        files
    }
}

extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    const DONE: LRESULT = LRESULT(0);
    let this = Window(window);
    match message {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            // SAFETY: called for `WM_PAINT`, and ended below.
            let context = unsafe { BeginPaint(window, &mut paint) };
            super::shell::repaint(context);
            // SAFETY: as above.
            let _ = unsafe { EndPaint(window, &paint) };
            DONE
        }
        // Comes before `WM_SIZE`. Without it, new parts of the window are black or white at first.
        WM_ERASEBKGND => {
            let mut area = RECT::default();
            // SAFETY: with this message, `w` is the device context to draw to. `area` outlives
            // the calls, and the brush belongs to Windows.
            unsafe {
                let context = HDC(w.0 as *mut _);
                let _ = GetClientRect(window, &mut area);
                SetDCBrushColor(context, BACKGROUND.get());
                FillRect(context, &area, HBRUSH(GetStockObject(DC_BRUSH).0));
            }
            LRESULT(1)
        }
        WM_SIZE => {
            let minimized = w.0 as u32 == SIZE_MINIMIZED;
            queue(Message::Minimized(minimized));
            if !minimized {
                queue(Message::Resized);
                // While the user drags the border, Windows does not return to our loop.
                super::shell::frame_now();
            }
            DONE
        }
        WM_EXITSIZEMOVE => {
            queue(Message::Moved);
            DONE
        }
        // Also without the mouse, for example with Win+Shift+Arrow.
        WM_MOVE => {
            let is_new = QUEUE.with_borrow(|queue| !matches!(queue.last(), Some(Message::Moved)));
            if is_new {
                queue(Message::Moved);
            }
            DONE
        }
        WM_DPICHANGED => {
            queue(Message::DpiChanged);
            // SAFETY: with this message, `l` is the address of the new rectangle.
            let rect = unsafe { *(l.0 as *const RECT) };
            this.set_position(
                None,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            DONE
        }
        WM_GETMINMAXINFO => {
            let scale = |value: i32| value * this.dpi() as i32 / 96;
            // SAFETY: with this message, `l` is the address of the structure to fill in.
            unsafe {
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: scale(380),
                    y: scale(240),
                };
            }
            DONE
        }
        WM_NCCALCSIZE if w.0 != 0 && FRAME.get() != Frame::System => {
            if FRAME.get() == Frame::FullScreen {
                return DONE;
            }
            let rects = l.0 as *mut NCCALCSIZE_PARAMS;
            // SAFETY: with this message and a `w` other than 0, `l` is the address of the
            // structure to change.
            let top = unsafe { (*rects).rgrc[0].top };
            let result = default(window, message, w, l);
            // The frame at the other sides stays, which keeps resizing and the shadow. A maximized
            // window reaches beyond the screen by the size of the frame.
            let inset = if this.is_maximized() {
                frame_size(window)
            } else {
                0
            };
            // SAFETY: as above.
            unsafe { (*rects).rgrc[0].top = top + inset };
            result
        }
        WM_NCHITTEST if FRAME.get() == Frame::Own => {
            let result = default(window, message, w, l);
            if result.0 != HTCLIENT as isize {
                return result;
            }
            let (x, y) = to_client(window, l);
            LRESULT(hit_test(this, x, y) as isize)
        }
        WM_NCMOUSEMOVE if FRAME.get() == Frame::Own => {
            track_leaving(window, true);
            let (x, y) = to_client(window, l);
            queue(Message::PointerMoved(x, y));
            default(window, message, w, l)
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONUP | WM_NCLBUTTONDBLCLK
            if FRAME.get() == Frame::Own
                && [HTMINBUTTON, HTMAXBUTTON, HTCLOSE].contains(&(w.0 as u32)) =>
        {
            let (x, y) = to_client(window, l);
            pointer_button(x, y, PointerButton::Primary, message != WM_NCLBUTTONUP);
            DONE
        }
        // Windows has no use for this button in a title bar, but the tabs have one.
        WM_NCMBUTTONDOWN | WM_NCMBUTTONUP | WM_NCMBUTTONDBLCLK
            if FRAME.get() == Frame::Own && w.0 as u32 == HTCAPTION =>
        {
            let (x, y) = to_client(window, l);
            pointer_button(x, y, PointerButton::Middle, message != WM_NCMBUTTONUP);
            DONE
        }
        WM_NCACTIVATE if FRAME.get() != Frame::System => {
            // -1 keeps Windows from drawing the old frame.
            default(window, message, w, LPARAM(-1))
        }
        WM_MOUSEMOVE => {
            track_leaving(window, false);
            queue(Message::PointerMoved(low(l.0), high(l.0)));
            DONE
        }
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
            TRACKING.set(false);
            queue(Message::PointerGone);
            DONE
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN
        | WM_MBUTTONDBLCLK | WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => {
            // SAFETY: the window belongs to this thread.
            unsafe { SetCapture(window) };
            pointer_button(low(l.0), high(l.0), button(message, w), true);
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {
            // SAFETY: no preconditions.
            let _ = unsafe { ReleaseCapture() };
            pointer_button(low(l.0), high(l.0), button(message, w), false);
            DONE
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            if is_down(VK_MENU) {
                ALT_USED.set(true);
            }
            let notches = high(w.0 as isize) as f32 / WHEEL_DELTA as f32;
            queue(if message == WM_MOUSEWHEEL {
                Message::Wheel(0.0, notches, modifiers())
            } else {
                Message::Wheel(-notches, 0.0, modifiers())
            });
            DONE
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let code = w.0 as u16;
            let pressed = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
            if pressed {
                ALT_USED.set(code != VK_MENU.0 && code != VK_F10.0);
            }
            queue(Message::Key {
                code,
                pressed,
                repeat: pressed && l.0 & (1 << 30) != 0,
                modifiers: modifiers(),
            });
            // Windows turns these into closing and into the menu key.
            let is_system = matches!(message, WM_SYSKEYDOWN | WM_SYSKEYUP);
            if is_system && [VK_F4, VK_MENU].contains(&VIRTUAL_KEY(code)) || code == VK_F10.0 {
                return default(window, message, w, l);
            }
            DONE
        }
        WM_SYSCOMMAND if w.0 as u32 & 0xFFF0 == SC_KEYMENU && l.0 != isize::from(b' ') => {
            if !ALT_USED.get() {
                queue(Message::MenuKey);
            }
            DONE
        }
        WM_SYSCHAR if w.0 != usize::from(b' ') => DONE, // otherwise, it beeps
        WM_CHAR => {
            let unit = w.0 as u16;
            let units: &[u16] = match unit {
                0xD800..0xDC00 => {
                    HIGH_SURROGATE.set(unit);
                    return DONE;
                }
                0xDC00..0xE000 => &[HIGH_SURROGATE.get(), unit],
                _ => &[unit],
            };
            let text = String::from_utf16_lossy(units);
            // Control characters are handled as keys.
            if !text.chars().any(char::is_control) {
                queue(Message::Text(text));
            }
            DONE
        }
        WM_IME_STARTCOMPOSITION => DONE, // the program draws the text itself
        WM_IME_COMPOSITION => {
            if l.0 as u32 & GCS_RESULTSTR.0 != 0
                && let Some(text) = composition(window, GCS_RESULTSTR)
            {
                queue(Message::Composed(text));
            }
            if l.0 as u32 & GCS_COMPSTR.0 != 0
                && let Some(text) = composition(window, GCS_COMPSTR)
            {
                queue(Message::Composition(text, composition_cursor(window)));
            }
            DONE
        }
        WM_IME_ENDCOMPOSITION => {
            queue(Message::Composition(String::new(), 0));
            DONE
        }
        WM_SETCURSOR if low(l.0) as u32 == HTCLIENT => {
            // SAFETY: a shared cursor of Windows, or none.
            unsafe { SetCursor(Some(CURSOR.get())) };
            LRESULT(1)
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            queue(Message::Focus(message == WM_SETFOCUS));
            DONE
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED | WM_DISPLAYCHANGE => {
            queue(Message::SettingsChanged);
            default(window, message, w, l)
        }
        WM_DROPFILES => {
            queue(Message::Files(dropped_files(HDROP(w.0 as *mut _))));
            DONE
        }
        WM_COPYDATA => {
            // SAFETY: with this message, `l` is the address of the structure, whose data Windows
            // has copied into this process.
            let text = unsafe {
                let data = &*(l.0 as *const COPYDATASTRUCT);
                if data.dwData != OPEN_FILES || data.lpData.is_null() {
                    return DONE;
                }
                std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize)
            };
            queue(Message::Passed(String::from_utf8_lossy(text).into_owned()));
            LRESULT(1)
        }
        WM_CLOSE => {
            queue(Message::Close);
            DONE
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if w.0 != 0 {
                queue(Message::SessionEnding);
                // The process ends when this returns.
                super::shell::frame_now();
            }
            DONE
        }
        WM_DESTROY => {
            // SAFETY: no preconditions.
            unsafe { PostQuitMessage(0) };
            DONE
        }
        _ => default(window, message, w, l),
    }
}

fn button(message: u32, w: WPARAM) -> PointerButton {
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP => PointerButton::Primary,
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_RBUTTONUP => PointerButton::Secondary,
        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK | WM_MBUTTONUP => PointerButton::Middle,
        _ if high(w.0 as isize) == 1 => PointerButton::Extra1,
        _ => PointerButton::Extra2,
    }
}
