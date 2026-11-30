//! `El::backdrop_saturate`: the blurred backdrop is saturated before the element's own paint,
//! on the GPU and in the CPU boot painter alike.

use crate::color::Color;
use crate::el::{El, el};
use crate::render::{Gpu, KIND_BACKDROP_BLUR, Offscreen, Renderer, cpu_boot};
use crate::runtime::{Cx, Env, Runtime};

const W: u32 = 64;
const H: u32 = 32;

/// A saturated red field behind a blurred, untinted panel covering its middle.
fn view(s: &f32, _: &mut Cx<f32>) -> El {
    el().size(W as f32, H as f32).fill(Color { r: 0.9, g: 0.1, b: 0.05, a: 1.0 }).child(
        el().absolute(16.0, 4.0).size(32.0, 24.0).backdrop_blur(4.0).backdrop_saturate(*s),
    )
}

fn frame(sat: f32) -> (Runtime<f32>, Vec<u8>, Option<Vec<u8>>) {
    let mut rt = Runtime::new(sat, view, (W as f32, H as f32), Env::new(true, 1.0));
    rt.set_srgb_blend(true);
    rt.frame(0.0);
    let mut cpu = vec![0u8; (W * H * 4) as usize];
    let scene = cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (W, H), [0.0, 0.0, 0.0, 1.0]).srgb_blend(true);
    cpu_boot::paint(&scene, &mut cpu_boot::Target::new(&mut cpu, W, H), 1).expect("cpu_boot paints");
    let gpu = Gpu::test_headless().map(|gpu| {
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut renderer = Renderer::new(&gpu.device, format);
        renderer.set_srgb_blend(true);
        renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, (W, H));
        renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
        let target = Offscreen::with_format(&gpu.device, W, H, format);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.draw(&mut enc, &target.view, [0.0, 0.0, 0.0, 1.0]);
        target.copy(&mut enc);
        renderer.submit(&gpu.queue, enc);
        target.read(&gpu.device)
    });
    (rt, cpu, gpu)
}

/// RGB at `(x, y)` of a BGRA8 image.
fn rgb(px: &[u8], x: u32, y: u32) -> [u8; 3] {
    let at = ((y * W + x) * 4) as usize;
    [px[at + 2], px[at + 1], px[at]]
}

#[test]
fn backdrop_saturate_rides_the_blur_record() {
    let (rt, _, _) = frame(1.7);
    let rec = rt.instances.iter().find(|i| i.params[1] == KIND_BACKDROP_BLUR).expect("blur record");
    assert!((rec.params[2] - 0.7).abs() < 1e-6, "params.z carries saturation - 1: {:?}", rec.params);
    let (rt, _, _) = frame(1.0);
    let rec = rt.instances.iter().find(|i| i.params[1] == KIND_BACKDROP_BLUR).expect("blur record");
    assert_eq!(rec.params[2], 0.0);
}

#[test]
fn gpu_and_cpu_boot_saturate_the_blurred_backdrop() {
    let (_, cpu_plain, gpu_plain) = frame(1.0);
    let (_, cpu_grey, gpu_grey) = frame(0.0);
    // Outside the panel nothing changes; inside, saturation 0 turns the red field grey.
    let outside = rgb(&cpu_plain, 4, 16);
    assert_eq!(rgb(&cpu_grey, 4, 16), outside);
    let plain = rgb(&cpu_plain, 32, 16);
    let grey = rgb(&cpu_grey, 32, 16);
    assert!(plain[0] > plain[1] + 100, "unsaturated backdrop keeps its red: {plain:?}");
    assert!(grey[0].abs_diff(grey[1]) <= 2 && grey[1].abs_diff(grey[2]) <= 2, "saturate(0) is grey: {grey:?}");
    if let (Some(gpu_plain), Some(gpu_grey)) = (gpu_plain, gpu_grey) {
        for (gpu, cpu, label) in [(&gpu_plain, &cpu_plain, "plain"), (&gpu_grey, &cpu_grey, "grey")] {
            for (x, y) in [(4, 16), (24, 12), (32, 16), (40, 20)] {
                let (g, c) = (rgb(gpu, x, y), rgb(cpu, x, y));
                for k in 0..3 {
                    assert!(g[k].abs_diff(c[k]) <= 3, "{label} ({x},{y}): gpu={g:?} cpu={c:?}");
                }
            }
        }
    }
}
