//! Held windows (`WindowOptions::held`), ported from the Exo fork's in-crate tests.
use crate::window::held::gate::{Effect, Event, Frame, Step, publish};
use crate::window::held::*;
use crate::{WindowHandle, WindowOptions, WindowPlacement};

#[test]
fn reveal_waits_for_successful_current_size_and_rejects_a_second_waiter() {
    let size = (900, 640);
    let mut gate = Frame::Empty;
    assert!(matches!(
        gate.step(Event::Reveal(1, size, true)),
        Effect::Draw
    ));
    assert!(matches!(
        gate.step(Event::Reveal(2, size, true)),
        Effect::Reject(2)
    ));
    assert!(matches!(gate.step(Event::Present(None)), Effect::Reject(1)));
    assert!(matches!(
        gate.step(Event::Present(Some((300, 200)))),
        Effect::None
    ));
    assert!(matches!(
        gate.step(Event::Reveal(3, size, true)),
        Effect::Draw
    ));
    assert!(matches!(
        gate.step(Event::Present(Some(size))),
        Effect::Release(3)
    ));
    assert!(matches!(
        gate.step(Event::Reveal(4, size, false)),
        Effect::Draw
    ));
    assert!(matches!(
        gate.step(Event::Present(Some(size))),
        Effect::Release(4)
    ));
    assert!(matches!(
        gate.step(Event::Reveal(5, size, true)),
        Effect::Release(5)
    ));
}

#[test]
fn every_failure_rolls_back_before_completion() {
    use Step::*;
    for failure in [Minimize, Hide, RestoreStyle, List, Foreground, Uncloak] {
        let mut steps = vec![];
        let result = publish(failure == Hide, failure == Minimize, true, true, |step| {
            steps.push(step);
            if step == failure { Err(step) } else { Ok(()) }
        });
        assert_eq!(result, Err(failure));
        assert_eq!(steps.pop(), Some(Rollback));
        assert_eq!(steps.pop(), Some(failure));
        assert_eq!(steps.contains(&Uncloak), failure == Foreground);
    }
}

#[test]
fn tray_and_minimized_release_never_activate() {
    use Step::*;
    for (tray, min, focus, expected) in [
        (true, false, true, vec![Hide, RestoreStyle, Uncloak]),
        (
            false,
            true,
            true,
            vec![Minimize, RestoreStyle, List, Uncloak],
        ),
        (false, false, false, vec![RestoreStyle, List, Uncloak]),
        (
            false,
            false,
            true,
            vec![RestoreStyle, List, Uncloak, Foreground],
        ),
    ] {
        let mut steps = vec![];
        publish(tray, min, true, focus, |s| {
            steps.push(s);
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(steps, expected);
    }
}

#[cfg(target_os = "windows")]
#[test]
fn held_options_survive_host_extraction_and_draw_until_released() {
    use crate::window::state::{WakeFacts, WakeWork};
    let p = WindowPlacement {
        position: (-32000, -32000),
        minimized: true,
        maximized: true,
        restore: Some(((-960, 0), (800, 600))),
        ..WindowPlacement::default()
    };
    let options = HeldWindowOptions {
        placement: Some(p),
        visible: false,
        ..Default::default()
    };
    let mut win = WindowOptions::default()
        .visible(false)
        .held(options)
        .unwrap();
    win.apply_pending_extra(
        &mut Default::default(),
        &mut Default::default(),
        &mut Default::default(),
        &mut Default::default(),
        &mut Default::default(),
    );
    assert!(win.visible);
    assert_eq!(win.extra.unwrap().held.as_deref(), Some(&options));
    let mut life = crate::window::Life::Unopened;
    life.show();
    let wake = |life: crate::window::Life, quiet: bool| {
        WakeWork::of(
            WakeFacts {
                window: true,
                changed: !quiet,
                quiet,
                visible: life.shown(),
                covered: life.covered(),
                ..Default::default()
            },
            || false,
        )
    };
    assert_eq!(wake(life, false), WakeWork::Paint);
    assert_eq!(wake(life, true), WakeWork::Nothing);
    assert!(!update_life(&mut life, false, false));
    assert_eq!(wake(life, false), WakeWork::Nothing);
    assert!(!update_life(&mut life, true, true));
    assert!(life.shown());
    assert!(update_life(&mut life, true, false));
    assert!(life.uncovered());
}

#[cfg(not(target_os = "windows"))]
#[test]
fn unsupported_platforms_refuse_holds() {
    assert!(!holds_supported());
    assert!(matches!(
        WindowOptions::default().held(Default::default()),
        Err(RevealError::Unsupported)
    ));
    let window = WindowHandle::new("unsupported");
    window.reveal(false, |r| assert_eq!(r, Err(RevealError::Unsupported)));
    assert!(!window.is_drawing());
}

#[cfg(target_os = "windows")]
#[test]
fn closed_without_dispatcher_completes_once_on_drop_thread() {
    let h = WindowHandle::new("gone");
    h.mark_closed(None);
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        h.retire(move |r| tx.send((r, std::thread::current().id())).unwrap())
    });
    let id = worker.thread().id();
    worker.join().unwrap();
    assert_eq!(rx.try_recv(), Ok((Err(RevealError::Closed), id)));
    assert!(matches!(
        rx.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
}
