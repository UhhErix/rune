//! The explicit hold belongs to the HWND, not the automatic first-frame cloak.
use super::{Action, HeldWindowOptions, Request, RevealError};
use crate::platform::win32::held::{Saved, Shell};
use crate::window::{DriverBridge, Host, chrome};
use crate::windows::OpenAs;
use winit::window::Window;

#[derive(Default)]
pub(in crate::window) enum State {
    #[default]
    Ordinary,
    Preparing(Box<Preparation>),
    Revealed(Saved),
    Parked(Saved),
    Retired,
}

pub(in crate::window) struct Preparation {
    saved: Saved,
    options: HeldWindowOptions,
    request: Option<Request>,
    frames: std::collections::VecDeque<(u64, Stamp)>,
}

#[derive(PartialEq)]
pub(in crate::window) struct Stamp {
    placement: (usize, [i32; 4]),
    swap: u64,
    scale: f32,
    dpi: f64,
    monitor: winit::monitor::MonitorHandle,
    position: (i32, i32),
    outer: (u32, u32),
    full: bool,
    maximized: bool,
    compositor: u64,
    redraw: u64,
}

impl Host {
    pub(in crate::window) fn held_stamp(&self) -> Option<Stamp> {
        let w = self.win.as_ref()?;
        if !w.native.held.preparing() || !w.surface_ok || w.swap_generation() == 0 {
            return None;
        }
        let rt = self.app.rt();
        Some(Stamp {
            placement: Shell::new(&w.window).ok()?.placement_token()?,
            swap: w.swap_generation(),
            scale: rt.env.scale,
            dpi: w.window.scale_factor(),
            monitor: w.window.current_monitor()?,
            position: w.window.outer_position().ok()?.into(),
            outer: w.window.outer_size().into(),
            full: w.is_full_screen(),
            maximized: w.window.is_maximized(),
            compositor: rt.paint.stable_compositor,
            redraw: rt.frame.compositor_generation,
        })
    }
}

use crate::window::win32::present_time::Feedback;
impl State {
    pub(in crate::window) fn deadline(&self) -> Option<crate::time::Instant> {
        match self {
            Self::Preparing(p) => p.request.as_ref().map(|r| r.deadline),
            _ => None,
        }
    }
    pub(in crate::window) fn has_drawables(&self) -> bool {
        matches!(self,Self::Preparing(p) if !p.frames.is_empty())
    }
    pub(in crate::window) fn drawables(&self, out: &mut Vec<u64>) {
        if let Self::Preparing(p) = self {
            out.extend(p.frames.iter().map(|(seq, _)| *seq));
        }
    }
    pub(in crate::window) fn active(&self) -> bool {
        !matches!(self, Self::Ordinary)
    }

    pub(in crate::window) fn preparing(&self) -> bool {
        matches!(self, Self::Preparing(_))
    }
}

pub(in crate::window) fn create(
    window: &Window,
    options: HeldWindowOptions,
    open: OpenAs,
    skip_taskbar: bool,
) -> Result<State, RevealError> {
    let shell = Shell::new(window)?;
    let saved = shell.hold(true, skip_taskbar)?;
    if let Some(old) = options.behind {
        shell.insert_behind(old)?;
    }
    window.set_visible(true);
    // Custom chrome and the first ShowWindow may both adjust the initial bounds.
    // Restore the client size and outer origin before maximizing, still cloaked.
    if let Some(p) = options.placement {
        let (pos, size) = p.restore.unwrap_or((p.position, p.content_size));
        window.set_outer_position(winit::dpi::PhysicalPosition::new(pos.0, pos.1));
        shell.place(pos, size)?;
    }
    chrome::open_as(window, open);
    shell.stage(options.behind, open.maximizes(), open.full_screens())?;
    if let Some(p) = options.placement {
        if p.scale > 0.0 && p.scale != window.scale_factor() {
            return Err(RevealError::Native("display scale"));
        }
        if let Some((origin, size)) = p.display {
            let monitor = window
                .current_monitor()
                .ok_or(RevealError::Native("monitor"))?;
            if monitor.position() != origin.into() || monitor.size() != size.into() {
                return Err(RevealError::Native("display bounds"));
            }
        }
        if !open.maximizes() && !open.full_screens() {
            let (origin, size) = p.restore.unwrap_or((p.position, p.content_size));
            if window.outer_position().ok() != Some(origin.into())
                || window.inner_size() != size.into()
            {
                return Err(RevealError::Native("window bounds"));
            }
        }
    }
    Ok(State::Preparing(Box::new(Preparation {
        saved,
        options,
        request: None,
        frames: Default::default(),
    })))
}

