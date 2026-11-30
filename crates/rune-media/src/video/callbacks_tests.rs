use super::*;
use crate::video::MediaSource;
use std::sync::atomic::{AtomicUsize, Ordering};

fn red_poster() -> Pixels {
    let poster = Pixels::new();
    poster.set(2, 2, [255, 0, 0, 255].repeat(4));
    poster
}

#[test]
fn on_error_runs_once_with_the_reason_and_the_poster_shows() {
    let player = Player::url("https://example.com/missing.mp4");
    let errors = Arc::new(AtomicUsize::new(0));
    let seen = errors.clone();
    let player = player
        .with_on_ready(|| panic!("a failed clip is never ready"))
        .with_on_error(move |reason| {
            assert_eq!(reason, "boom");
            seen.fetch_add(1, Ordering::SeqCst);
        })
        .with_poster(red_poster());
    assert!(player.poster().is_some());
    // Not opened yet: the poster went on the surface in place of the placeholder.
    let frame = player.surface().latest().expect("the poster went on the surface");
    assert_eq!(frame.size, [2, 2]);
    assert_eq!(errors.load(Ordering::SeqCst), 0);

    player.shared.ctl.lock().unwrap().fail("boom".into());
    player.shared.settle(true);
    player.shared.settle(true);
    assert_eq!(errors.load(Ordering::SeqCst), 1, "runs once");

    // The failure is reported once per player: a callback set after that doesn't hear it again.
    let late = Arc::new(AtomicUsize::new(0));
    let seen = late.clone();
    player.on_error(move |_| { seen.fetch_add(1, Ordering::SeqCst); });
    assert_eq!(late.load(Ordering::SeqCst), 0, "the failure was already reported once");
}

#[test]
fn players_come_from_sources_paths_and_urls() {
    let from_str: Player = "https://example.com/clip.mp4".into();
    assert!(matches!(from_str.source(), MediaSource::Url(_)));
    let from_string: Player = String::from("clip.mp4").into();
    assert!(matches!(from_string.source(), MediaSource::File(_)));
    let again: Player = (&from_str).into();
    assert_eq!(again.surface().key(), from_str.surface().key(), "the same player");
}
