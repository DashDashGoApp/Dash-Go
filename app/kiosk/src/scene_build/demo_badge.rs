//! F7 — DEMO MODE's native presentation: the `#demobadge` pill and the `#calwrap` inset ring.
//!
//! 1.5.26 source (`app/ui/css/dashboard/demo-mode.css`, frozen v1.5.26):
//! * `#demobadge` (`:2-9`): `position:fixed;left:50%;top:10px;transform:translateX(-50%)`,
//!   `z-index:1200;display:none;max-width:min(760px,calc(100vw - 28px));padding:7px 14px;
//!   border-radius:999px;border:1px solid rgba(255,213,138,.55);background:rgba(42,28,6,.92);
//!   color:#ffd58a;font:800 13px/1 var(--sans);letter-spacing:.08em;text-transform:uppercase;
//!   text-align:center;box-shadow:0 8px 24px rgba(0,0,0,.32);pointer-events:none`.
//! * `html.demo-mode #demobadge{display:block;}` (`:10`) and
//!   `html.demo-mode #calwrap{box-shadow:inset 0 2px 0 rgba(255,213,138,.16);}` (`:11`).
//! * `@media (max-width:1100px){#demobadge{font-size:11px;padding:6px 10px;top:6px;}}` (`:12`).
//! The markup is `app/index.html:21`: `<div id="demobadge" role="status">DEMO MODE — Run installer
//! again to reset and configure this dashboard</div>` (UPPERCASED by the CSS `text-transform`; the
//! display list carries the painted uppercase string, so the painter uppercases here).
//!
//! Geometry the capture settles (`fixtures/visual/scenes/demo_1920x1080.json`):
//! `r=[624,10,672.078125,29]` — the box is shrink-to-fit (text + 28 padding + 2 border), 29 px tall
//! (13 line + 14 padding + 2 border), centred by `left:50%` + `translateX(-50%)`. A transformed
//! fixed box is composited on its own layer, so WebKit SNAPS the origin to a whole px (960 - w/2 =
//! 623.9609 paints at 624); the run starts at `x+1+14` with the text centred in the content box.
//! The badge paints LAST (z 1200 over `#pop` 110 / `#applauncher` 120 / `#oauthdisplay` 220): the
//! caller appends its items after every other base-scene item. A surface the native frame composes
//! ON TOP of the base (an open popup/launcher) therefore covers it — 1.5.26 keeps it above; see
//! KNOWN_OPEN in `tests/demo_capture.rs`.
//!
//! With `demo` false [`mount`] returns `None` and touches nothing, so the default dashboard frame
//! stays byte-identical (the geom_prefs fold is unchanged).
use std::sync::Arc;

use crate::render::scene::{Item, Kind};
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::paint::{paint_run_style, wrap_lines};
use crate::layout::calendar::cal_wrap::quantized_width;
use super::{keys::seg, Builder};

/// The shipped markup (`app/index.html:21`).
pub const TEXT: &str = "DEMO MODE \u{2014} Run installer again to reset and configure this dashboard";
/// `font:800 13px/1` + `letter-spacing:.08em` (13 * .08) and the compact `@media` block.
const FS: f64 = 13.0;
const LS: f64 = 1.04;
const FS_COMPACT: f64 = 11.0;
const LS_COMPACT: f64 = 0.88;
const COMPACT_VW: f64 = 1100.0;
/// `padding:7px 14px` / `6px 10px`; `border:1px`; `border-radius:999px`.
const PAD_Y: f64 = 7.0;
const PAD_X: f64 = 14.0;
const PAD_Y_C: f64 = 6.0;
const PAD_X_C: f64 = 10.0;
const BORDER: f64 = 1.0;
const TOP: f64 = 10.0;
const TOP_C: f64 = 6.0;
/// `max-width:min(760px,calc(100vw - 28px))`.
const MAX_W: f64 = 760.0;
const MAX_INSET: f64 = 28.0;
/// Body child #3: `#nightdim[0] #alertbar[1] #alerttab[2] #demobadge[3] #app[4]` (`app/index.html`).
const BADGE_IX: usize = 3;
/// The pill's colours (`:5-9`).
const BG: &str = "rgba(42, 28, 6, 0.92)";
const FG: &str = "rgb(255, 213, 138)";
const BORDER_C: &str = "rgba(255, 213, 138, 0.55)";
const SHADOW: &str = "rgba(0, 0, 0, 0.32) 0px 8px 24px 0px";
/// `html.demo-mode #calwrap{box-shadow:inset 0 2px 0 rgba(255,213,138,.16);}` (`:11`).
const CALWRAP_RING: &str = "rgba(255, 213, 138, 0.16) 0px 2px 0px 0px inset";