impl Request {
    fn finish(mut self, result: Result<(), RevealError>) {
        if let Some(done) = self.done.take() {
            done(result);
        }
    }
}

impl Host {
    pub(in crate::window) fn explicit_hold(&self) -> bool {
        self.win.as_ref().is_some_and(|w| w.native.held.active())
    }

    pub(in crate::window) fn cancel_held(&mut self) {
        if self.explicit_hold() {
            self.backdrop_wants_transparent = false;
        }
        if let Some(w) = &mut self.win {
            w.native.deferred_transparency = None;
        }
        self.fail_held(RevealError::Closed);
        if self.explicit_hold() {
            self.native_handle.native.hold.set(true, false);
        }
    }

    // A transfer owns the request until a *new* held surface has been built.
    // Never let the ordinary transparency path publish a second HWND later.
    pub(in crate::window) fn dispatch_held(
        &mut self,
        el: &winit::event_loop::ActiveEventLoop,
        mut request: Request,
    ) {
        if matches!(request.action, Action::Reveal(_) | Action::Undo)
            && self.backdrop_wants_transparent
        {
            self.flush_pending_backdrop_transparency(el);
            if self.backdrop_wants_transparent {
                request.finish(Err(RevealError::Native("backdrop handover pending")));
                return;
            }
        }
        if matches!(request.action, Action::Reveal(_) | Action::Undo)
            && let Some(w) = self.win.as_mut()
            && let Some(on) = w.native.deferred_transparency
            && on != self.options.transparent
        {
            let mut options = match (&w.native.held, request.action) {
                (State::Preparing(p), Action::Reveal(_)) if p.request.is_none() => p.options,
                (State::Parked(_), Action::Undo) => HeldWindowOptions::default(),
                _ => {
                    request.finish(Err(RevealError::InvalidState));
                    return;
                }
            };
            let parked = matches!(request.action, Action::Undo);
            if let Some(mut placement) =
                crate::window::placement::sample_native_placement(&w.window, false, None)
            {
                if let Some(old) = options.placement {
                    placement.minimized = old.minimized;
                }
                options.placement = Some(placement);
            }
            w.native.deferred_transparency = None;
            self.teardown_native_window_keeping_gpu(!parked);
            let previous = self.options.transparent;
            self.recreating_for_transparency = true;
            let create = |host: &mut Self, transparent| {
                host.options.transparent = transparent;
                host.options.extra_mut().held = Some(Box::new(options));
                host.try_create(el, None, false).is_ok()
                    && host.win.is_some()
                    && host.app.rt().transparent == transparent
            };
            let ok = create(self, on);
            if !ok {
                if self.win.is_some() {
                    self.teardown_native_window_keeping_gpu(true);
                }
                let restored = create(self, previous);
                self.recreating_for_transparency = false;
                if let Some(w) = self.win.as_mut() {
                    w.native.deferred_transparency = Some(on);
                    if parked && let State::Preparing(p) = &w.native.held {
                        w.native.held = State::Parked(p.saved);
                        w.stop_pacing();
                        super::update_life(&mut self.life, false, false);
                        self.native_handle.set_shown(false);
                        self.shared.set_visible(false);
                        self.app.set_live_visible(false);
                    }
                }
                request.finish(Err(RevealError::Native(if restored {
                    "held recreation"
                } else {
                    "held recreation and recovery"
                })));
                return;
            }
            self.recreating_for_transparency = false;
            if parked {
                request.action = Action::Reveal(false);
            }
        }
        self.held_request(request);
    }

