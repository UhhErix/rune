//! `shader.wgsl` (`base_vs`) draws a slanted box with a quad that follows its lean: the same
//! pixels as its upright quad, from fewer fragments.

use bytemuck::Zeroable as _;

use super::{
    Blend, Gpu, Instance, KIND_IMAGE, KIND_RADIAL, KIND_RECT, NO_CLIP, Offscreen, Renderer, blend_state, dxbc,
    shader_consts, variant,
};

const FORMAT: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Bgra8Unorm;
const LEAN_LIMIT: &str = "if (abs(t) <= 1.0) {";
const MAIN: &str = "@fragment\nfn fs(i: Out) -> @location(0) vec4<f32> {";

fn upright(wgsl: &str) -> String {
    assert_eq!(wgsl.matches(LEAN_LIMIT).count(), 1);
    wgsl.replace(LEAN_LIMIT, "if (abs(t) < 0.0) {")
}

fn counting(wgsl: &str) -> String {
    assert_eq!(wgsl.matches(MAIN).count(), 1);
    wgsl.replace(MAIN, &format!("{MAIN}\n    if (i.params.y > -1.0) {{ return vec4<f32>(1.0 / 255.0, 0.0, 0.0, 0.0); }}"))
}

struct Bench {
    gpu: Gpu,
    renderer: Renderer,
    text: crate::text::TextSystem,
    image: ([f32; 4], f32),
}

impl Bench {
    fn new() -> Option<Self> {
        let gpu = Gpu::test_headless()?;
        crate::gpu::register_wgsl_compiler();
        let (device, queue) = (&gpu.device, &gpu.queue);
        let mut rgba = Vec::with_capacity(64 * 64 * 4);
        for y in 0..64u8 {
            for x in 0..64u8 {
                rgba.extend_from_slice(&[x * 4, y * 4, 255 - x * 3, if (x + y) % 9 == 0 { 170 } else { 255 }]);
            }
        }
        let cache = crate::ImageCache::new(std::sync::Arc::new(|| {}));
        let decoded = cache.rgba(64, 64, rgba);
        decoded.wait().expect("decode image");
        let mut images = crate::pixels::ImageAtlas::default();
        let placed = images.place(decoded.pixels(), [64.0, 64.0]).expect("place image");
        let mut renderer = Renderer::new(device, FORMAT);
        renderer.set_srgb_blend(true);
        renderer.upload_images(device, queue, &mut images);
        renderer.pinned_building.cancel_and_join();
        renderer.pinned = Some(Vec::new());
        let image = (placed.rect.map(|v| v as f32), placed.page as f32);
        let text = crate::text::TextSystem::new(&[], ("Inter", "Inter"));
        Some(Self { gpu, renderer, text, image })
    }

    fn shader(&mut self, wgsl: &str) {
        let device = &self.gpu.device;
        let shader = dxbc::Shaders::one(device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("slant quad test"),
            source: rune_gpu::ShaderSource::Wgsl(wgsl.to_owned().into()),
        }));
        self.renderer.pipeline = Renderer::pipeline_with(
            device,
            &self.renderer.layout,
            &shader,
            FORMAT,
            self.renderer.vertex_entry,
            "slant quad test",
            blend_state(Blend::SourceOver),
        );
    }

    fn draw(&mut self, instances: &[Instance], (w, h): (u32, u32), clear: [f32; 4]) -> Vec<u8> {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        self.renderer.prepare(device, queue, &mut self.text.atlas, instances, (w, h));
        let target = Offscreen::with_format(device, w, h, FORMAT);
        let mut enc = device.create_command_encoder(&Default::default());
        self.renderer.draw(&mut enc, &target.view, clear);
        target.copy(&mut enc);
        self.renderer.submit(queue, enc);
        target.read(device)
    }

    /// Fragments run for `instances`; no pixel may be covered 255 times or more.
    fn fragments(&mut self, instances: &[Instance], size: (u32, u32)) -> u64 {
        let px = self.draw(instances, size, [0.0, 0.0, 0.0, 1.0]);
        px.chunks_exact(4).map(|p| u64::from(p[2])).sum()
    }

    fn rect(rect: [f32; 4], lean: f32) -> Instance {
        Instance {
            rect,
            fill: [0.3, 0.55, 0.8, 0.9],
            params: [0.0, KIND_RECT, 0.0, 1.0],
            uv: [lean, 0.0, 0.0, -1.0],
            clip: NO_CLIP,
            ..Instance::zeroed()
        }
    }

    fn gradient(rect: [f32; 4], lean: f32) -> Instance {
        Instance {
            fill: [0.0, 0.0, 0.0, 0.0],
            border: [0.4, 0.1, 0.05, 0.72],
            params: [0.0, KIND_RADIAL, 0.0, 1.0],
            uv: [0.0, 1.0 / rect[3], 0.0, lean],
            ..Self::rect(rect, lean)
        }
    }

    fn picture(&self, rect: [f32; 4], lean: f32) -> Instance {
        let premultiplied = shader_consts::IMAGE_FLAG_PREMULTIPLIED as f32;
        Instance {
            fill: [0.0, 0.0, 0.0, 0.95],
            border: [rect[0] - 7.0, rect[1] - 3.0, rect[2] + 20.0, rect[3] + 6.0],
            params: [self.image.1, KIND_IMAGE, premultiplied, Instance::image_wrap_param(2.0, lean)],
            uv: self.image.0,
            ..Self::rect(rect, lean)
        }
    }
}

