//! Brings the pictures of the renderer to the window.
//!
//! The first pictures go through GDI, which is ready at once. Windows may read the window while
//! a large picture is still being copied, which shows as tearing. So as soon as there is time, a
//! swap chain takes over. It belongs to WARP, the part of Windows that runs Direct3D on the
//! CPU, so no graphics driver is loaded.
//!
//! Where Windows has Mica, DirectComposition puts the swap chain above the window, because an
//! ordinary one is always opaque. That also holds while Mica is off: once a window had an ordinary
//! swap chain, its last picture stays behind everything that comes later.

#![expect(unsafe_code, reason = "GDI and Direct3D have no safe interface")]

use std::time::{Duration, Instant};

use egui::Color32;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HMODULE, HWND, RECT, WAIT_OBJECT_0},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_WARP,
            Direct3D11::{
                D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_SINGLETHREADED,
                D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
                ID3D11Texture2D,
            },
            DirectComposition::{IDCompositionDevice, IDCompositionTarget, IDCompositionVisual},
            Dwm::DwmFlush,
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED,
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                DXGI_MWA_NO_ALT_ENTER, DXGI_MWA_NO_WINDOW_CHANGES, DXGI_PRESENT,
                DXGI_PRESENT_PARAMETERS, DXGI_RGBA, DXGI_SCALING_NONE, DXGI_SCALING_STRETCH,
                DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter,
                IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, IDXGISwapChain2,
            },
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLACKNESS, DIB_RGB_COLORS, GetDC, HDC,
                PatBlt, ReleaseDC, SetDIBitsToDevice,
            },
        },
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Threading::WaitForSingleObject,
        },
    },
    core::{GUID, HRESULT, Interface, s, w},
};

/// A picture in memory, from top to bottom, without gaps between the rows.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub pixels: &'a [u32],
    pub width: u32,
    pub height: u32,
    /// What the window shows beside the picture while it is already larger.
    pub background: Color32,
}

/// The swap chain is made at the first change after this time, when the start is over.
const SETTLED: Duration = Duration::from_millis(400);

pub struct Presenter {
    window: HWND,
    /// The pixels have an opacity, and their colors are multiplied with it.
    has_opacity: bool,
    /// Below the swap chain is nothing that could shine through.
    is_clear_below: bool,
    started: Instant,
    chain: Option<SwapChain>,
    /// Direct3D does not work here.
    chain_failed: bool,
}

impl Presenter {
    pub fn new(window: HWND, has_opacity: bool) -> Self {
        Self {
            window,
            has_opacity,
            is_clear_below: false,
            started: Instant::now(),
            chain: None,
            chain_failed: false,
        }
    }

    /// Shows a picture that differs from the last one only within `changed`.
    pub fn show(&mut self, picture: Picture<'_>, changed: &[RECT]) {
        if changed.is_empty() {
            return;
        }
        if self.chain.is_none() && !self.chain_failed && SETTLED < self.started.elapsed() {
            match SwapChain::new(self.window, picture.width, picture.height, self.has_opacity) {
                Ok(chain) => self.chain = Some(chain),
                Err(error) => {
                    crate::trace(format_args!("no swap chain: {error}"));
                    self.chain_failed = true;
                }
            }
        }
        if let Some(chain) = &mut self.chain {
            let all = changed.iter().copied().reduce(union).unwrap_or_default();
            match chain.show(picture, all) {
                Ok(()) => {
                    if picture.background.is_opaque() {
                        // New parts of the window get this color, see `WM_ERASEBKGND`.
                        self.is_clear_below = false;
                    } else if !self.is_clear_below {
                        self.clear_below();
                        self.is_clear_below = true;
                    }
                    return;
                }
                Err(error) => {
                    crate::trace(format_args!("swap chain failed: {error}"));
                    // The next picture gets a new one.
                    self.chain = None;
                    return;
                }
            }
        }
        // Copy right after Windows has read the window, so that it does not see half a picture.
        if SETTLED < self.started.elapsed() {
            // SAFETY: no preconditions.
            let _ = unsafe { DwmFlush() };
        }
        self.is_clear_below = false;
        // SAFETY: the window belongs to this thread and exists as long as `self`.
        let context = unsafe { GetDC(Some(self.window)) };
        copy(context, picture, changed);
        // SAFETY: the context comes from the call above.
        unsafe { ReleaseDC(Some(self.window), context) };
    }

