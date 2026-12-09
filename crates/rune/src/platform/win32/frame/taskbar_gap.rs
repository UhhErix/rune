//! The maximized frame's one-pixel taskbar reveal strips, in window-DC coordinates.

use std::cell::Cell;

use windows_sys::Win32::Foundation::{COLORREF, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, GetMonitorInfoW, GetWindowDC,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, RDW_FRAME, RDW_INVALIDATE,
    RedrawWindow, ReleaseDC,
};
use windows_sys::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, SHAppBarMessage,
};
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

#[derive(Default)]
pub(super) struct TaskbarGap {
    strips: Cell<[Option<RECT>; 4]>,
    color: Cell<Option<COLORREF>>,
}

impl TaskbarGap {
    pub(super) fn clear_geometry(&self) {
        self.strips.set([None; 4]);
    }

    pub(super) fn fit(&self, outer: &RECT, client: &mut RECT) {
        // SAFETY: the monitor query reads a stack RECT and writes a correctly sized MONITORINFO.
        let monitor = unsafe { MonitorFromRect(outer, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `monitor` was returned by `MonitorFromRect` and `info.cbSize` is set.
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            self.clear_geometry();
            return;
        }
        self.strips
            .set([ABE_TOP, ABE_LEFT, ABE_BOTTOM, ABE_RIGHT].map(|edge| {
                let mut bar = APPBARDATA {
                    cbSize: size_of::<APPBARDATA>() as u32,
                    uEdge: edge,
                    rc: info.rcMonitor,
                    ..Default::default()
                };
                // SAFETY: the shell reads this initialized APPBARDATA, and IsWindow accepts any HWND.
                let auto_hidden = unsafe {
                    let hwnd = SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) as HWND;
                    !hwnd.is_null() && IsWindow(hwnd) != 0
                };
                if auto_hidden {
                    reserve_taskbar_gap(outer, client, edge)
                } else {
                    None
                }
            }));
    }

    pub(super) fn sync_color(&self, hwnd: HWND, [r, g, b, a]: [f32; 4], srgb: bool) {
        // Leave a transparent window to DWM; a GDI solid brush cannot represent its clear alpha.
        let color = (a >= 1.0).then(|| {
            let [r, g, b] = [r, g, b].map(|c| {
                let c = if srgb {
                    c
                } else {
                    crate::color::srgb_encode(c)
                };
                u32::from((c.clamp(0.0, 1.0) * 255.0).round() as u8)
            });
            r | (g << 8) | (b << 16)
        });
        if self.color.replace(color) != color && self.strips.get().iter().any(Option::is_some) {
            // SAFETY: requests a later frame/non-client paint on this thread's live window.
            unsafe {
                RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_FRAME,
                )
            };
        }
    }

    pub(super) fn paint(&self, hwnd: HWND) -> bool {
        let Some(color) = self.color.get() else {
            return false;
        };
        let strips = self.strips.get();
        if strips.iter().all(Option::is_none) {
            return false;
        }
        // SAFETY: the window is live on this thread. The brush is owned here, and the DC is
        // released on this thread after use. The rectangles exclude both client and resize frame.
        unsafe {
            let dc = GetWindowDC(hwnd);
            if dc.is_null() {
                return false;
            }
            let brush = CreateSolidBrush(color);
            let painted = !brush.is_null()
                && strips
                    .iter()
                    .flatten()
                    .all(|strip| FillRect(dc, strip, brush) != 0);
            if !brush.is_null() {
                DeleteObject(brush);
            }
            ReleaseDC(hwnd, dc);
            painted
        }
    }
}

pub(super) fn reserve_taskbar_gap(outer: &RECT, client: &mut RECT, edge: u32) -> Option<RECT> {
    let mut strip = *client;
    match edge {
        ABE_TOP => {
            client.top += 1;
            strip.bottom = client.top;
        }
        ABE_LEFT => {
            client.left += 1;
            strip.right = client.left;
        }
        ABE_BOTTOM => {
            client.bottom -= 1;
            strip.top = client.bottom;
        }
        ABE_RIGHT => {
            client.right -= 1;
            strip.left = client.right;
        }
        _ => return None,
    }
    Some(RECT {
        left: strip.left - outer.left,
        top: strip.top - outer.top,
        right: strip.right - outer.left,
        bottom: strip.bottom - outer.top,
    })
}
