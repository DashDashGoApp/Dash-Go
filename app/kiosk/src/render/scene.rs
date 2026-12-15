// Scene (plan T1 `scene`): a display list parsed ONCE into typed items, pre-sorted in paint order.
// Every item carries a u64 content hash (its identity for damage/overlay diffing), its painted bounds,
// clip and opacity, plus kind-specific pre-parsed paint data — the frame loop never touches JSON.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use serde_json::Value;
use tiny_skia::{Pixmap, Transform};

use super::util::*;

pub(crate) const W: f32 = 1920.0;
pub(crate) const H: f32 = 1080.0;

/// A parsed display list. Items are shared (`Arc`) so sub-scenes (the base under an overlay) are cheap.
#[derive(Clone)]
pub struct Scene {
    /// raw `bodyBg` (compared verbatim: a page background change damages the whole frame)
    pub(crate) bg_raw: Option<String>,
    pub(crate) bg: [f32; 4],
    /// paint order: stacking-context z-path, then DOM order (stable)
    pub items: Vec<Arc<Item>>,
    /// B12 compositor fades (`scene_build::fades`): painted after every layer blit, never rastered.
    pub(crate) fades: Vec<Arc<Item>>,
}

pub struct Item {
    /// content hash of the source item (all fields): equal hash ⇔ same item
    pub hash: u64,
    /// conservative painted bounds (x0,y0,x1,y1), within the clip (text/box/value) and the screen
    pub bbox: [f32; 4],
    pub(crate) op: f32,
    pub(crate) clip: [f32; 4],
    /// FX26t: a console PAGE item's clip WITHOUT the page's scroll port, in CONTENT space and f64 (`None` for every other item) — what the shift lane re-derives the painted clip from, so a card's own `overflow:hidden` bottom is never mistaken for the port's.
    pub(crate) clip_c: Option<[f64; 4]>,
    /// FX26t: a page item's CONTENT-space y (the build's `r[1]` + `scrollTop`), so a shift re-derives `content - scrollTop` in f64 — a 1-ulp drift is enough to flip a whole run's baseline.
    pub(crate) cy: Option<f64>,
    pub(crate) kind: Kind,
    /// CSS transform of the item's animation group (transform-origin folded in); identity items
    /// paint as if absent, consecutive runs sharing one `xf` + `gop` composite as one group layer.
    pub xf: Transform,
    /// group compositing opacity for the whole group layer (CSS group opacity); 1.0 = opaque,
    /// and identity `xf` ignores it (no group layer exists).
    pub gop: f32,
    /// T3-V2 owner identity key (`owner` field of the display list item): the owner element's
    /// selector path, `~tN` text-run suffix included (tools/capture/scene_dump.js header);
    /// `None` for scenes captured before owner keys existed (they still parse and paint).
    pub owner: Option<String>,
}

