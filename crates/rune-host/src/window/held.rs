//! An explicit hold has no deadline. Only a successful reveal can lift it.
use crate::{WindowHandle, WindowOptions, WindowPlacement};

/// Where a live window will appear when released.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldWindowOptions {
    /// Saved physical placement, including the restore frame and minimized state.
    pub placement: Option<WindowPlacement>,
    /// False keeps the window hidden after reveal.
    pub visible: bool,
    /// Overrides `visible` for a window parked in the tray.
    pub hidden_to_tray: bool,
    /// Optional HWND of the old window. Reveal immediately above it without activation.
    /// For this paired mode call `reveal(false, ..)`, then `finish_handover` after success.
    pub behind: Option<isize>,
}

impl Default for HeldWindowOptions {
    fn default() -> Self {
        Self {
            placement: None,
            visible: true,
            hidden_to_tray: false,
            behind: None,
        }
    }
}

/// A failed hold or release. Native errors identify the failed operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevealError {
    Unsupported,
    Closed,
    InvalidState,
    Presentation,
    /// No usable presentation feedback, or the tracker stopped.
    Unavailable,
    /// No matching confirmation within one second of the request.
    Deadline,
    Native(&'static str),
    /// A failed operation and its failed compensation, in order.
    Recovery {
        operation: &'static str,
        compensation: &'static str,
    },
}

#[cfg(target_os = "windows")]
impl RevealError {
    pub(crate) fn recovery(self, second: Self) -> Self {
        fn name(e: RevealError) -> &'static str {
            match e {
                RevealError::Native(n) => n,
                RevealError::Closed => "closed",
                RevealError::Unavailable => "feedback unavailable",
                RevealError::Presentation => "presentation",
                RevealError::Deadline => "deadline",
                RevealError::Unsupported => "unsupported",
                RevealError::InvalidState => "invalid state",
                RevealError::Recovery { operation, .. } => operation,
            }
        }
        Self::Recovery {
            operation: name(self),
            compensation: name(second),
        }
    }
}

impl std::fmt::Display for RevealError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "held window: {self:?}")
    }
}
impl std::error::Error for RevealError {}

/// Whether this platform supports live held windows.
pub const fn holds_supported() -> bool {
    cfg!(target_os = "windows")
}

impl WindowOptions {
    /// Create live but cloaked and unlisted until `WindowHandle::reveal`.
    /// Native creation failures follow the usual window-open error path.
    pub fn held(mut self, options: HeldWindowOptions) -> Result<Self, RevealError> {
        if !holds_supported() {
            return Err(RevealError::Unsupported);
        }
        self.visible = true;
        self.extra_mut().held = Some(Box::new(options));
        Ok(self)
    }
}

#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn update_life(life: &mut super::Life, shown: bool, iconic: bool) -> bool {
    if shown {
        life.show();
    } else {
        life.hide(crate::platform::reopen::stamp);
    }
    shown && !iconic
}

/// Lock-free snapshot for cross-thread handle queries and synchronous native overrides.
#[cfg(target_os = "windows")]
#[derive(Default)]
pub(super) struct Published(std::sync::atomic::AtomicU8);

#[cfg(target_os = "windows")]
impl Published {
    const HELD: u8 = 1;
    const DRAWING: u8 = 2;

    pub(super) fn set(&self, held: bool, drawing: bool) {
        let value = if drawing {
            Self::DRAWING
        } else if held {
            Self::HELD
        } else {
            0
        };
        self.0.store(value, std::sync::atomic::Ordering::Release);
    }

    pub(super) fn active(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire) != 0
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) enum Action {
    Reveal(bool),
    Finish(bool),
    Hide,
    Undo,
    Retire,
    Allow(u32),
}

impl WindowHandle {
    /// The held window has drawn and submitted a frame. This is readiness, not display confirmation.
    pub fn is_drawing(&self) -> bool {
        #[cfg(target_os = "windows")]
        return self
            .native
            .hold
            .0
            .load(std::sync::atomic::Ordering::Acquire)
            == Published::DRAWING
            && crate::platform::win32::is_live_hwnd(
                self.native.hwnd.load(std::sync::atomic::Ordering::Acquire) as _,
            );
        #[cfg(not(target_os = "windows"))]
        false
    }

    /// Uncloak without activation and wait up to one second for a fresh DXGI confirmation.
    /// Paired windows require `focus=false` and a separate `finish_handover` after success.
    /// Acknowledge the swap only on `Ok`. Failure recloaks the window or tears it down.
    ///
    /// Windows queues all held operations, including rejections and nested calls.
    /// Each callback runs once on the UI thread. If no UI dispatcher exists or it has
    /// stopped, the thread dropping the request completes it with `Closed`.
    /// Unsupported platforms report `Unsupported` immediately.
    pub fn reveal(&self, focus: bool, done: impl FnOnce(Result<(), RevealError>) + Send + 'static) {
        self.held_action(Action::Reveal(focus), done);
    }

    /// Publish the paired replacement's taskbar entry and optionally take foreground.
    /// Call after reveal succeeds and the old foreground process grants permission.
    /// Retire the old window only after this call succeeds. Completion follows [Self::reveal].
    pub fn finish_handover(
        &self,
        focus: bool,
        done: impl FnOnce(Result<(), RevealError>) + Send + 'static,
    ) {
        self.held_action(Action::Finish(focus), done);
    }

    /// Cloak and unlist a shown ordinary window. Completion follows [Self::reveal].
    pub fn hide_held(&self, done: impl FnOnce(Result<(), RevealError>) + Send + 'static) {
        self.held_action(Action::Hide, done);
    }

    /// Undo a parked window's hold without activation. Completion follows [Self::reveal].
    pub fn show_again(&self, done: impl FnOnce(Result<(), RevealError>) + Send + 'static) {
        self.held_action(Action::Undo, done);
    }

    /// Retire a preparing, parked or shown window once. Completion follows [Self::reveal].
    pub fn retire(&self, done: impl FnOnce(Result<(), RevealError>) + Send + 'static) {
        self.held_action(Action::Retire, done);
    }

    /// Only a shown, ordinary foreground window can grant permission to its replacement.
    /// Completion follows [Self::reveal].
    pub fn allow_foreground(
        &self,
        pid: u32,
        done: impl FnOnce(Result<(), RevealError>) + Send + 'static,
    ) {
        self.held_action(Action::Allow(pid), done);
    }

    fn held_action(
        &self,
        action: Action,
        done: impl FnOnce(Result<(), RevealError>) + Send + 'static,
    ) {
        #[cfg(target_os = "windows")]
        {
            let request = Request {
                deadline: crate::time::now() + std::time::Duration::from_secs(1),
                action,
                done: Some(Box::new(done)),
            };
            self.send_held(request);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = action;
            done(Err(RevealError::Unsupported));
        }
    }
}

#[doc(hidden)] pub mod gate;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(super) use windows::{Stamp, State, create};

#[cfg(target_os = "windows")]
pub(crate) struct Request {
    deadline: crate::time::Instant,
    action: Action,
    done: Option<Box<dyn FnOnce(Result<(), RevealError>) + Send>>,
}

#[cfg(target_os = "windows")]
impl Request {
    pub(super) fn retire() -> Self {
        Self {
            deadline: crate::time::now(),
            action: Action::Retire,
            done: None,
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            done(Err(RevealError::Closed));
        }
    }
}
