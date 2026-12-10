//! Paint records that keep a place in the painter stream for pixels Rune doesn't paint itself:
//! effect slots a compositor fills (`El::effect`) and backdrop blurs (`El::backdrop_blur`).
use super::intersect;
use crate::render::{Instance, KIND_BACKDROP_BLUR, KIND_EFFECT, LayerSpec, NO_CLIP};

#[inline]
fn pack_slot_fallback(effect: &crate::el::effect::EffectSlot, s: f32, sc: f32) -> ([f32; 3], f32) {
    let Some(fb) = effect.fallback else {
        return ([0.0; 3], 0.0);
    };
    let bw = if fb.border_width > 0.0 {
        super::pixel_snap::line_width(fb.border_width * s) * sc
    } else {
        0.0
    };
    Instance::pack_effect_fallback(fb.fill, bw, fb.border_color)
}

/// Pushes the effect slot `effect` tagged `mark` over `rect` with corner `radii`, clipped by
/// `clip` and the packed `fade`, at window scale `s`, element scale `sc` (`k_px = sc * s`),
/// and paint opacity `o`.
/// A compositor paints whatever it likes at a slot, so by default a faded slot gets its own layer
/// that applies the opacity, instead of a factor it could forget. When `effect.applies_opacity`
/// is set, the slot skips that layer and carries `o` in `fill[3]` (`EffectSite::opacity`).
/// Returns the index of the slot when wrapped in an isolated layer.
pub(in crate::runtime) fn push_effect(instances: &mut Vec<Instance>, (effect, mark): (crate::el::effect::EffectSlot, u32),
    (rect, radii, clip, fade): ([f32; 4], [f32; 4], [f32; 4], [u32; 4]), (s, sc): (f32, f32), o: f32, slant: f32) -> Option<usize> {
    let o = o.clamp(0.0, 1.0);
    if effect.applies_opacity && o <= 0.001 {
        return None;
    }
    let k_px = sc * s;
    let (fb_rgb, fb_bw) = pack_slot_fallback(&effect, s, sc);
    let slot = Instance {
        rect,
        radii,
        fill: [fb_rgb[0], fb_rgb[1], fb_rgb[2], if effect.applies_opacity { o } else { 1.0 }],
        border: [(mark & 0xFFFF) as f32, (mark >> 16) as f32, slant, fb_bw],
        params: [if effect.backdrop { 1.0 } else { 0.0 }, KIND_EFFECT, effect.bleed * k_px, k_px],
        uv: effect.data,
        clip,
        fade,
    };
    if o >= 1.0 || effect.applies_opacity {
        instances.push(slot);
        return None;
    }
    let mut marker = Instance::begin_layer(rect, clip, LayerSpec { opacity: o, ..Default::default() });
    marker.fade = fade;
    instances.push(marker);
    instances.push(Instance { clip: NO_CLIP, ..slot });
    instances.push(Instance::end_layer());
    Some(instances.len() - 2)
}

/// Pushes a backdrop effect slot that applies its own opacity (`El::effect_backdrop(true)` and
/// `El::effect_applies_opacity(true)`) ahead of the element's own opacity-only layer, so the
/// compositor samples the backdrop behind the element while applying `o` (`EffectSite::opacity`).
/// Returns the signed corner radius an outer shadow leaves clear over the slot.
pub(in crate::runtime) fn push_backdrop_effect(
    instances: &mut Vec<Instance>,
    (effect, mark): (crate::el::effect::EffectSlot, u32),
    (rect, radii, continuous): ([f32; 4], [f32; 4], bool),
    (clip, fade, fade_origin): ([f32; 4], [f32; 4], [f32; 4]),
    rounded: Option<([f32; 4], [f32; 4])>,
    (s, sc, o, slant): (f32, f32, f32, f32),
) -> f32 {
    let k_px = sc * s;
    let (fb_rgb, fb_bw) = pack_slot_fallback(&effect, s, sc);
    let mut slot = Instance {
        rect,
        radii: if continuous { radii.map(|v| -v) } else { radii },
        fill: [fb_rgb[0], fb_rgb[1], fb_rgb[2], o.clamp(0.0, 1.0)],
        border: [(mark & 0xFFFF) as f32, (mark >> 16) as f32, slant, fb_bw],
        params: [1.0, KIND_EFFECT, effect.bleed * k_px, k_px],
        uv: effect.data,
        clip,
        fade: crate::render::pack_fade(fade, fade_origin, clip),
    };
    if let Some((_, round_radii)) = rounded {
        slot.round_clip_corners(round_radii);
    }
    instances.push(slot);
    let radius = crate::system_material::clamp_radius(radii, rect[2], rect[3]);
    if continuous { -radius } else { radius }
}