impl Item {
    /// The same item with a different opacity — the animated variant (anim module) of a scene
    /// item. The content hash identifies the *source* item (damage/overlay diffing); a fade's
    /// damage comes from the animated items' bboxes, never from a hash diff (see anim::clock).
    pub fn with_op(&self, op: f32) -> Item {
        Item { hash: self.hash, bbox: self.bbox, op, clip: self.clip, clip_c: self.clip_c, cy: self.cy, kind: self.kind.clone(), xf: self.xf, gop: self.gop, owner: self.owner.clone() }
    }
    /// The same item with a different clip rect (scroll layers re-clip to the CONTENT box); a page item loses its content clip and anchor with it — the new clip is the painted truth, not the build's.
    pub(crate) fn with_clip(&self, clip: [f32; 4]) -> Item {
        Item { hash: self.hash, bbox: self.bbox, op: self.op, clip, clip_c: None, cy: None, kind: self.kind.clone(), xf: self.xf, gop: self.gop, owner: self.owner.clone() }
    }
    /// The same item with a different paint colour (text/value items, A09 colour fades); others unchanged.
    pub fn with_color(&self, c: [f32; 4]) -> Item {
        let mut it = Item { hash: self.hash, bbox: self.bbox, op: self.op, clip: self.clip, clip_c: self.clip_c, cy: self.cy, kind: self.kind.clone(), xf: self.xf, gop: self.gop, owner: self.owner.clone() };
        match &mut it.kind {
            Kind::Text(t) => t.c = c,
            Kind::Value(v) => v.c = c,
            _ => {}
        }
        it
    }
    /// The same item with a group transform (canvas-space affine, transform-origin already folded
    /// in — anim::Tfx builds it). Group opacity is unchanged.
    pub fn with_xf(&self, xf: Transform) -> Item {
        Item { hash: self.hash, bbox: self.bbox, op: self.op, clip: self.clip, clip_c: self.clip_c, cy: self.cy, kind: self.kind.clone(), xf, gop: self.gop, owner: self.owner.clone() }
    }
    /// The same item with a group compositing opacity (the group layer is blitted at this alpha).
    pub fn with_gop(&self, gop: f32) -> Item {
        Item { hash: self.hash, bbox: self.bbox, op: self.op, clip: self.clip, clip_c: self.clip_c, cy: self.cy, kind: self.kind.clone(), xf: self.xf, gop, owner: self.owner.clone() }
    }
    /// Current item opacity as parsed from the display list.
    pub fn opacity(&self) -> f32 { self.op }
    /// The SVG source of an svg item (`Kind::Svg`), `None` for every other kind (G3: tests pin
    /// which style table a built scene drew).
    pub fn svg_src(&self) -> Option<&str> {
        match &self.kind {
            Kind::Svg(s) => Some(&s.svg),
            _ => None,
        }
    }
    /// The item's base paint colour (text/value items), as parsed: r, g, b in 0..255, a in 0..1.
    pub fn color(&self) -> Option<[f32; 4]> {
        match &self.kind {
            Kind::Text(t) => Some(t.c),
            Kind::Value(v) => Some(v.c),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Kind {
    Box(BoxItem),
    Text(TextItem),
    Svg(SvgItem),
    Img(ImgItem),
    Value(ValueItem),
    Other,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Shadow { pub inset: bool, pub c: [f32; 4], pub g: [f32; 4] }

#[derive(Clone, Debug)]
pub(crate) struct BoxItem {
    pub r: [f32; 4],
    pub rad: [f32; 4],
    pub shadows: Vec<Shadow>,
    pub bg: [f32; 4],
    /// background-image layers in paint order (CSS lists top first); `None` = unhandled layer.
    /// Each layer carries its AXIS (`render::Grad`): `Axis::Down` is the vertical ramp this engine
    /// has always painted, `Axis::Right` the horizontal one FX26o added.
    pub bgi: Vec<Option<Grad>>,
    pub bw: [f32; 4],
    /// border style is neither `none` nor `hidden`
    pub bs_on: [bool; 4],
    pub bc: [[f32; 4]; 4],
}

#[derive(Clone)]
pub(crate) struct TextItem {
    pub stack: String,
    pub weight: u32,
    pub px: f32,
    pub ls: f32,
    pub c: [f32; 4],
    /// glyph boxes (ch, x, y, w, h) and source char index
    pub glyphs: Vec<(char, f32, f32, f32, f32)>,
    pub idx: Vec<usize>,
    pub has_idx: bool,
    pub src: Option<Vec<char>>,
    /// text-overflow: ellipsis right edge
    pub ell: Option<f32>,
    /// FX26t: the run's SOURCE line-box height + the face's unrounded ascent/descent (0 = a capture), so a shift can re-ask `push_text`'s re-anchor at ITS y (`scene_build::reanchor::line_h`).
    pub lh: f32, pub asc: f32, pub desc: f32,
}

#[derive(Clone)]
pub(crate) struct SvgItem { pub r: [f32; 4], pub svg: String, pub svg_hash: u64 }

#[derive(Clone)]
/// FX109b: `Ok` SHARES the decoded pixmap — a build that places a cached bitmap (the map's tiles,
/// re-placed on every pan frame) no longer deep-copies 256 KiB per tile per build.
pub(crate) enum ImgSrc { NoData, DecodeErr, Ok(std::sync::Arc<Pixmap>) }
#[derive(Clone)]
pub(crate) struct ImgItem { pub r: [f32; 4], pub img: ImgSrc, pub from_ref: bool }

#[derive(Clone)]
pub(crate) struct ValueItem {
    pub r: [f32; 4],
    pub stack: String,
    pub weight: u32,
    pub px: f32,
    pub ls: f32,
    pub c: [f32; 4],
    pub text: Vec<char>,
    pub ta: Option<String>,
}

impl Scene {
    /// Parse a display list `{bodyBg, items:[...]}` (the only place JSON is read).
    pub fn from_json(dl: &Value) -> Scene {
        let mut keyed: Vec<((Vec<(i64, i64)>, i64), Arc<Item>)> = dl["items"].as_array().into_iter().flatten()
            .map(|it| (stack_key(it), Arc::new(Item::from_json(it)))).collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        Scene {
            bg_raw: dl["bodyBg"].as_str().map(str::to_string),
            bg: color(dl["bodyBg"].as_str().unwrap_or("rgb(10,10,13)")),
            items: keyed.into_iter().map(|(_, it)| it).collect(),
            fades: Vec::new(),
        }
    }

    /// Same page background and the same items in the same paint order.
    pub fn same_as(&self, o: &Scene) -> bool { self.bg_raw == o.bg_raw && self.items.len() == o.items.len() && self.items.iter().zip(&o.items).all(|(a, b)| a.hash == b.hash) }

    // `replace_item` (the copying form) and `set_item` (the in-place form the anim driver uses)
    // live in scene_edit.rs — the chunk's 400-line budget is why they are not here.

    /// A scene with the same background and the given items (already in paint order).
    /// The page background as bytes (the scroll tests' "is it blank?" reference colour).
    pub fn bg_bytes(&self) -> [u8; 4] { [self.bg[0] as u8, self.bg[1] as u8, self.bg[2] as u8, 255] }
    pub fn with_items(&self, items: Vec<Arc<Item>>) -> Scene {
        Scene { bg_raw: self.bg_raw.clone(), bg: self.bg, items, fades: self.fades.clone() }
    }

    /// Every distinct font stack currently carried by text/value items, first-seen order (the seed
    /// rewrite callers need to know which `ff` strings a scene holds; items keep their raw stacks,
    /// quote style included, so callers must map exact strings).
    pub fn font_stacks(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for it in &self.items {
            let s = match &it.kind {
                Kind::Text(t) => t.stack.as_str(),
                Kind::Value(v) => v.stack.as_str(),
                _ => continue,
            };
            if !out.contains(&s) { out.push(s); }
        }
        out
    }

    /// The same scene with every text/value item whose font stack equals `old` repainted under
    /// `new` (T2e kiosk seed rewrite for an area font change — simple string mapping; T3 rebuilds
    /// scene text items from layout instead). Rewritten items get a NEW content hash: `runs` is
    /// keyed by hash, so two items differing only in stack must never share a key. Geometry
    /// (`bbox`) is kept — the recorded glyph boxes are the WebKit capture's; a real font change
    /// relayouts, which is T3's job. Items that do not match are shared unchanged (cheap `Arc`).
    pub fn with_stack(&self, old: &str, new: &str) -> Scene {
        if old == new { return self.clone(); }
        let mut changed = false;
        let items: Vec<Arc<Item>> = self.items.iter().map(|it| {
            let cur = match &it.kind { Kind::Text(t) => t.stack.as_str(), Kind::Value(v) => v.stack.as_str(), _ => "" };
            if cur != old { return it.clone(); }
            changed = true;
            let mut item = Item { hash: 0, bbox: it.bbox, op: it.op, clip: it.clip, clip_c: it.clip_c, cy: it.cy, kind: it.kind.clone(), xf: it.xf, gop: it.gop, owner: it.owner.clone() };
            match &mut item.kind {
                Kind::Text(t) => t.stack = new.to_string(),
                Kind::Value(v) => v.stack = new.to_string(),
                _ => {}
            }
            let mut h = DefaultHasher::new();
            it.hash.hash(&mut h);
            new.hash(&mut h);
            item.hash = h.finish();
            Arc::new(item)
        }).collect();
        if !changed { return self.clone(); }
        Scene { bg_raw: self.bg_raw.clone(), bg: self.bg, items, fades: self.fades.clone() }
    }

    /// Apply several `(old, new)` stack rewrites in order (a settings change touches up to four areas at once; see `fontpresets::stack_changes`).
    pub fn with_stacks(&self, pairs: &[(&str, &str)]) -> Scene {
        let mut sc = self.clone();
        for (o, n) in pairs { sc = sc.with_stack(o, n); }
        sc
    }

    /// True if any item carries a non-identity group transform (the overlay fast paths of
    /// `Replay::update` do not apply group compositing, so they must not run for such scenes).
    pub fn has_transform(&self) -> bool { self.items.iter().any(|it| !it.xf.is_identity()) }
}

/// Painted bounds of an item under its group transform (axis-aligned image of `bbox`), padded
/// by 2 px for bilinear sampling taps at the scaled edge. Identity transforms return `bbox`
/// untouched (exact, no pad: those items never enter a group layer).
pub fn mapped_bbox(it: &Item) -> [f32; 4] {
    if it.xf.is_identity() { return it.bbox; }
    let t = &it.xf;
    // Groups composite from a MARGIN-padded layer, so the painted quad is the TRANSFORM of the
    // padded rect — strictly larger than the transform of the bbox (rotated margin corners swing
    // outside it). Inflate before the map, and add an AA ring after: damage must cover every pixel
    // the layer blit can touch, old and new alike.
    let m = super::group::MARGIN as f32;
    let b = [it.bbox[0] - m, it.bbox[1] - m, it.bbox[2] + m, it.bbox[3] + m];
    let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (x, y) in [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])] {
        let (px, py) = (x * t.sx + y * t.kx + t.tx, x * t.ky + y * t.sy + t.ty);
        u = [u[0].min(px), u[1].min(py), u[2].max(px), u[3].max(py)];
    }
    [u[0] - 2.0, u[1] - 2.0, u[2] + 2.0, u[3] + 2.0]
}

/// stacking-context z-path, then DOM order
fn stack_key(it: &Value) -> (Vec<(i64, i64)>, i64) {
    let mut p: Vec<(i64, i64)> = match it["zp"].as_array() {
        Some(a) => a.iter().map(|v| (v.as_i64().unwrap_or(0), 1)).collect(),
        None => { let z = it["z"].as_i64().unwrap_or(0); if z != 0 { vec![(z, 1)] } else { vec![] } }
    };
    p.push((0, it["pos"].as_i64().unwrap_or(0)));
    (p, it["o"].as_i64().unwrap_or(0))
}

/// A JSON value's structural hash is `render::util::hash_value` (FX28); this is the string form.
pub(crate) fn hash_str(s: &str) -> u64 { let mut h = DefaultHasher::new(); s.hash(&mut h); h.finish() }

fn str_of(v: &Value, d: &str) -> String { v.as_str().unwrap_or(d).to_string() }
fn weight_of(v: &Value) -> u32 { v.as_str().and_then(|s| s.parse().ok()).unwrap_or(400) }

impl Item {
    pub(crate) fn from_json(it: &Value) -> Item {
        let mut h = DefaultHasher::new();
        hash_value(it, &mut h);
        let full = [0.0, 0.0, W, H];
        let clip = if it["clip"].is_array() { arr4(&it["clip"]) } else { full };
        let kind = match it["k"].as_str() {
            Some("b") => box_item(it).map_or_else(|| { skip_item("box"); Kind::Other }, Kind::Box),
            Some("t") => text_item(it).map_or_else(|| { skip_item("text"); Kind::Other }, Kind::Text),
            Some("s") => { let svg = str_of(&it["svg"], ""); Kind::Svg(SvgItem { r: arr4(&it["r"]), svg_hash: hash_str(&svg), svg }) }
            Some("i") | Some("c") => Kind::Img(img_item(it)),
            Some("v") => Kind::Value(ValueItem {
                r: arr4(&it["r"]), stack: str_of(&it["ff"], "dejavu sans"), weight: weight_of(&it["fw"]),
                px: f(&it["fs"]), ls: f(&it["ls"]), c: color(it["c"].as_str().unwrap_or("rgb(255,255,255)")),
                text: it["text"].as_str().unwrap_or("").chars().collect(), ta: it["ta"].as_str().map(str::to_string),
            }),
            _ => Kind::Other,
        };
        let mut item = Item { hash: h.finish(), bbox: [0.0; 4], op: f(&it["op"]), clip, clip_c: None, cy: None, kind, xf: Transform::default(), gop: 1.0,
            owner: it["owner"].as_str().map(str::to_string) };
        item.bbox = item.compute_bbox(it);
        item
    }

    fn compute_bbox(&self, it: &Value) -> [f32; 4] {
        let clip = self.clip;
        let mut b = match &self.kind {
            Kind::Text(t) => {
                // glyph boxes; pad for synthetic bold, hinting overshoot and reflow snap
                let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
                let pad = t.px.max(8.0);
                for &(_, x, y, w, h) in &t.glyphs {
                    u = [u[0].min(x - pad), u[1].min(y - pad), u[2].max(x + w + pad), u[3].max(y + h + pad)];
                }
                if u[0] > u[2] { return [0.0; 4]; }
                u
            }
            _ if it["r"].is_array() => {
                let r = arr4(&it["r"]);
                let mut b = [r[0] - 1.0, r[1] - 1.0, r[0] + r[2] + 1.0, r[1] + r[3] + 1.0];
                // outer shadows reach offset + spread + 3σ (blur/2) beyond the box
                for (inset, _, g) in it["sh"].as_str().map(parse_shadows).unwrap_or_default() {
                    if inset { continue; }
                    let reach = g[3] + 1.5 * g[2] + 4.0;
                    b = [b[0].min(b[0] + g[0] - reach), b[1].min(b[1] + g[1] - reach), b[2].max(b[2] + g[0] + reach), b[3].max(b[3] + g[1] + reach)];
                }
                b
            }
            _ => clip,
        };
        // text and boxes are clipped; svg/img blits are not (matches the painters)
        if matches!(it["k"].as_str(), Some("t") | Some("b") | Some("v")) {
            b = [b[0].max(clip[0]), b[1].max(clip[1]), b[2].min(clip[2]), b[3].min(clip[3])];
        }
        [b[0].max(0.0), b[1].max(0.0), b[2].min(W), b[3].min(H)]
    }
}

fn box_item(it: &Value) -> Option<BoxItem> {
    let shadows = it["sh"].as_str().map(parse_shadows).unwrap_or_default().into_iter().map(|(inset, c, g)| Shadow { inset, c, g }).collect();
    let bgi = match it["bgi"].as_str() {
        Some(g) => split_top(g).iter().rev().map(|l| l.trim()).filter(|l| *l != "none").map(gradient_stops).collect(),
        None => vec![],
    };
    // FX28: the four border widths/colours are indexed below; a payload item without them is
    // MALFORMED — skip the item (log once) instead of unwrapping the arrays away.
    let bs: Vec<&str> = it["bs"].as_array()?.iter().filter_map(|v| v.as_str()).collect();
    let bc: Vec<[f32; 4]> = it["bc"].as_array()?.iter().filter_map(|v| v.as_str()).map(color).collect();
    if bs.len() < 4 || bc.len() < 4 { return None; }
    Some(BoxItem {
        r: arr4(&it["r"]), rad: arr4(&it["rad"]), shadows, bg: color(it["bg"].as_str().unwrap_or("")), bgi, bw: arr4(&it["bw"]),
        bs_on: [0, 1, 2, 3].map(|i| bs[i] != "none" && bs[i] != "hidden"),
        bc: [bc[0], bc[1], bc[2], bc[3]],
    })
}

fn text_item(it: &Value) -> Option<TextItem> {
    let g = it["g"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    // FX28: each glyph is `[ch, x, y, w, h(, index)]`; one malformed glyph makes the ITEM
    // malformed (a text run shaped from a missing box would paint in the wrong place).
    let (mut glyphs, mut idx) = (Vec::with_capacity(g.len()), Vec::with_capacity(g.len()));
    for g in g {
        let a = g.as_array()?;
        glyphs.push((a.first()?.as_str()?.chars().next()?, f(a.get(1)?), f(a.get(2)?), f(a.get(3)?), f(a.get(4)?)));
        idx.push(a.get(5).and_then(|v| v.as_u64()).unwrap_or(0) as usize);
    }
    Some(TextItem {
        stack: str_of(&it["ff"], "dejavu sans"), weight: weight_of(&it["fw"]), px: f(&it["fs"]), ls: f(&it["ls"]),
        c: color(it["c"].as_str().unwrap_or("rgb(255,255,255)")),
        glyphs, idx,
        has_idx: it["g"][0].as_array().is_some_and(|a| a.len() > 5),
        src: it["s"].as_str().map(|s| s.chars().collect()),
        ell: it["ell"].as_array().map(|e| f(&e[0])), lh: 0.0, asc: 0.0, desc: 0.0,
    })
}

fn img_item(it: &Value) -> ImgItem {
    let src = it["src"].as_str().unwrap_or("");
    let img = match src.split_once("base64,") {
        None => ImgSrc::NoData,
        Some((_, b64)) => match Pixmap::decode_png(&b64_decode(b64)) { Ok(p) => ImgSrc::Ok(std::sync::Arc::new(p)), Err(_) => ImgSrc::DecodeErr },
    };
    ImgItem { r: arr4(&it["r"]), img, from_ref: it["fromRef"].as_bool() == Some(true) }
}