    pub(in crate::window) fn defer_held_transparency(
        &mut self,
        el: &winit::event_loop::ActiveEventLoop,
        on: bool,
    ) -> bool {
        let Some(w) = self.win.as_mut() else {
            return false;
        };
        if !w.native.held.active() {
            return false;
        }
        if matches!(w.native.held, State::Retired) {
            return true;
        }
        w.native.deferred_transparency = (self.options.transparent != on).then_some(on);
        if w.native.deferred_transparency.is_some()
            && let State::Preparing(p) = &mut w.native.held
            && let Some(request) = p.request.take()
        {
            if let Err(error) = Shell::new(&w.window).and_then(|s| s.recloak()) {
                request.finish(Err(self.compensate(error)));
            } else {
                self.dispatch_held(el, request);
            }
        }
        true
    }
    pub(in crate::window) fn held_request(&mut self, request: Request) {
        if self.native_handle.is_closed() {
            return;
        }
        if matches!(request.action, Action::Retire) {
            self.cancel_held();
        }
        if let Action::Reveal(focus) = request.action {
            let Some(w) = self.win.as_mut() else { return };
            let State::Preparing(p) = &mut w.native.held else {
                request.finish(Err(RevealError::InvalidState));
                return;
            };
            let tray = !p.options.visible || p.options.hidden_to_tray;
            let minimized = p.options.placement.is_some_and(|x| x.minimized);
            if !self.life.shown()
                || p.request.is_some()
                || (p.options.behind.is_some() && (focus || tray || minimized))
            {
                request.finish(Err(RevealError::InvalidState));
                return;
            }
            if crate::time::now() >= request.deadline {
                request.finish(Err(RevealError::Deadline));
                return;
            }
            // Published hidden or minimised, the window puts no frame on screen
            // to confirm: finish at once instead of waiting out the deadline.
            if tray || minimized {
                self.finish_release(request);
                return;
            }
            p.frames.clear();
            p.request = Some(request);
            let result = Shell::new(&w.window).and_then(|shell| shell.preview(p.options.behind));
            if let Err(error) = result {
                self.fail_held(error);
                return;
            }
            w.presented = None;
            self.app.rt_mut().invalidate();
            w.request_redraw();
            return;
        }
        self.finish_release(request);
    }

    fn finish_release(&mut self, request: Request) {
        let result = self.apply_hold(request.action);
        if let Err(error) = result
            && (matches!(request.action, Action::Reveal(_))
                || matches!(request.action, Action::Finish(_))
                    && self
                        .win
                        .as_ref()
                        .is_some_and(|w| matches!(w.native.held, State::Revealed(_))))
        {
            let error = self.compensate(error);
            request.finish(Err(error));
            return;
        }
        request.finish(result);
    }

    fn compensate(&mut self, error: RevealError) -> RevealError {
        if let Some(w) = self.win.as_ref()
            && let Err(second) = Shell::new(&w.window).and_then(|s| s.recloak())
        {
            self.release();
            super::update_life(&mut self.life, false, false);
            self.native_handle.set_shown(false);
            self.shared.set_visible(false);
            self.app.set_live_visible(false);
            return error.recovery(second);
        }
        error
    }

    pub(in crate::window) fn fail_held(&mut self, error: RevealError) {
        let Some(w) = self.win.as_mut() else { return };
        let State::Preparing(p) = &mut w.native.held else {
            return;
        };
        p.frames.clear();
        if let Some(request) = p.request.take() {
            request.finish(Err(self.compensate(error)));
        }
    }

    pub(in crate::window) fn expire_held(&mut self) {
        if self
            .win
            .as_ref()
            .and_then(|w| w.native.held.deadline())
            .is_some_and(|at| crate::time::now() >= at)
        {
            self.fail_held(RevealError::Deadline);
        }
    }

    pub(in crate::window) fn track_held_present(
        &mut self,
        ok: bool,
        drawable: Option<u64>,
        stamp: Option<Stamp>,
    ) {
        let Some(w) = self.win.as_mut() else { return };
        let State::Preparing(p) = &mut w.native.held else {
            return;
        };
        if !ok {
            self.fail_held(RevealError::Presentation);
            return;
        }
        self.native_handle.native.hold.set(true, true);
        let Some(seq) = drawable else {
            self.fail_held(RevealError::Unavailable);
            return;
        };
        let Some(stamp) = stamp else {
            self.fail_held(RevealError::Presentation);
            return;
        };
        // Keep earlier in-flight candidates. Animation can submit faster than
        // scanout; a newer submission does not invalidate a confirmed frame.
        if p.frames.len() == 128 {
            p.frames.pop_front();
        }
        p.frames.push_back((seq, stamp));
    }

