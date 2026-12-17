use super::QuitReason;

/// `WM_QUERYENDSESSION` (`0x0011`).
#[doc(hidden)] pub const WM_QUERYENDSESSION: u32 = 0x0011;
/// `WM_ENDSESSION` (`0x0016`).
#[doc(hidden)] pub const WM_ENDSESSION: u32 = 0x0016;
/// `ENDSESSION_CLOSEAPP` (`0x0000_0001`, Restart Manager).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)] pub const ENDSESSION_CLOSEAPP: isize = 0x0000_0001;
/// `ENDSESSION_CRITICAL` (`0x4000_0000`, forced shutdown).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)] pub const ENDSESSION_CRITICAL: isize = 0x4000_0000;
/// `ENDSESSION_LOGOFF` (`0x8000_0000`, user logoff).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)] pub const ENDSESSION_LOGOFF: isize = 0x8000_0000_u32 as isize;

/// Action the hidden `RuneSession` window takes for one Win32 message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)] pub enum SessionMessage {
    /// `WM_QUERYENDSESSION`: the session may end; run `App::on_quit` hooks and stay alive in
    /// case another app or the user cancels.
    Query(QuitReason),
    /// `WM_ENDSESSION` with `wParam != 0`: the session is ending now; run hooks and close.
    End(QuitReason),
    /// `WM_ENDSESSION` with `wParam == 0`: shutdown/logoff was cancelled; clear quit state.
    Cancel,
    /// Any other window message; forward to `DefWindowProcW`.
    Other,
}

/// Classifies a Win32 message received by the hidden `RuneSession` window.
#[doc(hidden)] pub const fn classify_message(message: u32, wparam: usize, _lparam: isize) -> SessionMessage {
    match message {
        WM_QUERYENDSESSION => SessionMessage::Query(QuitReason::SessionEnd),
        WM_ENDSESSION if wparam != 0 => SessionMessage::End(QuitReason::SessionEnd),
        WM_ENDSESSION => SessionMessage::Cancel,
        _ => SessionMessage::Other,
    }
}

#[cfg(target_os = "windows")]
thread_local! {
    // A modal handler can't re-enter Windows. Keep its strongest request until
    // the outer handler returns, even when the modal loop consumes proxy wakes.
    static KEEP_RUNNING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static PENDING: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn defer_session(ending: bool) -> bool {
    if !KEEP_RUNNING.get() || super::loop_state() == super::Loop::Idle {
        return false;
    }
    PENDING.set(Some(ending || PENDING.get() == Some(true)));
    true
}

#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn take_session() -> Option<bool> {
    if super::loop_state() == super::Loop::Handling {
        return None;
    }
    PENDING.take()
}

#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn cancel_session() {
    PENDING.set(None);
}

#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn sync_keep_running(enabled: bool) {
    KEEP_RUNNING.set(enabled);
}

/// Keep the proxy delivery used by ordinary windows, including nested messages.
/// The caller runs a modal loop only for a successfully posted idle request.
#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn dispatch(ending: bool, post: impl FnOnce(bool) -> bool) -> bool {
    !defer_session(ending) && post(ending)
}

#[cfg(target_os = "windows")]
#[doc(hidden)] pub fn guarded<T>(host: &mut T, run: impl FnOnce(&mut T), drain: impl FnMut(&mut T, bool)) {
    struct Guard<'a, T, F: FnMut(&mut T, bool)>(&'a mut T, F);
    impl<T, F: FnMut(&mut T, bool)> Drop for Guard<'_, T, F> {
        fn drop(&mut self) {
            while let Some(ending) = take_session() {
                let _handling = super::handling();
                let deliver = || (self.1)(self.0, ending);
                if std::thread::panicking() {
                    // Do not abort on a second panic in an application quit hook.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(deliver));
                } else {
                    let mut deliver = deliver;
                    deliver();
                }
            }
        }
    }
    let guard = Guard(host, drain);
    run(guard.0);
}
