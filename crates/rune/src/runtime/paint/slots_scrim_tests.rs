//! `El::modal_scrim` / `El::modal_scrim_blur`: a full-window dim (and blur) behind the modal.

use crate::color::Color;
use crate::el::{El, col, el};
use crate::render::{KIND_BACKDROP_BLUR, KIND_RECT};
use crate::runtime::{Cx, Env, Runtime};

/// A red room, and a small sheet over it whose scrim is `blur` points of blur under 50% black.
fn view(blur: &f32, _: &mut Cx<f32>) -> El {
    let sheet = col().key("sheet").size(40.0, 30.0).fill(Color::WHITE).modal(true, |_: &mut f32| {});
    let sheet = if *blur > 0.0 { sheet.modal_scrim_blur(Color::BLACK.alpha(0.5), *blur) } else { sheet.modal_scrim(Color::BLACK.alpha(0.5)) };
    el().size(120.0, 80.0).fill(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }).child(el().absolute(40.0, 25.0).child(sheet))
}

fn full_window(rt: &Runtime<f32>, kind: f32) -> Vec<crate::render::Instance> {
    rt.instances.iter().filter(|i| i.params[1] == kind && i.rect == [0.0, 0.0, 120.0, 80.0]).copied().collect()
}

#[test]
fn a_modal_scrim_dims_the_whole_window_ahead_of_the_modal() {
    let mut rt = Runtime::new(0.0f32, view, (120.0, 80.0), Env::new(true, 1.0));
    rt.frame(10.0);
    let rects = full_window(&rt, KIND_RECT);
    // The room's own fill, then the scrim at half black.
    assert!(rects.iter().any(|i| (i.fill[3] - 0.5).abs() < 1e-3 && i.fill[0] == 0.0), "scrim fill: {rects:?}");
    assert!(full_window(&rt, KIND_BACKDROP_BLUR).is_empty(), "no blur asked for");
    let scrim_at = rt.instances.iter().position(|i| i.params[1] == KIND_RECT && i.rect == [0.0, 0.0, 120.0, 80.0] && (i.fill[3] - 0.5).abs() < 1e-3).unwrap();
    let sheet_at = rt.instances.iter().position(|i| i.params[1] == KIND_RECT && i.rect[2] == 40.0 && i.rect[3] == 30.0).expect("the sheet's fill");
    assert!(scrim_at < sheet_at, "the scrim paints under the sheet");
}

#[test]
fn a_blurred_scrim_blurs_the_room_unless_transparency_is_reduced() {
    let mut rt = Runtime::new(12.0f32, view, (120.0, 80.0), Env::new(true, 1.0));
    rt.frame(10.0);
    let blurs = full_window(&rt, KIND_BACKDROP_BLUR);
    assert_eq!(blurs.len(), 1, "one full-window blur record");
    assert_eq!(blurs[0].params[0], 12.0, "sigma in device pixels at 1x");

    let mut rt = Runtime::new(12.0f32, view, (120.0, 80.0), Env::new(true, 1.0));
    rt.set_system_reduced_transparency(true);
    rt.frame(10.0);
    assert!(full_window(&rt, KIND_BACKDROP_BLUR).is_empty(), "Reduce Transparency skips the blur");
    assert!(!full_window(&rt, KIND_RECT).iter().all(|i| i.fill[3] == 1.0), "the dim stays");
}