    /// What GDI has drawn is still below the swap chain and would shine through a translucent
    /// picture.
    fn clear_below(&self) {
        // The swap chain has to be visible first, or the window would be empty for a moment.
        // SAFETY: the window belongs to this thread, and the context is given back. The size may
        // be larger than the window.
        unsafe {
            let _ = DwmFlush();
            let context = GetDC(Some(self.window));
            let _ = PatBlt(
                context,
                0,
                0,
                i32::from(i16::MAX),
                i32::from(i16::MAX),
                BLACKNESS,
            );
            ReleaseDC(Some(self.window), context);
        }
    }

    /// Fills the window from `WM_PAINT`. A swap chain keeps its picture by itself.
    pub fn repaint(&self, context: HDC, picture: Picture<'_>) {
        if self.chain.is_none() {
            let all = RECT {
                left: 0,
                top: 0,
                right: picture.width as i32,
                bottom: picture.height as i32,
            };
            copy(context, picture, &[all]);
        }
    }

    /// Whether the last picture is lost, for example because the swap chain failed.
    pub fn needs_everything(&self) -> bool {
        self.chain
            .as_ref()
            .is_some_and(|chain| chain.missing.is_none())
    }

    /// Gives the memory back while the window is hidden.
    pub fn release(&mut self) {
        self.chain = None;
    }
}

fn copy(context: HDC, picture: Picture<'_>, areas: &[RECT]) {
    let (width, height) = (picture.width as i32, picture.height as i32);
    assert!(picture.pixels.len() >= picture.width as usize * picture.height as usize);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // from top to bottom
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    for area in areas {
        let left = area.left.clamp(0, width);
        let top = area.top.clamp(0, height);
        let right = area.right.clamp(left, width);
        let bottom = area.bottom.clamp(top, height);
        // SAFETY: the assertion above makes sure that the pixels are as many as `info` says, and
        // the source area lies within the picture.
        unsafe {
            SetDIBitsToDevice(
                context,
                left,
                top,
                (right - left) as u32,
                (bottom - top) as u32,
                left,
                height - bottom, // counted from the bottom, also here
                0,
                height as u32,
                picture.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            )
        };
    }
}

