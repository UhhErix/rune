//! Video on an element: the player it plays, how it fits, the app's poster image and the
//! player's one-shot `on_ready` / `on_error` callbacks.
use crate::El;
use crate::el::el;

impl El {
    /// Play `video` inside this node: `Fit` letterboxes, `Fill` crops. Frames come from the
    /// display link while it plays; a paused video draws no frames of its own. Audio players
    /// need no element.
    pub fn video(self, video: &crate::Player, fit: crate::SurfaceFit) -> Self {
        self.native_surface(video.surface(), fit)
    }
    /// The [`SurfaceFit`](crate::SurfaceFit) of the video or native surface on this node (`Fit`
    /// letterboxes, `Fill` crops). Nothing without one.
    pub fn video_fit(mut self, fit: crate::SurfaceFit) -> Self {
        if let Some((_, existing)) = &mut self.vis.cold_mut().surface {
            *existing = fit;
        }
        self
    }
    /// An image shown in this node's video while the clip loads, and in place of the neutral
    /// placeholder if it fails ([`Player::set_poster`](crate::Player::set_poster)).
    pub fn video_poster(self, poster: crate::Pixels) -> Self {
        if let Some((surface, _)) = &self.vis.surface
            && let Some(video) = surface.video()
        {
            video.set_poster(surface, Some(poster));
        }
        self
    }
    /// Runs `f` once when this node's video opens ([`Player::on_ready`](crate::Player::on_ready)).
    pub fn on_ready(self, f: impl Fn() + Send + Sync + 'static) -> Self {
        if let Some((surface, _)) = &self.vis.surface
            && let Some(video) = surface.video()
        {
            video.set_on_ready(std::sync::Arc::new(f));
        }
        self
    }
    /// Runs `f` once with the reason if this node's video fails to load or play
    /// ([`Player::on_error`](crate::Player::on_error)).
    pub fn on_error(self, f: impl Fn(&str) + Send + Sync + 'static) -> Self {
        if let Some((surface, _)) = &self.vis.surface
            && let Some(video) = surface.video()
        {
            video.set_on_error(std::sync::Arc::new(f));
        }
        self
    }
}

/// An element playing `src`: a [`Player`](crate::Player), a `&Player`, a local path or an
/// `http(s)://` URL, fitted with `SurfaceFit::Fit`. Chain [`El::video_fit`], [`El::video_poster`],
/// [`El::on_ready`] and [`El::on_error`].
///
/// ```
/// let trailer = rune::video("https://example.com/trailer.mp4").video_fit(rune::SurfaceFit::Fill);
/// # let _ = trailer;
/// ```
pub fn video(src: impl Into<crate::Player>) -> El {
    let player = src.into();
    el().video(&player, crate::SurfaceFit::Fit)
}
