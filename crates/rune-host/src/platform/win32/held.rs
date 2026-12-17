//! Checked DWM and shell operations for an explicit window hold.
#![allow(unsafe_code)]

use super::{hwnd, window_options::set_hwnd_skip_taskbar};
use crate::{RevealError, RevealError::Native};
use rune_win32::Win32::{
    Foundation::{GetLastError, HWND, SetLastError},
    Graphics::Dwm::{DWMWA_CLOAK, DWMWA_CLOAKED, DwmGetWindowAttribute, DwmSetWindowAttribute},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use winit::window::Window;

type Result<T = ()> = std::result::Result<T, RevealError>;
const MASK: u32 = WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
thread_local! {
    static STAGING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
const NO_ACTIVATE: &[u8] = b"Rune.Held.NoActivate\0";
const ID: usize = 0x5255_4844;

// winit rewrites GWL_EXSTYLE on show and fullscreen transitions. Keep the shell
// bits pinned even during those writes, before Explorer can see the window.
unsafe extern "system" fn pin(h: HWND, msg: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
    // SAFETY: forwarded unchanged on the owning thread. WM_STYLECHANGING provides a writable STYLESTRUCT.
    unsafe {
        // Observe synchronous native changes, including A -> B -> A between two
        // event turns. A nonzero epoch also marks this HWND for winit.
        if matches!(
            msg,
            WM_MOVE
                | WM_SIZE
                | WM_WINDOWPOSCHANGED
                | WM_DPICHANGED
                | WM_DISPLAYCHANGE
                | WM_STYLECHANGED
        ) {
            let generation = GetPropA(h, NO_ACTIVATE.as_ptr()).addr();
            if generation != 0 {
                let next = std::ptr::without_provenance_mut(generation.wrapping_add(1).max(1));
                SetPropA(h, NO_ACTIVATE.as_ptr(), next);
            }
        }
        if msg == WM_NCDESTROY {
            RemovePropA(h, NO_ACTIVATE.as_ptr());
            RemoveWindowSubclass(h, Some(pin), ID);
        }
        // Activation must be suppressed at the native call, before this message.
        // Keep the insertion point fixed except for our explicit stage operation.
        if msg == WM_WINDOWPOSCHANGING && l != 0 {
            let pos = &mut *std::ptr::with_exposed_provenance_mut::<WINDOWPOS>(l as usize);
            pos.flags |= SWP_NOOWNERZORDER;
            if STAGING.get() != h.addr() {
                pos.flags |= SWP_NOZORDER;
            }
        }
        let result = DefSubclassProc(h, msg, w, l);
        if msg == WM_STYLECHANGING && w as i32 == GWL_EXSTYLE && l != 0 {
            let change = std::ptr::with_exposed_provenance_mut::<STYLESTRUCT>(l as usize);
            (*change).styleNew = ((*change).styleNew & !MASK) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        }
        result
    }
}

fn check(ok: bool, step: &'static str) -> Result {
    ok.then_some(()).ok_or(Native(step))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Saved {
    bits: u32,
    listed: bool,
    visible: bool,
    skip: bool,
    cloak: u32,
    foreground: usize,
    above: usize,
    bounds: [i32; 4],
    iconic: bool,
    zoomed: bool,
}

pub(crate) struct Shell<'a>(&'a Window, HWND);

impl<'a> Shell<'a> {
    pub(crate) fn new(window: &'a Window) -> Result<Self> {
        Ok(Self(window, hwnd(window).ok_or(RevealError::Closed)?))
    }

    pub(crate) fn placement_token(&self) -> Option<(usize, [i32; 4])> {
        let generation;
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: both APIs write into local storage. Missing state is never fresh.
        unsafe {
            generation = GetPropA(self.1, NO_ACTIVATE.as_ptr()).addr();
            if generation == 0 || GetWindowPlacement(self.1, &raw mut wp) == 0 {
                return None;
            }
        }
        let r = wp.rcNormalPosition;
        Some((generation, [r.left, r.top, r.right, r.bottom]))
    }

    fn style(&self) -> Result<u32> {
        // SAFETY: GWL_EXSTYLE may legitimately be zero.
        unsafe {
            SetLastError(0);
            let style = GetWindowLongW(self.1, GWL_EXSTYLE);
            check(style != 0 || GetLastError() == 0, "GetWindowLongW")?;
            Ok(style as u32)
        }
    }

    fn bits(&self, bits: u32) -> Result {
        let next = (self.style()? & !MASK) | bits;
        // SAFETY: only change extended style flags on our own HWND.
        unsafe {
            SetLastError(0);
            let prev = SetWindowLongW(self.1, GWL_EXSTYLE, next as i32);
            check(prev != 0 || GetLastError() == 0, "SetWindowLongW")?;
        }
        check(self.style()? & MASK == bits, "shell style")
    }

    fn cloak(&self, on: bool) -> Result {
        let value = i32::from(on);
        let mut actual = 0u32;
        // SAFETY: both DWM attributes take a four-byte value.
        unsafe {
            check(
                DwmSetWindowAttribute(self.1, DWMWA_CLOAK as u32, (&raw const value).cast(), 4)
                    >= 0,
                "DWMWA_CLOAK",
            )?;
            check(
                DwmGetWindowAttribute(self.1, DWMWA_CLOAKED as u32, (&raw mut actual).cast(), 4)
                    >= 0,
                "DWMWA_CLOAKED",
            )?;
        }
        check(
            if on { actual & 1 != 0 } else { actual == 0 },
            "cloak state",
        )
    }

    fn tab(&self, listed: bool) -> Result {
        check(
            set_hwnd_skip_taskbar(self.1, !listed),
            if listed { "AddTab" } else { "DeleteTab" },
        )
    }

    fn pin(&self) -> Result {
        // SAFETY: a non-null opaque flag; no pointer is ever dereferenced.
        check(
            unsafe {
                SetPropA(
                    self.1,
                    NO_ACTIVATE.as_ptr(),
                    std::ptr::without_provenance_mut(1),
                )
            } != 0,
            "mark held",
        )?;
        check(
            // SAFETY: this thread owns the window and the callback carries no borrowed state.
            unsafe { SetWindowSubclass(self.1, Some(pin), ID, 0) } != 0,
            "SetWindowSubclass",
        )?;
        self.bits(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
    }

    fn unpin(&self, saved: Saved) -> Result {
        check(
            // SAFETY: same function and ID as install.
            unsafe { RemoveWindowSubclass(self.1, Some(pin), ID) } != 0,
            "RemoveWindowSubclass",
        )?;
        // SAFETY: remove the flag installed by pin on this thread.
        unsafe {
            RemovePropA(self.1, NO_ACTIVATE.as_ptr());
        }
        self.bits(saved.bits)
    }

    fn snapshot(&self, skip: bool) -> Result<Saved> {
        let bits = self.style()? & MASK;
        let mut r = Default::default();
        let mut cloak = 0u32;
        // SAFETY: live HWND, writable RECT and DWORD outputs. The shell exposes
        // no GetTab; use its top-level eligibility rule and the explicit opt-out.
        unsafe {
            check(GetWindowRect(self.1, &mut r) != 0, "GetWindowRect")?;
            check(
                DwmGetWindowAttribute(self.1, DWMWA_CLOAKED as u32, (&raw mut cloak).cast(), 4)
                    >= 0,
                "DWMWA_CLOAKED",
            )?;
            let visible = self.visible();
            let eligible = !skip
                && bits & WS_EX_TOOLWINDOW == 0
                && (bits & WS_EX_APPWINDOW != 0 || GetWindow(self.1, GW_OWNER).is_null());
            Ok(Saved {
                bits,
                skip,
                visible,
                listed: visible && eligible && cloak == 0,
                foreground: GetForegroundWindow().addr(),
                above: GetWindow(self.1, GW_HWNDPREV).addr(),
                bounds: [r.left, r.top, r.right - r.left, r.bottom - r.top],
                cloak,
                iconic: self.iconic(),
                zoomed: IsZoomed(self.1) != 0,
            })
        }
    }

    fn restore_geometry(&self, saved: Saved) -> Result {
        let above: HWND = std::ptr::with_exposed_provenance_mut(saved.above);
        // SAFETY: after a predecessor disappears use the top of the owner chain.
        let stale = !above.is_null() && unsafe { IsWindow(above) == 0 };
        // SAFETY: non-activating operations on our own window. Win32 validates
        // the saved neighbor. An absent predecessor denotes HWND_TOP.
        unsafe {
            if saved.visible != self.visible() {
                self.0.set_visible(saved.visible);
            }
            if self.iconic() != saved.iconic {
                ShowWindow(
                    self.1,
                    if saved.iconic {
                        SW_SHOWMINNOACTIVE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
            }
            let now = self.snapshot(saved.skip)?;
            if now.above != saved.above || now.bounds != saved.bounds {
                let [x, y, cx, cy] = saved.bounds;
                let previous = STAGING.replace(self.1.addr());
                let ok = SetWindowPos(
                    self.1,
                    if stale { HWND_TOP } else { above },
                    x,
                    y,
                    cx,
                    cy,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                STAGING.set(previous);
                check(ok != 0, "restore placement")?;
            }
        }
        let now = self.snapshot(saved.skip)?;
        check(
            (stale || now.above == saved.above)
                && now.bounds == saved.bounds
                && now.visible == saved.visible
                && now.iconic == saved.iconic
                && now.zoomed == saved.zoomed,
            "verify placement",
        )
    }

    fn restore_foreground(&self, saved: Saved) -> Result {
        // SAFETY: only undo foreground acquired by this transaction. Never
        // steal it back from a third party who activated during the call.
        unsafe {
            if GetForegroundWindow() == self.1 && saved.foreground != self.1.addr() {
                check(
                    SetForegroundWindow(std::ptr::with_exposed_provenance_mut(saved.foreground))
                        != 0,
                    "restore foreground",
                )?;
            }
            check(
                GetForegroundWindow().addr() == saved.foreground,
                "verify foreground",
            )
        }
    }

    pub(crate) fn hold(&self, creating: bool, skip: bool) -> Result<Saved> {
        let before = self.snapshot(skip)?;
        let mut saved = before;
        if creating {
            saved.visible = true;
            saved.listed = !skip && saved.bits & WS_EX_TOOLWINDOW == 0;
        }
        let mut pinned = false;
        let mut removed = false;
        let result: Result = (|| {
            self.cloak(true)?;
            Ok(())?;
            pinned = true;
            self.pin()?;
            if !creating && saved.listed {
                removed = true;
                self.tab(false)?;
                Ok(())?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            let tab = if removed { self.tab(true) } else { Ok(()) };
            let style = if pinned {
                // SAFETY: a failed installation may not have attached the subclass.
                unsafe {
                    RemovePropA(self.1, NO_ACTIVATE.as_ptr());
                    RemoveWindowSubclass(self.1, Some(pin), ID);
                }
                self.bits(before.bits)
            } else {
                Ok(())
            };
            let geometry = self.restore_geometry(before);
            let cloak = self.cloak(before.cloak & 1 != 0);
            if let Err(second) = tab.and(style).and(geometry).and(cloak) {
                if !creating {
                    let _ = self.reachable();
                }
                return Err(error.recovery(second));
            }
            return Err(error);
        }
        Ok(saved)
    }
    pub(crate) fn stage(&self, behind: Option<isize>, maximized: bool, full: bool) -> Result {
        check(self.visible(), "ShowWindow")?;
        check(
            self.style()? & MASK == WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            "held style",
        )?;
        self.tab(false)?;
        if let Some(raw) = behind {
            self.insert_behind(raw)?;
        }
        // SAFETY: query only.
        unsafe {
            if full {
                let monitor = self.0.current_monitor().ok_or(Native("monitor"))?;
                check(
                    self.0.outer_position().ok() == Some(monitor.position())
                        && self.0.outer_size() == monitor.size(),
                    "fullscreen",
                )?;
            } else if maximized {
                check(IsZoomed(self.1) != 0, "maximize")?;
            }
        }
        Ok(())
    }

    // Windows creates a window on top when its process owns the foreground.
    // Call this before the first show, so the held window is never above `raw`.
    pub(crate) fn insert_behind(&self, raw: isize) -> Result {
        // SAFETY: no activation, size or position change. Win32 validates the foreign HWND.
        unsafe {
            let old = std::ptr::with_exposed_provenance_mut(raw as usize);
            check(IsWindow(old) != 0 && old != self.1, "old HWND")?;
            let previous = STAGING.replace(self.1.addr());
            let placed = SetWindowPos(
                self.1,
                old,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            );
            STAGING.set(previous);
            check(
                placed != 0 && GetWindow(self.1, GW_HWNDPREV) == old,
                "SetWindowPos",
            )
        }
    }

    pub(crate) fn place(&self, (x, y): (i32, i32), (width, height): (u32, u32)) -> Result {
        // Winit installs its borderless WM_NCCALCSIZE handler after creation.
        // Flush that change before measuring the real non-client area.
        // SAFETY: live HWND; only recompute the non-client area.
        let refreshed = unsafe {
            SetWindowPos(
                self.1,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE
                    | SWP_NOZORDER
                    | SWP_NOOWNERZORDER
                    | SWP_FRAMECHANGED
                    | SWP_NOMOVE
                    | SWP_NOSIZE,
            )
        };
        check(refreshed != 0, "SetWindowPos(frame)")?;
        let outer = self.0.outer_size();
        let inner = self.0.inner_size();
        let extent = |wanted: u32, outer: u32, inner: u32| {
            i32::try_from(i64::from(wanted) + i64::from(outer) - i64::from(inner))
                .map_err(|_| Native("window size"))
        };
        let cx = extent(width, outer.width, inner.width)?;
        let cy = extent(height, outer.height, inner.height)?;
        // SAFETY: live window on its UI thread, no activation or z-order change.
        let ok = unsafe {
            SetWindowPos(
                self.1,
                std::ptr::null_mut(),
                x,
                y,
                cx,
                cy,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )
        };
        check(ok != 0, "SetWindowPos(bounds)")?;
        let (pos, _, size) =
            super::placement::hwnd_placement_rects(self.1).ok_or(Native("placement"))?;
        check(pos == (x, y) && size == (width, height), "window bounds")
    }

    pub(crate) fn visible(&self) -> bool {
        // SAFETY: query only.
        unsafe { IsWindowVisible(self.1) != 0 }
    }

    pub(crate) fn iconic(&self) -> bool {
        // SAFETY: query only.
        unsafe { IsIconic(self.1) != 0 }
    }

    pub(crate) fn foreground(&self) -> bool {
        // SAFETY: read-only window query.
        unsafe { GetForegroundWindow() == self.1 }
    }

    pub(crate) fn grant(&self, pid: u32) -> Result {
        // SAFETY: permit only the named process, never ASFW_ANY.
        check(
            pid != 0 && pid != u32::MAX && unsafe { AllowSetForegroundWindow(pid) } != 0,
            "AllowSetForegroundWindow",
        )
    }

    pub(crate) fn recloak(&self) -> Result {
        self.cloak(true)
    }

    pub(crate) fn preview(&self, behind: Option<isize>) -> Result {
        if let Some(raw) = behind {
            // SAFETY: only this HWND moves. Insert after the old HWND's predecessor.
            unsafe {
                let old = std::ptr::with_exposed_provenance_mut(raw as usize);
                check(IsWindow(old) != 0 && old != self.1, "old HWND")?;
                let above = GetWindow(old, GW_HWNDPREV);
                if above != self.1 {
                    let previous = STAGING.replace(self.1.addr());
                    let mut ok = SetWindowPos(
                        self.1,
                        above,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
                    );
                    if ok == 0 && IsWindow(above) == 0 && IsWindow(old) != 0 {
                        let top = GetWindow(old, GW_HWNDPREV);
                        ok = SetWindowPos(
                            self.1,
                            top,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
                        );
                    }
                    STAGING.set(previous);
                    check(
                        ok != 0 && GetWindow(self.1, GW_HWNDNEXT) == old,
                        "position above old HWND",
                    )?;
                }
            }
        }
        self.cloak(false)
    }

    pub(crate) fn undo(&self, saved: Saved) -> Result {
        self.restore_geometry(saved)?;
        self.release(saved, false, false, false)
    }

    pub(crate) fn reachable(&self) -> Result {
        // Ignore stale geometry, focus and neighbour entirely. Try every step
        // even if the shell is restarting and will not accept AddTab yet.
        // SAFETY: remove only our own subclass and restore a non-activating show.
        unsafe {
            RemoveWindowSubclass(self.1, Some(pin), ID);
            RemovePropA(self.1, NO_ACTIVATE.as_ptr());
            ShowWindow(self.1, SW_SHOWNOACTIVATE);
        }
        let style = self.bits(WS_EX_APPWINDOW);
        let cloak = self.cloak(false);
        let tab = self.tab(true);
        style.and(cloak).and(tab)?;
        check(self.visible() && !self.iconic(), "emergency show")
    }
    pub(crate) fn release(&self, saved: Saved, tray: bool, minimized: bool, focus: bool) -> Result {
        use crate::window::held::gate::{Step, publish};
        let before = self.snapshot(saved.skip)?;
        let mut compensation = Ok(());
        let mut attempted_focus = false;
        let mut attempted_tab = false;
        let result = publish(tray, minimized, saved.listed, focus, |step| match step {
            Step::Minimize => {
                // SAFETY: SW_SHOWMINNOACTIVE neither activates nor restores the window.
                unsafe {
                    ShowWindow(self.1, SW_SHOWMINNOACTIVE);
                }
                check(self.iconic(), "minimize")
            }
            Step::Hide => {
                self.0.set_visible(false);
                check(!self.visible(), "hide")
            }
            Step::RestoreStyle => {
                self.unpin(saved)?;
                Ok(())
            }
            Step::List => {
                attempted_tab = true;
                self.tab(true)?;
                Ok(())
            }
            Step::Foreground => {
                attempted_focus = true;
                check(
                    // SAFETY: live window on the UI thread.
                    unsafe { SetForegroundWindow(self.1) != 0 && GetForegroundWindow() == self.1 },
                    "SetForegroundWindow",
                )?;
                Ok(())
            }
            Step::Uncloak => {
                check(tray || self.visible() == saved.visible, "visibility")?;
                if saved.skip {
                    check(
                        super::window_options::apply_hwnd_skip_taskbar(self.1, true),
                        "skip taskbar",
                    )?;
                }
                self.cloak(false)?;
                Ok(())
            }
            Step::Rollback => {
                let foreground = if attempted_focus {
                    self.restore_foreground(before)
                } else {
                    Ok(())
                };
                let cloak = self.cloak(before.cloak & 1 != 0);
                let tab = if attempted_tab {
                    self.tab(before.listed)
                } else {
                    Ok(())
                };
                let pin = self.pin();
                let geometry = self.restore_geometry(before);
                compensation = foreground.and(cloak).and(tab).and(pin).and(geometry);
                Ok(())
            }
        });
        match (result, compensation) {
            (Err(first), Err(second)) => Err(first.recovery(second)),
            (result, _) => result,
        }
    }
}