/// Shows a swap chain above the window, with its opacity.
struct Visual {
    device: IDCompositionDevice,
    target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

impl Visual {
    fn new(
        window: HWND,
        device: &IDXGIDevice,
        chain: &IDXGISwapChain1,
    ) -> windows::core::Result<Self> {
        type Create = unsafe extern "system" fn(
            *mut std::ffi::c_void,
            *const GUID,
            *mut Option<IDCompositionDevice>,
        ) -> HRESULT;
        // Loaded here and not with the program, which would start later.
        // SAFETY: `Create` is the documented signature of the function, whose library is never
        // unloaded. The device and the target for the result outlive the call.
        let composition = unsafe {
            let library = LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let function = GetProcAddress(library, s!("DCompositionCreateDevice"))
                .ok_or_else(windows::core::Error::from_thread)?;
            let create: Create = std::mem::transmute(function);
            let mut result = None;
            create(device.as_raw(), &IDCompositionDevice::IID, &mut result).ok()?;
            result.ok_or_else(windows::core::Error::empty)?
        };
        // SAFETY: methods of live objects. The window belongs to this thread.
        unsafe {
            let target = composition.CreateTargetForHwnd(window, true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(chain)?;
            target.SetRoot(&visual)?;
            composition.Commit()?;
            Ok(Self {
                device: composition,
                target,
                _visual: visual,
            })
        }
    }
}

impl Drop for Visual {
    fn drop(&mut self) {
        // The window can get another swap chain only when this one is gone from it.
        // SAFETY: methods of live objects.
        unsafe {
            let _ = self.target.SetRoot(None);
            let _ = self.device.Commit();
        }
    }
}

/// Two buffers that take turns. Nothing keeps WARP from writing to a buffer that Windows still
/// reads, so [`SwapChain::show`] first waits until Windows has shown the last picture.
struct SwapChain {
    // In the order in which they are released.
    /// Only if the pixels have an opacity.
    visual: Option<Visual>,
    shown: Shown,
    waiting: u32,
    late: bool,
    chain: IDXGISwapChain1,
    context: ID3D11DeviceContext,
    width: u32,
    height: u32,
    background: Option<Color32>,
    /// What changed with the last picture. The buffer for the next one does not have it yet.
    /// `None` if there was no picture of this size.
    missing: Option<RECT>,
}

/// Closes the handle that Windows signals once per shown picture.
struct Shown(HANDLE);

impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to `self` and is not used again.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

const BUFFERS: u32 = 2;
const FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
/// How long to wait for Windows. It takes one refresh, unless the display is asleep.
const MAX_WAIT_MS: u32 = 100;

impl SwapChain {
    fn new(
        window: HWND,
        width: u32,
        height: u32,
        has_opacity: bool,
    ) -> windows::core::Result<Self> {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        // SAFETY: optional parameters are left out, and the others outlive the call.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let (Some(device), Some(context)) = (device, context) else {
            return Err(windows::core::Error::empty());
        };
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: BUFFERS,
            Scaling: if has_opacity {
                DXGI_SCALING_STRETCH // the only one here; the picture still keeps its size
            } else {
                DXGI_SCALING_NONE // do not stretch the picture during a resize
            },
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: if has_opacity {
                DXGI_ALPHA_MODE_PREMULTIPLIED
            } else {
                DXGI_ALPHA_MODE_IGNORE
            },
            Flags: FLAGS.0 as u32,
            ..DXGI_SWAP_CHAIN_DESC1::default()
        };
        // SAFETY: methods of live objects. The window belongs to this thread.
        unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let adapter: IDXGIAdapter = dxgi.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let chain = if has_opacity {
                factory.CreateSwapChainForComposition(&device, &description, None)?
            } else {
                factory.CreateSwapChainForHwnd(&device, window, &description, None, None)?
            };
            factory.MakeWindowAssociation(
                window,
                DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES,
            )?;
            let newer: IDXGISwapChain2 = chain.cast()?;
            newer.SetMaximumFrameLatency(1)?;
            let shown = newer.GetFrameLatencyWaitableObject();
            if shown.is_invalid() {
                return Err(windows::core::Error::empty());
            }
            let shown = Shown(shown);
            let visual = if has_opacity {
                Some(Visual::new(window, &dxgi, &chain)?)
            } else {
                None
            };
            Ok(Self {
                visual,
                shown,
                waiting: 1, // at the start, Windows reports that it is ready
                late: false,
                chain,
                context,
                width,
                height,
                background: None,
                missing: None,
            })
        }
    }

    fn show(&mut self, picture: Picture<'_>, changed: RECT) -> windows::core::Result<()> {
        if (picture.width, picture.height) != (self.width, self.height) {
            self.resize(picture.width, picture.height)?;
        }
        let whole = RECT {
            left: 0,
            top: 0,
            right: self.width as i32,
            bottom: self.height as i32,
        };
        // The buffers take turns, so this one lacks the changes of the last picture, too.
        let (mut changed, outdated) = match self.missing {
            Some(last) => (changed, union(changed, last)),
            None => (whole, whole),
        };
        self.set_background(picture.background);
        self.wait();
        self.upload(picture, outdated)?;
        let parameters = DXGI_PRESENT_PARAMETERS {
            DirtyRectsCount: u32::from(self.missing.is_some()), // none means everything
            pDirtyRects: &mut changed,
            ..DXGI_PRESENT_PARAMETERS::default()
        };
        // Each picture stays for one refresh. The call does not wait for it.
        // SAFETY: a method of a live object; `changed` outlives the call.
        unsafe { self.chain.Present1(1, DXGI_PRESENT(0), &parameters) }.ok()?;
        self.waiting = self.waiting.saturating_add(1);
        self.missing = Some(changed);
        Ok(())
    }

    /// During a resize, Windows shows the larger window before there is a picture of that size.
    /// Without this, the rest is black. It counts from the next picture on.
    fn set_background(&mut self, color: Color32) {
        // Not possible with DirectComposition, where the window itself has this color.
        if self.background == Some(color) || self.visual.is_some() {
            return;
        }
        let [r, g, b, a] = color.to_array().map(|value| f32::from(value) / 255.0);
        // SAFETY: a method of a live object. It has read the color when it returns.
        if let Err(error) = unsafe { self.chain.SetBackgroundColor(&DXGI_RGBA { r, g, b, a }) } {
            crate::trace(format_args!("no background of the swap chain: {error}"));
        }
        self.background = Some(color);
    }

    /// Until the last picture is on the screen, which frees the other buffer.
    fn wait(&mut self) {
        while self.waiting != 0 {
            let time = if self.late { 0 } else { MAX_WAIT_MS };
            // SAFETY: the handle is open as long as `self` exists.
            if unsafe { WaitForSingleObject(self.shown.0, time) } != WAIT_OBJECT_0 {
                self.late = true; // do not wait again until Windows has caught up
                return;
            }
            self.waiting -= 1;
        }
        self.late = false;
    }

    fn resize(&mut self, width: u32, height: u32) -> windows::core::Result<()> {
        // SAFETY: methods of live objects. Nothing holds a buffer, see `upload`.
        unsafe {
            self.context.Flush();
            self.chain
                .ResizeBuffers(BUFFERS, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, FLAGS)?;
        }
        (self.width, self.height) = (width, height);
        self.missing = None;
        Ok(())
    }

    /// Copies `area` to the buffer that is shown next.
    fn upload(&self, picture: Picture<'_>, area: RECT) -> windows::core::Result<()> {
        let left = area.left.clamp(0, self.width as i32) as u32;
        let top = area.top.clamp(0, self.height as i32) as u32;
        let right = area.right.clamp(left as i32, self.width as i32) as u32;
        let bottom = area.bottom.clamp(top as i32, self.height as i32) as u32;
        if left == right || top == bottom {
            return Ok(());
        }
        let stride = picture.width as usize;
        let source =
            &picture.pixels[top as usize * stride + left as usize..bottom as usize * stride];
        let bounds = D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        };
        // SAFETY: `source` begins with the first pixel of `bounds` and reaches to the end of its
        // last row. The function has read it when it returns.
        unsafe {
            let buffer: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            self.context.UpdateSubresource(
                &buffer,
                0,
                Some(&bounds),
                source.as_ptr().cast(),
                picture.width * 4,
                0,
            );
        }
        Ok(())
    }
}