/// What the mount painted (the gate reads it back instead of re-deriving geometry).
pub struct DemoPaint {
    /// The pill's box.
    pub badge: [f64; 4],
    /// The first line's box (the run's own rect; `[x, line_top, width, line_h]`).
    pub text: [f64; 4],
    /// The text actually painted (uppercased).
    pub label: String,
    /// True when the `#calwrap` box gained the inset ring.
    pub ring: bool,
}

/// Add the demo presentation to a built dashboard scene. `body` is the base scene's
/// `html…>body[0]` owner prefix (the same seam the alert bar uses); `demo` false is a no-op.
pub fn mount(scene: &mut crate::render::Scene, demo: bool, vw: f64, body: &str, rp: &mut Replay) -> Option<DemoPaint> {
    if !demo {
        return None;
    }
    let ring = add_calwrap_ring(scene);
    let compact = vw <= COMPACT_VW;
    let (fs, ls, px, py, top) = if compact {
        (FS_COMPACT, LS_COMPACT, PAD_X_C, PAD_Y_C, TOP_C)
    } else {
        (FS, LS, PAD_X, PAD_Y, TOP)
    };
    let label = TEXT.to_uppercase();
    let line_h = fs; // `line-height:1`
    // WebKit places every proportional glyph on a WHOLE device px at dashboard sizes (the parity
    // notes' "hinted advance"): the raw `measure` sum is ~8 px short of the captured 642.078 for
    // this 69-char run, and `quantized_width` reproduces the captured pill width exactly.
    let mut m = |t: &str, st: &str, w: u32, px: f32, _l: f32| rp.measure_cached(t, st, w, px, 0.0).width as f64;
    let text_w = quantized_width(&label, "Libre Franklin", 800, fs as f32, ls as f32, &mut m);
    let max_w = MAX_W.min(vw - MAX_INSET);
    let mut lines: Vec<String> = vec![label.clone()];
    if text_w + 2.0 * px + 2.0 * BORDER > max_w {
        // Not witnessed by the @1920 capture (the shipped string fits); the wrap is CSS
        // `white-space:normal` at `max-width`, centred per line.
        let avail = max_w - 2.0 * px - 2.0 * BORDER;
        let mut w_of = |s: &str| {
            let mut m = |t: &str, st: &str, w: u32, px: f32, _l: f32| rp.measure_cached(t, st, w, px, 0.0).width as f64;
            quantized_width(s, "Libre Franklin", 800, fs as f32, ls as f32, &mut m)
        };
        lines = wrap_lines(&label, avail, &mut w_of);
        if lines.is_empty() {
            lines.push(label.clone());
        }
    }
    let content_w = lines
        .iter()
        .map(|l| {
            let mut m = |t: &str, st: &str, w: u32, px: f32, _l: f32| rp.measure_cached(t, st, w, px, 0.0).width as f64;
            quantized_width(l, "Libre Franklin", 800, fs as f32, ls as f32, &mut m)
        })
        .fold(0.0f64, f64::max);
    let w = (content_w + 2.0 * px + 2.0 * BORDER).min(max_w);
    let h = lines.len() as f64 * line_h + 2.0 * py + 2.0 * BORDER;
    // `left:50%` + `translateX(-50%)` on its own compositing layer: WebKit snaps the origin.
    let x = js_round(vw / 2.0 - w / 2.0);
    let root = demo_root(body);
    let key = format!("{root}>{}", seg("div", &[], Some("demobadge"), BADGE_IX));
    let st = box_style();
    let mut b = Builder::new(vw, h);
    b.push_box([x, top, w, h], &st, &key);
    let mut first = [x, top, 0.0, 0.0];
    for (i, line) in lines.iter().enumerate() {
        let lw = {
            let mut m = |t: &str, st: &str, w: u32, px: f32, _l: f32| rp.measure_cached(t, st, w, px, 0.0).width as f64;
            quantized_width(line, "Libre Franklin", 800, fs as f32, ls as f32, &mut m)
        };
        let lx = x + BORDER + px + (content_w - lw) / 2.0; // `text-align:center`
        let ly = top + BORDER + py + i as f64 * line_h;
        let tk = format!("{key}~t{i}");
        let ts = text_style(fs, ls);
        paint_run_style(&mut b, &ts, &tk, [lx, ly, lw.max(1.0), line_h], line_h, line, rp);
        if i == 0 {
            first = [lx, ly, lw, line_h];
        }
    }
    scene.items.extend(b.into_items()); // z 1200: after every other base item
    Some(DemoPaint { badge: [x, top, w, h], text: first, label, ring })
}

