//! Software renderer for Windows 7: draws with the CPU renderer and presents
//! through a layered window (`UpdateLayeredWindow`), so no DX12/DirectComposition
//! or modern GPU driver is needed.

use super::soft_core::{render_fitted, render_image};
use crate::figure::{Figure, pack_scene};
use glam::Vec2;
use std::{fmt, mem::size_of, sync::Arc};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
        SelectObject,
    },
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WS_EX_LAYERED,
    },
};

pub type WindowTarget = Arc<Window>;

#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the renderer cannot draw the cat: {}", self.0)
    }
}

impl std::error::Error for Error {}

/// Divides the colors of premultiplied RGBA by how opaque they are.
pub fn unmultiply(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]).max(1);
        for channel in &mut pixel[..3] {
            *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
        }
    }
}

/// What became of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawn {
    Yes,
    /// Nothing can show now, as while the display is off.
    NotNow,
}

pub struct Renderer;

/// A window's canvas, with its pixels and layered-window bitmap.
pub struct Canvas {
    window: WindowTarget,
    size: u32,
    rgba: Vec<u8>,
    dib: Option<Dib>,
}
struct Dib {
    size: u32,
    mem_dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: handles were created by this struct and are released once.
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.mem_dc, self.old);
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
        }
    }
}

impl Renderer {
    /// `target` is unused by the software renderer.
    pub fn new(_target: Option<()>) -> Result<(Self, Option<()>), Error> {
        Ok((Renderer, None))
    }

    pub fn surface(&self, window: WindowTarget) -> Result<WindowTarget, Error> {
        Ok(window)
    }

    pub fn canvas(&mut self, window: WindowTarget, size: u32) -> Result<Canvas, Error> {
        Ok(Canvas { window, size, rgba: vec![0; size as usize * size as usize * 4], dib: None })
    }

    /// Draws `figure` with its origin at `origin`, in pixels, at `unit` pixels
    /// a unit. `before_present` runs once the frame is ready to show.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        figure: &Figure,
        origin: Vec2,
        unit: f32,
        before_present: impl FnOnce(),
    ) -> Drawn {
        let size = canvas.size;
        let expected = size as usize * size as usize * 4;
        if canvas.rgba.len() != expected {
            canvas.rgba.resize(expected, 0);
        }
        let scene = pack_scene(figure, origin, unit, size as f32, size as f32);
        super::soft_core::render_into(&scene, size, &mut canvas.rgba);
        before_present();
        canvas.present();
        Drawn::Yes
    }

    pub fn resize(&self, canvas: &mut Canvas, size: u32) {
        if canvas.size != size {
            canvas.size = size;
        }
    }

    /// Draws a figure in the middle of a square image, as large as makes the
    /// longer of its sides `fill` pixels.
    pub fn fitted(&mut self, figure: &Figure, fill: f32, size: u32) -> Result<Vec<u8>, Error> {
        Ok(render_fitted(figure, fill, size))
    }

    /// Draws a figure in a square image, as premultiplied RGBA.
    pub fn image(&mut self, figure: &Figure, origin: Vec2, unit: f32, size: u32) -> Result<Vec<u8>, Error> {
        Ok(render_image(figure, origin, unit, size))
    }
}

impl Canvas {
    fn ensure_dib(&mut self) -> bool {
        let size = self.size;
        if size == 0 {
            return false;
        }
        if self.dib.as_ref().is_some_and(|d| d.size == size) {
            return true;
        }
        self.dib = None;
        // SAFETY: the handles are created and checked here; the bitmap owns
        // `size * size * 4` bytes, and the old handles are released on drop.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return false;
            }
            let mem_dc = CreateCompatibleDC(screen);
            if mem_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen);
                return false;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            ReleaseDC(std::ptr::null_mut(), screen);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                return false;
            }
            let old = SelectObject(mem_dc, bmp);
            self.dib = Some(Dib { size, mem_dc, bmp, old, bits: bits.cast() });
            true
        }
    }

    fn present(&mut self) {
        let Some(window_handle) = self.window.window_handle().ok().map(|h| h.as_raw()) else { return };
        let hwnd = match window_handle {
            RawWindowHandle::Win32(handle) => handle.hwnd.get() as HWND,
            _ => return,
        };
        if !self.ensure_dib() {
            return;
        }
        let size = self.size;
        let expected = size as usize * size as usize * 4;
        if self.rgba.len() != expected {
            return;
        }
        let Some(dib) = self.dib.as_ref() else { return };
        // Premultiplied RGBA -> premultiplied BGRA in the top-down DIB.
        let dst = unsafe { std::slice::from_raw_parts_mut(dib.bits, expected) };
        for (to, from) in dst.chunks_exact_mut(4).zip(self.rgba.chunks_exact(4)) {
            to[0] = from[2];
            to[1] = from[1];
            to[2] = from[0];
            to[3] = from[3];
        }
        // SAFETY: the window is alive for the call and all pointers are valid.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if (style as u32 & WS_EX_LAYERED) == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let mut rect: RECT = std::mem::zeroed();
            let has_rect = GetWindowRect(hwnd, &mut rect) != 0;
            let dst_point = POINT { x: rect.left, y: rect.top };
            let src_point = POINT { x: 0, y: 0 };
            let window_size = SIZE { cx: size as i32, cy: size as i32 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return;
            }
            let dst = if has_rect { &dst_point } else { std::ptr::null() };
            UpdateLayeredWindow(
                hwnd,
                screen,
                dst,
                &window_size,
                dib.mem_dc,
                &src_point,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(std::ptr::null_mut(), screen);
        }
    }
}

