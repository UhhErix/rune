use super::*;
use crate::compose::{EffectCompositor, PaintFrame};
use crate::render::CopyRingTarget;
use crate::window::host::draw::quiet_frame_unchanged;
use crate::window::surface::{Presented, damage::Damage};

struct Glass(Rc<Cell<usize>>);

impl EffectCompositor for Glass {
    fn stable_when_unchanged(&self) -> bool {
        true
    }

    fn render(&mut self, f: &mut PaintFrame<'_>) {
        assert!(f.effect_slot(42).is_some());
        self.0.set(self.0.get() + 1);
        f.draw_ui();
    }
}

#[derive(Default)]
struct Scene {
    red: f32,
    payload: f32,
}

fn view(s: &Scene, _: &mut Cx<Scene>) -> El {
    el().w_full()
        .h_full()
        .fill(Color {
            r: s.red,
            g: 0.5,
            b: 0.1,
            a: 1.0,
        })
        .child(
            el().size(20., 20.)
                .effect(42)
                .effect_backdrop(true)
                .effect_data([s.payload, 0., 0., 0.]),
        )
}

#[test]
fn stable_glass_skips_200_wakes_and_redraws_each_changed_input_once() {
    let gpu = Arc::new(Gpu::test_headless_or_noop().expect("headless or noop GPU"));
    let size = (64, 64);
    let calls = Rc::new(Cell::new(0));
    let glass: Box<dyn EffectCompositor> = Box::new(Glass(calls.clone()));
    let mut app = TypedWindowApp::from_app(
        App::new(AppSpec::new("Glass", (64., 64.), Scene::default, view)).effect_compositor(glass),
        Arc::new(|| {}),
    );
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    renderer.attach_gpu(&gpu);
    let target = offscreen_copy_dst(&gpu, size, "stable glass");
    let config = rune_gpu::SurfaceConfiguration {
        usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT,
        format: OFFSCREEN_FORMAT,
        width: size.0,
        height: size.1,
        present_mode: rune_gpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: rune_gpu::CompositeAlphaMode::Opaque,
        view_formats: vec![],
        color_space: Default::default(),
    };
    let mut damage = Damage::default();
    let mut presented = None;
    let mut frames = 0;
    let mut wake = |app: &mut TypedWindowApp<Scene>| {
        let moving = app.rt.frame(0.);
        assert!(app.rt().paint.has_compositor_markers());
        if !quiet_frame_unchanged(
            app,
            presented.as_ref(),
            &config,
            app.rt().srgb_blend(),
            false,
            moving,
            None,
        ) {
            let result = drive_compositor_frame(
                &gpu,
                app,
                &mut renderer,
                &mut damage,
                &target,
                size,
                CopyRingTarget::NonPreserving,
            );
            assert!(result.active);
            frames += 1;
            Presented::record_core(
                &mut presented,
                app.rt(),
                &config,
                app.compositor_draws_own(),
            );
        }
        (frames, calls.get())
    };
    assert_eq!(wake(&mut app), (1, 1));
    for _ in 0..200 {
        assert_eq!(wake(&mut app), (1, 1));
    }
    app.rt.update(|s, tx| {
        s.red = 0.8;
        tx.instant();
    });
    assert_eq!(wake(&mut app), (2, 2));
    assert_eq!(wake(&mut app), (2, 2));
    app.rt.update(|s, tx| {
        s.payload = 7.;
        tx.instant();
    });
    assert_eq!(wake(&mut app), (3, 3));
    assert_eq!(wake(&mut app), (3, 3));
    app.rt_mut().frame.request_compositor_redraw();
    assert_eq!(wake(&mut app), (4, 4));
    app.release_compositor_gpu();
    assert_eq!(
        wake(&mut app),
        (5, 5),
        "released installation reused a stale snapshot"
    );
}

#[test]
#[ignore = "requires a hardware GPU for pixel readback"]
fn same_uv_upload_changes_glass_pixels_and_release_invalidates_snapshot() {
    let gpu = Gpu::test_headless().expect("GPU test explicitly requested without an adapter");
    let gpu = Arc::new(gpu);
    let size = (64, 64);
    let px = crate::Pixels::new();
    px.set(64, 64, [255, 0, 0, 255].repeat(4096));

    let calls = Rc::new(Cell::new(0));
    let mut app = TypedWindowApp::from_app(
        App::new(AppSpec::new(
            "image",
            (64., 64.),
            crate::Pixels::new,
            |s: &crate::Pixels, _| {
                el().size(64., 64.)
                    .pixels(s)
                    .child(el().size(8., 8.).effect(42).effect_backdrop(true))
            },
        ))
        .effect_compositor(Glass(calls.clone())),
        Arc::new(|| {}),
    );
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    renderer.attach_gpu(&gpu);
    let target = offscreen_copy_dst(&gpu, size, "glass pixels").with_readback(&gpu.device);
    let config = rune_gpu::SurfaceConfiguration {
        usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT,
        format: OFFSCREEN_FORMAT,
        width: 64,
        height: 64,
        present_mode: rune_gpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: rune_gpu::CompositeAlphaMode::Opaque,
        view_formats: vec![],
        color_space: Default::default(),
    };
    app.rt.state = px.clone();
    let mut snapshot = None;
    let mut damage = Damage::default();
    let mut wake = |app: &mut TypedWindowApp<crate::Pixels>| {
        let _ = app.rt.frame(0.);
        // Upload adoption may have consumed every dirty rectangle before quiet admission.
        renderer.upload_images(&gpu.device, &gpu.queue, &mut app.rt_mut().images);
        if quiet_frame_unchanged(
            app,
            snapshot.as_ref(),
            &config,
            app.rt().srgb_blend(),
            false,
            false,
            None,
        ) {
            return None;
        }
        drive_compositor_frame(
            &gpu,
            app,
            &mut renderer,
            &mut damage,
            &target,
            size,
            CopyRingTarget::NonPreserving,
        );
        Presented::record_core(&mut snapshot, app.rt(), &config, app.compositor_draws_own());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        target.copy(&mut enc);
        gpu.queue.submit([enc.finish()]);
        let bytes = target.read(&gpu.device);
        Some(bytes[8320..8324].to_vec())
    };
    assert_eq!(wake(&mut app), Some(vec![255, 0, 0, 255]));
    let old = bytemuck::cast_slice::<_, u8>(&app.rt().instances).to_vec();
    px.set(64, 64, [0, 255, 0, 255].repeat(4096));
    app.rt_mut().invalidate();
    let pixels = wake(&mut app);
    assert_eq!(old, bytemuck::cast_slice::<_, u8>(&app.rt().instances));
    assert_eq!(pixels, Some(vec![0, 255, 0, 255]));
    for _ in 0..200 {
        assert!(wake(&mut app).is_none());
    }
    assert_eq!(calls.get(), 2);
    app.release_compositor_gpu();
    assert!(wake(&mut app).is_some());
}
