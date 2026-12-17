//! External surfaces under the UI (`ExternalLayer`, `ExternalHostEvent`): a layer replaced by a
//! host, or by another layer, never leaves the old content showing (ported from the Exo fork).
use rune_host::window::win32::video_layer::refresh_external_visual;

/// A fake DirectComposition tree: visuals are numbered in the order they were made.
#[derive(Default)]
struct Tree {
    made: std::cell::RefCell<Vec<usize>>,
    removed: std::cell::RefCell<Vec<u32>>,
}

#[test]
fn replacing_a_layer_with_a_host_retires_its_content_even_at_the_same_rect() {
    let tree = Tree::default();
    let mut kept = None;
    let mut refresh = |layer| {
        refresh_external_visual(
            &mut kept,
            layer,
            |handle| {
                tree.made.borrow_mut().push(handle.unwrap_or_default());
                Ok(tree.made.borrow().len() as u32)
            },
            |old| tree.removed.borrow_mut().push(*old),
        )
    };
    let layer = Some((41, 0x1234));
    assert!(refresh(layer));
    assert!(!refresh(layer), "the same layer keeps its visual");
    assert!(refresh(None), "the host needs its empty slot immediately");
    assert!(!refresh(None), "unchanged geometry keeps the host slot");
    assert_eq!(kept, Some((2, None)));
    assert_eq!(*tree.removed.borrow(), [1]);
    assert_eq!(*tree.made.borrow(), [0x1234, 0]);
}

#[test]
fn failed_external_replacement_commits_removal_once_then_recovers() {
    let layer = Some((42, 0x100));
    let mut kept: Option<(u32, Option<u64>)> = Some((1, None));
    let fail = |_| Err("no surface".to_string());
    assert!(refresh_external_visual(&mut kept, layer, fail, |old| assert_eq!(*old, 1)));
    assert!(kept.is_none());
    assert!(!refresh_external_visual(&mut kept, layer, fail, |_| panic!("removed twice")));
    assert!(refresh_external_visual(&mut kept, layer, |_| Ok(2), |_| panic!("no visual")));
    assert_eq!(kept, Some((2, Some(42))));
}