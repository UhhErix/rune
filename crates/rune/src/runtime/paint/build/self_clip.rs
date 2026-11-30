//! A rounded clip over a paint that already has the clip's shape.
//!
//! `El::clip_rounded` clips the element's own paint as well as its descendants. A fill, border,
//! gradient or image whose rect and corner radii are the clip's own already ends at the clip's
//! edge with the same antialiased coverage `c`; multiplying it by the clip's coverage again
//! draws `c²`, which pulls a rounded corner in by about half a pixel and hardens its ramp. Such
//! a paint skips the packed mask: the intersection of two coincident edges is the edge itself.
//! Anything that can reach past the shape (shadows, soft edges) or has another shape keeps it.
use crate::render::{Instance, KIND_DASHED, KIND_GRADIENT, KIND_IMAGE, KIND_RADIAL, KIND_RECT};

/// How far apart, in device pixels, two edges or radii may be and still be the same shape.
const SAME: f32 = 1.0 / 64.0;

/// Whether `inst` covers exactly the rounded rect `mask` (`[x0, y0, x1, y1]`, device px) with
/// `radii` (negative for continuous corners), with a hard antialiased edge, so the mask would
/// only square its edge coverage.
pub(super) fn own_shape_is_mask(inst: &Instance, mask: [f32; 4], radii: [f32; 4]) -> bool {
    let kind = inst.params[1];
    let hard_edged = if kind == KIND_IMAGE {
        true
    } else if kind == KIND_RECT || kind == KIND_GRADIENT || kind == KIND_DASHED || kind == KIND_RADIAL {
        inst.params[2] <= 0.5
    } else {
        false
    };
    if !hard_edged {
        return false;
    }
    let [x, y, w, h] = inst.rect;
    let edges = [x, y, x + w, y + h];
    if (0..4).any(|k| (edges[k] - mask[k]).abs() > SAME) {
        return false;
    }
    let half = (w.min(h) * 0.5).max(0.0);
    (0..4).all(|k| {
        let (a, b) = (inst.radii[k], radii[k]);
        let (ca, cb) = (a.abs().min(half), b.abs().min(half));
        (ca - cb).abs() <= SAME && (ca <= SAME || a.is_sign_negative() == b.is_sign_negative())
    })
}

#[cfg(test)]
#[path = "self_clip_tests.rs"]
mod tests;