#[test]
fn a_slanted_quad_draws_the_pixels_of_its_upright_quad() {
    let Some(mut bench) = Bench::new() else { return };
    let wgsl = variant::windfoil_wgsl().to_owned();
    let before = upright(&wgsl);
    let size = (240, 200);
    let clips = [
        NO_CLIP,
        [0.0, 0.0, 240.0, 200.0],
        [60.0, 0.0, 240.0, 200.0],
        [0.0, 0.0, 120.5, 200.0],
        [58.25, 40.75, 131.5, 120.25],
        [NO_CLIP[0], 61.3, NO_CLIP[2], 118.6],
    ];
    let mut scenes = Vec::new();
    for scale in [1.0_f32, 1.5] {
        for at in [[30.0, 24.0], [30.37, 24.81]] {
            for lean in [210.0 / 1080.0, -210.0 / 1080.0, 0.7, -0.95, 1.8, 6.0] {
                for radius in [0.0, 12.0, -14.0] {
                    for clip in clips {
                        let rect = [at[0] * scale, at[1] * scale, 104.0 * scale, 92.5 * scale];
                        let plain = Bench::rect(rect, lean);
                        let ring = Instance { border: [1.0, 0.9, 0.2, 1.0], params: [2.0 * scale, KIND_RECT, 0.0, 1.0], ..plain };
                        let feathered = Instance { params: [0.0, KIND_RECT, 5.0 * scale, 1.0], ..plain };
                        for shape in [plain, ring, feathered, Bench::gradient(rect, lean), bench.picture(rect, lean)] {
                            scenes.push(Instance { radii: [radius * scale; 4], clip, ..shape });
                        }
                    }
                }
            }
        }
    }
    // Every seventh of the 2160: 7 shares no factor with a loop above, so each value still comes up.
    let scenes: Vec<_> = scenes.into_iter().step_by(7).collect();
    let clear = [0.1, 0.14, 0.2, 1.0];
    bench.shader(&before);
    let expected: Vec<_> = scenes.iter().map(|i| bench.draw(&[*i], size, clear)).collect();
    bench.shader(&wgsl);
    for (scene, expected) in scenes.iter().zip(&expected) {
        let got = bench.draw(&[*scene], size, clear);
        assert!(got.chunks_exact(4).any(|p| p != &got[..4]), "nothing drawn: {scene:?}");
        let moved = got.chunks_exact(4).zip(expected.chunks_exact(4)).filter(|(a, b)| a != b).count();
        assert_eq!(moved, 0, "pixels changed: {scene:?}");
    }
}

/// The boxes of a full-height strip of leaning pictures: one open, the rest closed, each with a
/// picture and a darker foot, the open one also with a dark side.
fn strip(bench: &Bench, (w, h): (f32, f32)) -> Vec<Instance> {
    let tan = 210.0 / 1080.0;
    let (lean, unit) = (h * tan, h / 1080.0);
    let (closed, open_x) = (207.0 * unit, 44.0 * unit);
    let step = closed + 6.0;
    let open = w * 1939.0 / 1920.0 - open_x - 6.0 - 3.0 * step;
    let clip = [0.0, 0.0, w, h];
    let mut out = Vec::new();
    for offset in -2..=3 {
        let (x, wide) = match offset {
            0 => (open_x, open),
            o if o < 0 => (open_x + o as f32 * step, closed),
            o => (open_x + open + 6.0 + (o - 1) as f32 * step, closed),
        };
        let rect = [x, 0.0, wide + lean, h];
        let foot_h = h * 0.42;
        out.push(Instance { clip, ..bench.picture(rect, tan) });
        if offset == 0 {
            let side = Bench::gradient(rect, tan);
            out.push(Instance { uv: [1.0 / rect[2], 0.0, 0.0, tan], clip, ..side });
        }
        let foot = [x, h - foot_h, wide + foot_h * tan, foot_h];
        out.push(Instance { clip, ..Bench::gradient(foot, tan) });
    }
    out
}

#[test]
fn a_strip_of_slanted_pictures_skips_the_empty_triangles() {
    let Some(mut bench) = Bench::new() else { return };
    let wgsl = variant::windfoil_wgsl().to_owned();
    for (w, h) in [(1920u32, 1080u32), (2560, 1440)] {
        let scene = strip(&bench, (w as f32, h as f32));
        bench.shader(&counting(&upright(&wgsl)));
        let before = bench.fragments(&scene, (w, h));
        bench.shader(&counting(&wgsl));
        let after = bench.fragments(&scene, (w, h));
        let window = u64::from(w) * u64::from(h);
        let saved = before.saturating_sub(after) as f64 / window as f64;
        println!("{w}x{h}: {before} -> {after} fragments, {saved:.3} windows saved");
        assert!(saved >= 0.3, "{w}x{h}: {before} -> {after}, {saved:.3} windows");
    }
}
