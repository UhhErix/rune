//! `El::saturate`: the saturation code an image instance carries, and the GPU and CPU boot
//! painters both mixing about Rec. 709 luminance as CSS `filter: saturate()` does.

use crate::el::{El, el};
use crate::pixels::Pixels;
use crate::render::{Gpu, KIND_IMAGE, Offscreen, Renderer, cpu_boot, image_saturation_bits, shader_consts as sc};
use crate::runtime::{Cx, Env, Runtime};

type State = (Pixels, f32, bool);

fn view(s: &State, _: &mut Cx<State>) -> El {
    let e = el().size(4.0, 4.0);
    let e = if s.2 { e.pixels_fit(&s.0, crate::SurfaceFit::Fill) } else { e.pixels(&s.0) };
    e.saturate(s.1)
}

#[test]
fn saturation_bits_sit_above_the_image_flags() {
    assert_eq!(image_saturation_bits(1.0), 0);
    assert_eq!(image_saturation_bits(f32::NAN), 0);
    assert_eq!(image_saturation_bits(0.0) >> sc::IMAGE_SATURATION_SHIFT, 1);
    assert_eq!(image_saturation_bits(0.5) >> sc::IMAGE_SATURATION_SHIFT, 1 + sc::IMAGE_SATURATION_SCALE / 2);
    let all = sc::IMAGE_FLAG_PREMULTIPLIED | sc::IMAGE_FLAG_TINT | sc::IMAGE_FLAG_NEAREST | sc::IMAGE_FLAG_DISPLAY_P3;
    assert_eq!(image_saturation_bits(0.45) & all, 0);
    // The largest code plus every flag is still an integer an f32 holds exactly.
    let top = image_saturation_bits(1.0e9) | all;
    assert_eq!(top as f32 as u32, top);
}

#[test]
fn saturate_rides_the_image_instance_and_survives_layer_opacity() {
    let px = Pixels::new();
    px.set(4, 4, vec![200; 64]);
    let mut rt = Runtime::new((px, 0.25, false), view, (4.0, 4.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let img = rt.instances.iter().find(|i| i.params[1] == KIND_IMAGE).expect("image instance");
    assert_eq!((img.params[2] as u32) >> sc::IMAGE_SATURATION_SHIFT, image_saturation_bits(0.25) >> sc::IMAGE_SATURATION_SHIFT);

    // Folding a single image into its layer's opacity scales `fill` and keeps the flags.
    let inst = *img;
    let mut list = vec![
        crate::render::Instance::begin_layer([0.0, 0.0, 4.0, 4.0], crate::render::NO_CLIP, crate::render::LayerSpec { opacity: 0.5, ..Default::default() }),
        inst,
    ];
    crate::render::end_layer(&mut list, &mut [], &mut Vec::new(), 0, 0);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].params[2], inst.params[2]);
    assert_eq!(list[0].fill[3], inst.fill[3] * 0.5);
}

#[test]
fn gpu_and_cpu_boot_saturate_images_in_shader() {
    // Pure red, pure green, pure blue, mid orange rows, opaque.
    let src: Vec<u8> = [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [220, 120, 40, 255]]
        .iter()
        .flat_map(|c| c.repeat(4))
        .collect();
    let px = Pixels::new();
    px.set(4, 4, src.clone());

    let expected = |rgb: [u8; 3], sat: f32| -> [u8; 3] {
        let f = rgb.map(|c| c as f32 / 255.0);
        let luma = f[0] * 0.2126 + f[1] * 0.7152 + f[2] * 0.0722;
        f.map(|c| ((luma + (c - luma) * sat).clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    let gpu = Gpu::test_headless();

    for (sat, use_fit) in [(1.0, false), (0.0, true), (0.45, true), (1.8, false)] {
        let mut rt = Runtime::new((px.clone(), sat, use_fit), view, (4.0, 4.0), Env::new(true, 1.0));
        rt.set_srgb_blend(true);
        rt.frame(0.0);

        let mut cpu_bgra = vec![0u8; 4 * 4 * 4];
        let scene = cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (4, 4), [0.0, 0.0, 0.0, 1.0]).srgb_blend(true);
        cpu_boot::paint(&scene, &mut cpu_boot::Target::new(&mut cpu_bgra, 4, 4), 1).expect("cpu_boot paints");

        let gpu_bgra = gpu.as_ref().map(|gpu| {
            let format = wgpu::TextureFormat::Bgra8Unorm;
            let mut renderer = Renderer::new(&gpu.device, format);
            renderer.set_srgb_blend(true);
            renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, (4, 4));
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            let target = Offscreen::with_format(&gpu.device, 4, 4, format);
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, [0.0, 0.0, 0.0, 1.0]);
            target.copy(&mut enc);
            renderer.submit(&gpu.queue, enc);
            target.read(&gpu.device)
        });

        for y in 0..4 {
            let off = y * 16;
            let want = expected([src[off], src[off + 1], src[off + 2]], sat);
            let got_cpu = [cpu_bgra[off + 2], cpu_bgra[off + 1], cpu_bgra[off]];
            for ch in 0..3 {
                assert!(got_cpu[ch].abs_diff(want[ch]) <= 2, "sat={sat} row={y} ch={ch} cpu={got_cpu:?} want={want:?}");
            }
            if let Some(gpu_bgra) = &gpu_bgra {
                let got_gpu = [gpu_bgra[off + 2], gpu_bgra[off + 1], gpu_bgra[off]];
                for ch in 0..3 {
                    assert!(got_gpu[ch].abs_diff(want[ch]) <= 2, "sat={sat} row={y} ch={ch} gpu={got_gpu:?} want={want:?}");
                    assert!(got_gpu[ch].abs_diff(got_cpu[ch]) <= 1, "sat={sat} row={y} gpu={got_gpu:?} cpu={got_cpu:?}");
                }
                if sat == 0.0 {
                    assert!(got_gpu[0].abs_diff(got_gpu[1]) <= 1 && got_gpu[1].abs_diff(got_gpu[2]) <= 1, "greyscale: {got_gpu:?}");
                }
            }
        }
    }
    // The source buffer is untouched (no CPU re-encode).
    assert_eq!(px.rgba().as_slice(), src.as_slice());
}