impl Drop for SwapChain {
    fn drop(&mut self) {
        // Direct3D releases objects only when it gets to it, but a window cannot have a new swap
        // chain before the old one is gone.
        // SAFETY: methods of a live object.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

fn union(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

#[cfg(test)]
mod tests {
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
        },
        core::w,
    };

    use super::*;

    /// A window of a class of Windows, which stays hidden.
    fn window() -> HWND {
        // SAFETY: no preconditions; the tests destroy it.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                64,
                64,
                None,
                None,
                None,
                None,
            )
        }
        .expect("a window")
    }

    /// Such as after it was minimized, when its memory was given back.
    #[test]
    fn a_window_gets_a_new_swap_chain_with_opacity() {
        let window = window();
        let pixels = vec![0x8040_4040; 96 * 96];
        let changed = RECT {
            left: 0,
            top: 0,
            right: 8,
            bottom: 8,
        };
        for _ in 0..3 {
            let mut chain = SwapChain::new(window, 64, 64, true).expect("a swap chain");
            for size in [64, 96] {
                let picture = Picture {
                    pixels: &pixels[..size as usize * size as usize],
                    width: size,
                    height: size,
                    background: Color32::TRANSPARENT,
                };
                chain.show(picture, changed).expect("shown");
            }
        }
        // SAFETY: the window from above, which nothing uses any more.
        unsafe { DestroyWindow(window) }.expect("destroyed");
    }

    #[test]
    fn a_window_that_grows_shows_the_background_and_not_black() {
        let window = window();
        let mut chain = SwapChain::new(window, 64, 64, false).expect("a swap chain");
        let pixels = vec![0; 128 * 128];
        for (size, background) in [
            (64, Color32::from_rgb(255, 0, 51)),
            (128, Color32::from_rgb(255, 0, 51)),
            (128, Color32::WHITE),
        ] {
            let picture = Picture {
                pixels: &pixels[..size as usize * size as usize],
                width: size,
                height: size,
                background,
            };
            let changed = RECT {
                left: 0,
                top: 0,
                right: 8,
                bottom: 8,
            };
            chain.show(picture, changed).expect("shown");
            // SAFETY: a method of a live object.
            let color = unsafe { chain.chain.GetBackgroundColor() }.expect("a color");
            let color = [color.r, color.g, color.b].map(|value| (value * 255.0).round() as u8);
            assert_eq!(color, background.to_array()[..3]);
        }
        drop(chain);
        // SAFETY: the window from above, which nothing uses any more.
        unsafe { DestroyWindow(window) }.expect("destroyed");
    }
}
