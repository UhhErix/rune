//! An app's poster image for a [`Player`] (shown while the clip loads and if it fails) and its
//! one-shot `on_ready` / `on_error` callbacks.

#![forbid(unsafe_code)]

use super::{Player, PlayerState, Shared};
use crate::native_surface::{ByteFrame, ColorInfo, Format, NativeSurface};
use rune_image::Pixels;
use std::sync::Arc;

type ReadyCallback = Arc<dyn Fn() + Send + Sync>;
type ErrorCallback = Arc<dyn Fn(&str) + Send + Sync>;

/// The callbacks a player was given, and which of them already ran (each runs once).
#[derive(Default)]
pub(super) struct Callbacks {
    on_ready: Option<ReadyCallback>,
    on_error: Option<ErrorCallback>,
    ready_fired: bool,
    error_fired: bool,
}

impl Shared {
    /// Sets the poster image, and shows it now while the clip hasn't opened or has failed.
    #[doc(hidden)]
    pub fn set_poster(&self, surface: &NativeSurface, poster: Option<Pixels>) {
        *self.poster.lock().unwrap_or_else(|e| e.into_inner()) = poster.clone();
        if let Some(pixels) = poster {
            let show_now = {
                let c = self.ctl.lock().unwrap_or_else(|e| e.into_inner());
                !c.opened() || c.failed()
            };
            if show_now {
                push_poster(surface, &pixels);
            }
        }
    }

    /// Registers the callback run once when the clip opens.
    #[doc(hidden)]
    pub fn set_on_ready(&self, f: ReadyCallback) {
        self.callbacks.lock().unwrap_or_else(|e| e.into_inner()).on_ready = Some(f);
        self.deliver_callbacks();
    }

    /// Registers the callback run once when loading or playback fails.
    #[doc(hidden)]
    pub fn set_on_error(&self, f: ErrorCallback) {
        self.callbacks.lock().unwrap_or_else(|e| e.into_inner()).on_error = Some(f);
        self.deliver_callbacks();
    }

    /// Runs `on_ready` / `on_error` if their moment came and they haven't run, with no lock held.
    pub(super) fn deliver_callbacks(&self) {
        let (opened, failed) = {
            let c = self.ctl.lock().unwrap_or_else(|e| e.into_inner());
            let failed = match c.state() {
                PlayerState::Failed(msg) => Some(msg),
                _ => None,
            };
            (c.opened() && failed.is_none(), failed)
        };
        let ready = opened
            .then(|| {
                let mut cbs = self.callbacks.lock().unwrap_or_else(|e| e.into_inner());
                let cb = cbs.on_ready.clone().filter(|_| !cbs.ready_fired)?;
                cbs.ready_fired = true;
                Some(cb)
            })
            .flatten();
        if let Some(cb) = ready {
            cb();
        }
        let error = failed.and_then(|msg| {
            let mut cbs = self.callbacks.lock().unwrap_or_else(|e| e.into_inner());
            let cb = cbs.on_error.clone().filter(|_| !cbs.error_fired)?;
            cbs.error_fired = true;
            Some((cb, msg))
        });
        if let Some((cb, msg)) = error {
            cb(&msg);
        }
    }

    /// Shows the poster on `surface` in place of the neutral placeholder; false without one.
    pub(super) fn push_poster_if_any(&self, surface: &NativeSurface) -> bool {
        let poster = self.poster.lock().unwrap_or_else(|e| e.into_inner()).clone();
        poster.as_ref().is_some_and(|p| push_poster(surface, p))
    }
}

/// Pushes `poster` onto `surface` as a BGRA frame; false when it holds no pixels yet.
fn push_poster(surface: &NativeSurface, poster: &Pixels) -> bool {
    let (w, h, mut rgba) = poster.to_rgba8();
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return false;
    }
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let frame = ByteFrame { width: w, height: h, format: Format::Bgra, color: ColorInfo::default(), planes: [rgba, Vec::new()] };
    surface.push_bytes(frame, u64::MAX - 1).is_ok()
}

impl Player {
    /// An image shown on the player's surface while the clip loads, and in place of the neutral
    /// placeholder if loading or playback fails. `None` clears it.
    pub fn set_poster(&self, poster: Option<Pixels>) {
        self.shared.set_poster(&self.surface, poster);
    }

    /// Builder form of [`Player::set_poster`].
    pub fn with_poster(self, poster: Pixels) -> Self {
        self.set_poster(Some(poster));
        self
    }

    /// The poster image [`Player::set_poster`] set, if any.
    pub fn poster(&self) -> Option<Pixels> {
        self.shared.poster.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Runs `f` once when the clip opens (at once if it already has).
    pub fn on_ready(&self, f: impl Fn() + Send + Sync + 'static) {
        self.shared.set_on_ready(Arc::new(f));
    }

    /// Builder form of [`Player::on_ready`].
    pub fn with_on_ready(self, f: impl Fn() + Send + Sync + 'static) -> Self {
        self.on_ready(f);
        self
    }

    /// Runs `f` once with the reason if loading or playback fails (at once if it already has),
    /// while the surface shows the poster, if one is set.
    pub fn on_error(&self, f: impl Fn(&str) + Send + Sync + 'static) {
        self.shared.set_on_error(Arc::new(f));
    }

    /// Builder form of [`Player::on_error`].
    pub fn with_on_error(self, f: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.on_error(f);
        self
    }
}

impl From<&Player> for Player {
    fn from(player: &Player) -> Self {
        player.clone()
    }
}

impl From<super::MediaSource> for Player {
    fn from(source: super::MediaSource) -> Self {
        Player::new(source)
    }
}

impl From<&str> for Player {
    fn from(src: &str) -> Self {
        Player::new(super::MediaSource::from(src))
    }
}

impl From<String> for Player {
    fn from(src: String) -> Self {
        Player::new(super::MediaSource::from(src))
    }
}

#[cfg(test)]
#[path = "callbacks_tests.rs"]
mod tests;
