use crate::color::Color;
use crate::render::cpu_boot::{self, Scene, Target};
use crate::{El, Env, Pixels, Runtime, SurfaceFit, el};

const BOX: [f32; 4] = [8.0, 8.0, 64.0, 48.0];
const R: f32 = 14.0;

/// The shader's continuous corner (clip.wgsl `sd_continuous`) as pixel coverage for a pixel
/// centre `c` in the box `[x, y, w, h]`, cut by the box's own hard clip rect, which takes the
/// polynomial's slight overshoot where a corner meets its edges.
fn want(c: [f32; 2], b: [f32; 4], r: f32) -> f32 {
    let inside = (c[0] - b[0]).min(b[0] + b[2] - c[0]).min(c[1] - b[1]).min(b[1] + b[3] - c[1]);
    curve(c, b, r).min((inside + 0.5).clamp(0.0, 1.0))
}

fn curve(c: [f32; 2], b: [f32; 4], r: f32) -> f32 {
    let half = [b[2] * 0.5, b[3] * 0.5];
    let p = [c[0] - b[0] - half[0], c[1] - b[1] - half[1]];
    let e = 1.528_664_8 * r;
    let q = [half[0] - p[0].abs(), half[1] - p[1].abs()];
    let v = [e - q[0], e - q[1]];
    let d = if v[0] <= 0.0 || v[1] <= 0.0 {
        (-q[0]).max(-q[1])
    } else {
        let u = v[1].atan2(v[0]) * (4.0 / std::f32::consts::PI) - 1.0;
        let u2 = u * u;
        v[0].hypot(v[1]) - e * (1.146_023 + u2 * (-0.375_731_6 + u2 * (0.307_966 - 0.077_243_54 * u2)))
    };
    (0.5 - d).clamp(0.0, 1.0)
}

fn paint(view: fn(&(), &mut crate::Cx<()>) -> El, scale: f32) -> (Vec<u8>, u32, u32) {
    let (w, h) = ((96.0 * scale) as u32, (72.0 * scale) as u32);
    let mut rt = Runtime::new((), view, (96.0, 72.0), Env { scale, system_dark: true });
    rt.set_srgb_blend(true);
    rt.frame(0.0);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let scene = Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), [0.0, 0.0, 0.0, 1.0]).srgb_blend(true);
    cpu_boot::paint(&scene, &mut Target::new(&mut px, w, h), 1).expect("cpu_boot paints");
    (px, w, h)
}

/// The worst difference between the painted white coverage and one continuous rounded rect.
fn worst_off_curve(view: fn(&(), &mut crate::Cx<()>) -> El, scale: f32) -> f32 {
    let (px, w, h) = paint(view, scale);
    let b = BOX.map(|v| v * scale);
    let mut worst = 0.0f32;
    for y in 0..h {
        for x in 0..w {
            let got = px[((y * w + x) * 4 + 1) as usize] as f32 / 255.0;
            worst = worst.max((got - want([x as f32 + 0.5, y as f32 + 0.5], b, R * scale)).abs());
        }
    }
    worst
}

fn own_fill(_: &(), _: &mut crate::Cx<()>) -> El {
    el().size(96.0, 72.0).child(
        el().absolute(BOX[0], BOX[1]).size(BOX[2], BOX[3]).radius(R).continuous_corners().clip_rounded(R).fill(Color::WHITE),
    )
}

fn own_image(_: &(), _: &mut crate::Cx<()>) -> El {
    thread_local! { static IMG: Pixels = { let p = Pixels::new(); p.set(8, 8, vec![255; 8 * 8 * 4]); p }; }
    IMG.with(|img| {
        el().size(96.0, 72.0).child(
            el().absolute(BOX[0], BOX[1])
                .size(BOX[2], BOX[3])
                .radius(R)
                .continuous_corners()
                .clip_rounded(R)
                .pixels_fit(img, SurfaceFit::Fill),
        )
    })
}

/// A child larger than its rounded parent on every side, with no radius of its own.
fn overflowing_child(_: &(), _: &mut crate::Cx<()>) -> El {
    el().size(96.0, 72.0).child(
        el().absolute(BOX[0], BOX[1])
            .size(BOX[2], BOX[3])
            .radius(R)
            .continuous_corners()
            .clip_rounded(R)
            .child(el().absolute(-6.0, -6.0).size(BOX[2] + 12.0, BOX[3] + 12.0).fill(Color::WHITE)),
    )
}

// An element's own fill or image under its own identical rounded clip is antialiased once:
// coverage `c` along the curve, not `c²`.
#[test]
fn own_paint_under_its_own_rounded_clip_is_antialiased_once() {
    for scale in [1.0, 1.25, 2.0] {
        for (name, view) in [("fill", own_fill as fn(&(), &mut crate::Cx<()>) -> El), ("image", own_image)] {
            let worst = worst_off_curve(view, scale);
            assert!(worst < 0.03, "own {name} at {scale}x is off the continuous corner by {worst}");
        }
    }
}

// The clip still applies to descendants: a child that overflows its parent is cut to the
// parent's rounded rect, with the same single antialiased edge.
#[test]
fn rounded_clip_still_clips_children() {
    for scale in [1.0, 1.25, 2.0] {
        let worst = worst_off_curve(overflowing_child, scale);
        assert!(worst < 0.03, "child at {scale}x is off the parent's rounded clip by {worst}");
        let (px, w, _) = paint(overflowing_child, scale);
        let outside = ((BOX[1] * scale) as u32 - 2) * w + (BOX[0] * scale) as u32 + 20;
        assert_eq!(px[(outside * 4 + 1) as usize], 0, "the child shows above its parent at {scale}x");
    }
}
