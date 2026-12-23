//! Nodes that stay live through an open modal (`El::modal_live`): the pointer reaches them, as
//! with no modal open, while Tab and assistive technology stay inside the modal.
use crate::runtime::types::TreeState;

/// The nodes that a modal's keys name: a node with one of the keys, and every node inside it.
fn named(tree: &TreeState, keys: &[String]) -> Vec<bool> {
    let mut live = vec![false; tree.slot_cap()];
    for (i, n) in tree.walk_nodes() {
        live[i] = n.key.as_deref().is_some_and(|k| keys.iter().any(|x| x == k));
    }
    // A parent can come after its children in the list, so repeat until nothing new is live.
    loop {
        let mut changed = false;
        for (i, _) in tree.walk_nodes() {
            if !live[i] && tree.parent_of(i).is_some_and(|p| live[p]) {
                live[i] = true;
                changed = true;
            }
        }
        if !changed {
            return live;
        }
    }
}

/// The nodes live through the open modals `stack` (slots in `tree`), `None` when none is.
/// A node is live only when every one of them names it, so a dialog open over a menu leaves the
/// menu's bar inert, and a submenu keeps the bar live only if it names it too. Without keys,
/// which is every modal's default, this costs nothing.
#[doc(hidden)] pub fn through(tree: &TreeState, stack: &[usize]) -> Option<Box<[bool]>> {
    let keys = |m: usize| -> &[String] {
        tree.node(m)
            .handlers
            .get()
            .and_then(|h| h.modal.as_ref())
            .map_or(&[], |spec| spec.live.as_slice())
    };
    if stack.is_empty() || stack.iter().any(|&m| keys(m).is_empty()) {
        return None;
    }
    let mut live = vec![true; tree.slot_cap()];
    for &m in stack {
        for (l, own) in live.iter_mut().zip(named(tree, keys(m))) {
            *l &= own;
        }
    }
    live.iter().any(|&l| l).then(|| live.into_boxed_slice())
}