/// Pushes a backdrop blur record (`El::backdrop_blur`) of `sigma` points, its result saturated by
/// `saturation` (`El::backdrop_saturate`, carried as `params.z = saturation - 1`), over `rect`
/// with corner `radii` (continuous when `continuous`), cut by `clip`, the soft edges `fade` from
/// `fade_origin` and an ancestor's rounded clip `rounded`, at `k_px` device pixels per point and
/// opacity `o`. Returns the signed corner radius an outer shadow leaves clear over the blur.
pub(in crate::runtime) fn push_backdrop_blur(instances: &mut Vec<Instance>, (sigma, saturation): (f32, f32), (rect, radii, continuous): ([f32; 4], [f32; 4], bool),
    (clip, fade, fade_origin): ([f32; 4], [f32; 4], [f32; 4]), rounded: Option<([f32; 4], [f32; 4])>, k_px: f32, o: f32) -> f32 {
    // One clip rectangle fits the packed ABI: a rounded clip cut by `clip` keeps only the cut.
    let (clip, round) = match rounded {
        Some((mask, radii)) if intersect(clip, mask) == mask => (mask, Some(radii)),
        Some((mask, _)) => (intersect(clip, mask), None),
        None => (clip, None),
    };
    let mut record = Instance {
        rect,
        radii: if continuous { radii.map(|v| -v) } else { radii },
        fill: [0.0, 0.0, 0.0, o],
        border: [0.0; 4],
        params: [sigma * k_px, KIND_BACKDROP_BLUR, saturation - 1.0, k_px],
        uv: [0.0; 4],
        clip,
        fade: crate::render::pack_fade(fade, fade_origin, clip),
    };
    if let Some(radii) = round { super::content::clip::apply_rounded_clip_to_instance(&mut record, radii); }
    instances.push(record);
    let radius = crate::system_material::clamp_radius(radii, rect[2], rect[3]);
    if continuous { -radius } else { radius }
}

/// Pushes a modal's full-window scrim (`El::modal_scrim`): a backdrop blur over `vp` (device
/// pixels) when it asks for one and transparency effects are on, then its colour, both at the
/// modal's opacity `o`, with no clip.
pub(in crate::runtime) fn push_modal_scrim(instances: &mut Vec<Instance>, scrim: crate::el::ModalScrim, vp: [f32; 4], k_px: f32, o: f32, (srgb, reduced_transparency): (bool, bool)) {
    let rect = [vp[0], vp[1], (vp[2] - vp[0]).max(0.0), (vp[3] - vp[1]).max(0.0)];
    if rect[2] <= 0.0 || rect[3] <= 0.0 { return; }
    if scrim.blur > 0.0 && !reduced_transparency {
        instances.push(Instance {
            rect,
            radii: [0.0; 4],
            fill: [0.0, 0.0, 0.0, o],
            border: [0.0; 4],
            params: [scrim.blur * k_px, KIND_BACKDROP_BLUR, 0.0, k_px],
            uv: [0.0; 4],
            clip: NO_CLIP,
            fade: [0; 4],
        });
    }
    if scrim.color.a > 0.0 {
        instances.push(Instance {
            rect,
            radii: [0.0; 4],
            fill: super::blend::premul(scrim.color, o, srgb),
            border: [0.0; 4],
            params: [0.0, crate::render::KIND_RECT, 0.0, o],
            uv: [0.0; 4],
            clip: NO_CLIP,
            fade: [0; 4],
        });
    }
}

#[cfg(test)]
#[path = "slots_scrim_tests.rs"]
mod scrim_tests;