    pub(in crate::window) fn held_feedback(&mut self, feedback: Feedback) {
        self.expire_held();
        let current = self.held_stamp();
        let Some(w) = self.win.as_mut() else { return };
        let State::Preparing(p) = &mut w.native.held else {
            return;
        };
        let seq = match feedback {
            Feedback::Unavailable => {
                self.fail_held(RevealError::Unavailable);
                return;
            }
            Feedback::Confirmed(seq) | Feedback::Discarded(seq) => seq,
        };
        let Some(index) = p.frames.iter().position(|(id, _)| *id == seq) else {
            return;
        };
        let (_, stamp) = p.frames.remove(index).unwrap();
        if p.request.is_none() {
            return;
        }
        if matches!(feedback, Feedback::Confirmed(_))
            && current.as_ref() == Some(&stamp)
            && (w.config.width, w.config.height) == w.window.inner_size().into()
        {
            let request = p.request.take().unwrap();
            p.frames.clear();
            self.finish_release(request);
        } else if p.frames.is_empty() {
            w.presented = None;
            self.app.rt_mut().invalidate();
            w.request_redraw();
        }
    }
    fn apply_hold(&mut self, action: Action) -> Result<(), RevealError> {
        let w = self.win.as_mut().ok_or(RevealError::Closed)?;
        let shell = Shell::new(&w.window)?;
        let mut recovered = None;
        let next = match (action, &w.native.held) {
            (Action::Allow(pid), State::Ordinary) if self.life.shown() && shell.foreground() => {
                return shell.grant(pid);
            }
            (Action::Reveal(focus), State::Preparing(p)) => {
                if self.gpu.as_ref().is_none_or(|(gpu, _)| gpu.is_lost()) {
                    return Err(RevealError::Presentation);
                }
                let tray = !p.options.visible || p.options.hidden_to_tray;
                let minimized = p.options.placement.is_some_and(|p| p.minimized);
                if p.options.behind.is_some() {
                    State::Revealed(p.saved)
                } else {
                    shell.release(p.saved, tray, minimized, focus)?;
                    State::Ordinary
                }
            }
            (Action::Finish(focus), State::Revealed(saved)) => {
                shell.release(*saved, false, false, focus)?;
                State::Ordinary
            }
            (Action::Retire, State::Revealed(_)) => {
                shell.recloak()?;
                State::Retired
            }
            (Action::Hide | Action::Retire, State::Ordinary)
                if self.life.shown() && shell.visible() =>
            {
                if w.native.cloak.held() || self.native_handle.is_concealed() {
                    return Err(RevealError::InvalidState);
                }
                let saved = shell.hold(false, self.windows_window.skip_taskbar)?;
                if matches!(action, Action::Retire) {
                    State::Retired
                } else {
                    State::Parked(saved)
                }
            }
            (Action::Undo, State::Parked(saved)) => {
                if let Err(first) = shell.undo(*saved) {
                    shell.reachable().map_err(|second| first.recovery(second))?;
                    recovered = Some(first);
                }
                State::Ordinary
            }
            (Action::Retire, State::Parked(_) | State::Preparing(_)) => State::Retired,
            _ => return Err(RevealError::InvalidState),
        };
        let shown = matches!(next, State::Ordinary | State::Revealed(_)) && shell.visible();
        let live = super::update_life(&mut self.life, shown, shell.iconic());
        w.native.held = next;
        self.native_handle
            .native
            .hold
            .set(w.native.held.active(), false);
        self.native_handle.set_shown(shown);
        self.shared.set_visible(shown);
        self.app.set_live_visible(live);
        self.placement_watch.mark_dirty();
        if !live {
            w.stop_pacing();
            self.app.rt_mut().cancel_timer_frame();
        } else if matches!(action, Action::Undo) {
            self.app.rt_mut().settle_reveal();
            w.request_redraw();
        }
        recovered.map_or(Ok(()), Err)
    }
}