/// `Math.round` is half-toward-+inf, not Rust's half-away-from-zero.
fn js_round(v: f64) -> f64 { (v + 0.5).floor() }

/// The `html` segment with the `.demo-mode` class the capture's owner keys carry
/// (`html.profile-lite.demo-mode[0]>body[0]`).
pub fn demo_root(body: &str) -> String {
    let Some(ix) = body.find("html") else { return body.to_string() };
    let rest = &body[ix..];
    let Some(close) = rest.find('>') else { return body.to_string() };
    let html = &rest[..close];
    let mut tag = html.split('[').next().unwrap_or("html").to_string();
    if !tag.contains("demo-mode") {
        tag.push_str(".demo-mode");
    }
    let idx = html.rsplit('[').next().and_then(|s| s.trim_end_matches(']').parse::<usize>().ok()).unwrap_or(0);
    format!("{}{}[{}]{}", &body[..ix], tag, idx, &body[ix + close..])
}

/// Give the `#calwrap` box the demo inset ring by appending the parsed inset shadow 1.5.26's CSS
/// adds to the SAME element (so the painter draws it exactly where WebKit does). Returns true when
/// the wrap box was found and updated.
fn add_calwrap_ring(scene: &mut crate::render::Scene) -> bool {
    let Some(ix) = scene.items.iter().position(|it| {
        it.owner.as_deref().is_some_and(|o| o.ends_with("#calwrap[0]")) && matches!(it.kind, Kind::Box(_))
    }) else {
        return false;
    };
    let old = &scene.items[ix];
    let Kind::Box(bx) = &old.kind else { return false };
    let mut nbx = bx.clone();
    for sh in crate::render::util::parse_shadows(CALWRAP_RING) {
        nbx.shadows.push(crate::render::scene::Shadow { inset: sh.0, c: sh.1, g: sh.2 });
    }
    let mut ni = Item { hash: old.hash, bbox: old.bbox, op: old.op, clip: old.clip, clip_c: None, cy: None, kind: Kind::Box(nbx), xf: old.xf, gop: old.gop, owner: old.owner.clone() };
    // The item's content hash identifies its pixels; the ring changes them, so the key must move.
    ni.hash = old.hash ^ hash_str(CALWRAP_RING);
    scene.items[ix] = Arc::new(ni);
    true
}

fn hash_str(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn box_style() -> PaintStyle {
    let mut st = text_style(FS, LS);
    st.background_color = BG.into();
    st.border_width = [BORDER; 4];
    st.border_style = ["solid".into(), "solid".into(), "solid".into(), "solid".into()];
    st.border_color = [BORDER_C.into(), BORDER_C.into(), BORDER_C.into(), BORDER_C.into()];
    st.border_radius = [999.0; 4];
    st.box_shadow = SHADOW.into();
    st.color = FG.into();
    st.font.text_align = "center".into();
    st
}

fn text_style(fs: f64, ls: f64) -> PaintStyle {
    PaintStyle {
        sig: "div#demobadge".into(),
        tag: "div".into(),
        classes: Vec::new(),
        background_color: "rgba(0, 0, 0, 0)".into(),
        background_image: String::new(),
        color: FG.into(),
        opacity: 1.0,
        border_width: [0.0; 4],
        border_style: [(); 4].map(|_| "none".into()),
        border_color: [String::new(), String::new(), String::new(), String::new()],
        border_radius: [0.0; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: FontStyle {
            family: "Libre Franklin".into(),
            size: fs,
            weight: "800".into(),
            style: "normal".into(),
            letter_spacing: ls,
            line_height: format!("{fs}").into(),
            text_transform: "uppercase".into(),
            text_align: "center".into(),
            white_space: "normal".into(),
            text_overflow: "clip".into(),
        },
        padding: [PAD_Y, PAD_X, PAD_Y, PAD_X],
        visibility: "visible".into(),
        display: "block".into(),
    }
}
