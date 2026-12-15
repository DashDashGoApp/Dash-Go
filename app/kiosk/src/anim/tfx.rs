// Tfx — the tweenable CSS `<transform>` value (T1 chunk 4). A Tfx is the declared transform list
// `translate(tx,ty) rotate(rot) scale(sx,sy)` (the CSS list order, applied left to right), to be
// interpreted about a transform-origin. Composition matches CSS: the matrix applied to element
// point p is `T(o) · translate · rotate · scale · T(-o) · p` with the origin o at fractions
// (rx, ry) of the item's painted box (CSS default 50% 50%; the chore-wheel pointer uses 50% 0).
//
// Interpolation is component-wise on the list (translate→translate, angle→angle, scale→scale):
// correct for every transform list the 1.5.26 UI animates (all pairs here are same-shape lists,
// so CSS matrix interpolation and component-wise interpolation agree; matrix interpolation of
// mismatched lists would additionally need decomposition — not in this codebase's surface).
use tiny_skia::Transform;

/// A declared CSS transform list about an origin (degrees for `rot`; px for translations).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tfx {
    pub tx: f32,
    pub ty: f32,
    pub rot: f32,
    pub sx: f32,
    pub sy: f32,
}

impl Tfx {
    /// The identity transform (scale 1, everything else 0).
    pub const ID: Tfx = Tfx { tx: 0.0, ty: 0.0, rot: 0.0, sx: 1.0, sy: 1.0 };

    pub fn translate(ty: f32) -> Tfx { Tfx { ty, ..Tfx::ID } }
    pub fn rotate_deg(rot: f32) -> Tfx { Tfx { rot, ..Tfx::ID } }
    pub fn scale(s: f32) -> Tfx { Tfx { sx: s, sy: s, ..Tfx::ID } }

    /// Component-wise lerp (t may exceed 1 only mid-overshoot of an easing; endpoints exact).
    pub fn lerp(a: Tfx, b: Tfx, t: f32) -> Tfx {
        let m = |x: f32, y: f32| x + (y - x) * t;
        Tfx { tx: m(a.tx, b.tx), ty: m(a.ty, b.ty), rot: m(a.rot, b.rot), sx: m(a.sx, b.sx), sy: m(a.sy, b.sy) }
    }

    /// Compose this matrix ON TOP of `under` (CSS parent-above-child painting order: the result
    /// maps p → self(under(p))). Origins are already folded into both matrices.
    pub fn matrix_over(&self, xf_under: Transform, origin: Origin, bbox: [f32; 4]) -> Transform {
        Self::matrix(*self, origin, bbox).pre_concat(xf_under)
    }

    /// The affine matrix: translate→rotate→scale about `origin` of the box `bbox`.
    pub fn matrix(self, origin: Origin, bbox: [f32; 4]) -> Transform {
        let (ox, oy) = origin.point(bbox);
        Transform::from_translate(ox, oy)
            .pre_translate(self.tx, self.ty)
            .pre_rotate(self.rot)
            .pre_scale(self.sx, self.sy)
            .pre_translate(-ox, -oy)
    }
}

/// Where an element's transform-origin sits: fractions (rx, ry) of its painted box (CSS 50% 50%
/// = (0.5, 0.5); the wheel pointer's `transform-origin:50% 0` = (0.5, 0.0)), or an explicit
/// canvas-space point (groups whose members must share ONE matrix — e.g. the label box and its
/// text, whose painted bboxes differ — pass the same absolute point to every member).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// Fractions of the item bbox (CSS percentages of the element box).
    Frac(f32, f32),
    /// An absolute canvas-space point (identical for every member of a group).
    At(f32, f32),
}

impl Origin {
    /// CSS default origin: 50% 50% of the element box.
    pub const CENTER: Origin = Origin::Frac(0.5, 0.5);

    pub fn point(self, bbox: [f32; 4]) -> (f32, f32) {
        match self {
            Origin::Frac(rx, ry) => (bbox[0] + rx * (bbox[2] - bbox[0]), bbox[1] + ry * (bbox[3] - bbox[1])),
            Origin::At(x, y) => (x, y),
        }
    }
}

/// Read the rotation (degrees, CSS clockwise: y-down screen space) of a composed matrix.
/// Only meaningful for similarity matrices (uniform scale + rotation), which is everything here.
pub fn matrix_angle(m: Transform) -> f32 { m.ky.atan2(m.sx).to_degrees() }

/// The uniform scale factor of a composed similarity matrix.
pub fn matrix_scale(m: Transform) -> f32 { m.sx.hypot(m.ky) }

/// The translation part of a composed matrix.
pub fn matrix_translate(m: Transform) -> (f32, f32) { (m.tx, m.ty) }
