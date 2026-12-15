//! F3f — the ON-SCREEN KEYBOARD surface, built from the live payload: the `#osk` panel, every
//! `.oskkey` cap, its label run, and the text field the keyboard was opened on (`#__oskprobe`
//! + its `input.oskfield` + the value run), as paint items the renderer already understands.
//!
//! Geometry is NOT re-derived here: [`crate::layout::osk_geom::layout_osk`] (C9) owns the panel,
//! row and key border boxes, and [`crate::layout::osk_rows`] (C8a) owns the row/label/class
//! content, so a label and the cap it sits on cannot drift apart. This module adds what neither
//! of those carries: the paint cascade and the two text placements.
//!
//! ## State (what the keyboard is showing)
//! The state is `showOSKFor`'s entry state (`app/ui/js/shared-osk.js:186-203`, ported as
//! `osk_rows::show_osk_for_state`): a text/date field opens on the letters layer with the
//! one-shot shift LATCHED, so the caps read uppercase and the ACTIONS row's SHIFT key carries
//! `.on` — exactly what the committed capture paints (`Q W E …`, `button.oskkey.wide.on[1]`).
//! `osk_geom` only consumes layer/shift/caps for content, never for box geometry.
//!
//! ## Paint cascade (the computed values, ported from the same bundle order as `osk_geom`)
//! | element | winner |
//! |---|---|
//! | `#osk` surface | `control/theme-weather.css:52-55` `background:var(--ctrl-fill);border-color:var(--ctrl-line)` over `control/messages-osk.css:35-42` (box-shadow `0 -10px 22px rgba(0,0,0,.24)`, `border-radius:var(--ctrl-radius-md)` top only, 1px top border) |
//! | `.oskkey` | `dashboard/control-overlay.css:79-83` `background:rgba(255,255,255,.08);border:1px solid var(--line);border-radius:7px` with `control/messages-osk.css:46-49` overriding `border-color:var(--ctrl-line);border-radius:var(--ctrl-radius-sm)` |
//! | `.oskkey.wide` / `.space` | same cap; `message-scroll-feed.css:58-66` only changes flex/font-size |
//! | `.oskkey.osksubmit` | `control/messages-osk.css:169` `border-color:var(--accent);background:var(--ctrl-accent-bg);color:var(--fg)` |
//! | `.oskkey.on` (SHIFT latched) | `control/consistency.css:14-19` `background:var(--ctrl-accent-bg);border-color:var(--ctrl-accent-border)` |
//!
//! Tokens resolve through the ACTIVE THEME (`visual::theme_ink::OskInk`, F25-5): `--ctrl-fill` /
//! `--ctrl-line` (`control/tokens.css:3-9`, re-declared for the light themes by
//! `control/theme-weather.css:77-85`), the `--ctrl-accent-bg` / `--ctrl-accent-border`
//! `color-mix()` values — which WebKit serialises as `color(srgb …)` and which the painters now
//! take verbatim (`scene_build::parse_color` accepts the form since F25-2) — and the plain
//! `--fg`/`--dim`/`--accent`/`--line` variables. `basic` reproduces the committed captures
//! channel-for-channel.
//!
//! ## Text placement
//! A key is a `<button>`: its content is one anonymous centred line box, so the label's ink box is
//! centred on the cap's CONTENT box (`border 1px` + `padding:0 6px`, `message-scroll-feed.css:56`)
//! — measured as `x = key.x + 7 + (content_w − run_w)/2`, which reproduces the capture's
//! `button.oskkey[6]` glyph pen at 146.5 px exactly. The run keeps the cap's own font-size
//! (`clamp(18px,1.4vw,22px)`; wide `clamp(14px,1.05vw,18px)`) at weight 400 — no CSS rule sets a
//! key weight, and the capture confirms `fw:400` on every label.
//!
//! ## Deliberately not built
//! * `.oskrow` containers — transparent flex rows; they paint nothing (every one is gated
//!   structurally by `tests/layout_osk_geom.rs`).
//! * keys fully outside the viewport — the panel rides the capture frame's `translateX(-50%)`, so
//!   a row's first keys have a negative box and WebKit painted no rect for them; a built rect there
//!   would be a fabricated owner.
//! * `.oskhint` — absent in the letters layer (`osk_tree` returns `hint:null`); its box is gated by
//!   the C9 gate.
//! * `--osk-h` / the host `padding-bottom` it pushes — measured anchors, not painted (`OskHostPush`).
//!
//! Gate: `tests/osk_surface.rs` — every key box the capture paints, at both viewports.
use std::sync::Arc;

use serde_json::Value;

use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::layout::osk_geom::{font_lanes, layout_osk, OskFont, OskGeom, KEY_BORDER, KEY_PAD_X};
use crate::layout::osk_rows::{osk_mode, osk_submit_label, show_osk_for_state};
use crate::layout::sidebar_geom::{clamp_vw, normal_box};
use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::PaintStyle;
use crate::visual::theme_ink::{Ink, OskInk};

use super::keys::seg;
use super::osk_paint::{bare, border_1px, key_style, panel_style};
use super::{Builder, Rect};

/// 1 LayoutUnit in px — the 2.52.6 paint quantum `osk_geom` emits every edge in.
const LU: f64 = 1.0 / 64.0;

/// `#osk` is the body's 19th `div` child in both committed scenes (`div.show#osk[18]`).
const OSK_DIV_IDX: usize = 18;
/// The capture harness appends its synthetic field as the body's 18th `div`
/// (`tools/capture/scenes_boot.js:112-121`, `div#__oskprobe[17]`).
const PROBE_DIV_IDX: usize = 17;

// ---- tokens (F25-5: the ACTIVE THEME's ink — `visual::theme_ink::OskInk`)
/// The CAPTURE HOST's synthetic probe (`tools/capture/scenes_boot.js:789-797`): a `position:fixed`
/// div with an INLINE `background:rgb(20,20,24)` and an `input.oskfield` that no control rule
/// reaches on the dashboard page (the capture records the UA default `rgb(255,255,255)` field with
/// its 2 px `inset rgb(128,128,128)` border). Both are theme-inert by construction: the host is the
/// harness's, not 1.5.26's. They stay literals.
const PROBE_FG: &str = "rgb(232, 232, 234)"; // the box's inherited `--fg`
/// `.oskkey` inline padding, per side (`message-scroll-feed.css:56`).
const KEY_PAD_INLINE: f64 = KEY_PAD_X;

// ---- the synthetic field host (`tools/capture/scenes_boot.js:112-121`, identical at both tiers)
const PROBE: Rect = [24.0, 24.0, 460.0, 40.0];
const PROBE_PAD: f64 = 10.0;
/// The inline-block input sits on the probe's baseline: 1 px of descent below its 19 px box.
const FIELD: Rect = [34.0, 35.0, 168.0, 19.0];
const FIELD_PAD: f64 = 2.0;
const FIELD_INK: Rect = [36.0, 37.0, 164.0, 15.0];
const FIELD_FS: f64 = 13.0;

/// The capture host's synthetic field, plus the input the keyboard is bound to.
fn probe_styles(family: &str) -> (PaintStyle, PaintStyle) {
    let mut boxst = bare("div", &[], family, 16.0, PROBE_FG);
    boxst.background_color = "rgb(20, 20, 24)".into();
    boxst.border_radius = [8.0; 4];
    boxst.padding = [PROBE_PAD; 4];
    let mut input = border_1px(bare("input", &["oskfield", "oskfocus"], "Sans", FIELD_FS, "rgb(0, 0, 0)"), "rgb(128, 128, 128)");
    input.border_width = [FIELD_PAD; 4];
    input.border_style = std::array::from_fn(|_| "inset".into());
    input.background_color = "rgb(255, 255, 255)".into();
    input.border_radius = [5.0; 4];
    (boxst, input)
}

/// The app UI face's `line-height:normal` boxes at the three keyboard lanes — the same recipe
/// `visual/feed_osk.rs` gates the geometry with (T2 `Replay::measure` → `normal_box`).
fn osk_font(vw: f64, rp: &mut Replay, sans: &str) -> OskFont {
    let mut lane = |px: f64| {
        let m = rp.measure_cached("Synthetic Field Text", sans, 400, px as f32, 0.0);
        normal_box(&FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap })
    };
    font_lanes(vw, &mut lane)
}

/// One build of the keyboard surface: the paint items plus what they were built on.
pub struct OskBuild {
    pub items: Vec<Arc<Item>>,
    /// `#osk` panel + row/key/field geometry the build ran on.
    pub geom: OskGeom,
    /// Caps that painted a box (keys fully outside the viewport are skipped).
    pub keys: usize,
    /// Caps that painted a label run.
    pub labels: usize,
    /// Paint features the renderer cannot paint (empty for this surface).
    pub unsupported: Vec<&'static str>,
}

/// The keyboard surface for one payload.
///
/// `payload` is `{pin, field:{value, placeholder, mode?, submit?}}` — the field the keyboard was
/// opened on (`field.value` is what the line above the keys shows; `mode`/`submit` stand for
/// `dataset.oskMode`/`dataset.oskSubmitLabel`, the state `showOSKFor` reads at
/// `app/ui/js/shared-osk.js:8,66-68,186-203`). `body` is the `body[0]` owner key
/// (`html.profile-lite[0]` or `html[0]` — the profile class belongs to the scene, not the keyboard).
pub fn build_osk(payload: &Value, viewport: (f64, f64), body: &str, rp: &mut Replay) -> OskBuild {
    build_osk_themed(payload, viewport, body, "basic", rp)
}

/// The keyboard surface under an explicit theme (`Ink::of(theme)`) — F25-5's seam: every cap, the
/// panel and the placeholder ink come from the active theme's palette, exactly the cascade the
/// module docs tabulate (1.5.26 needs no seam: its rules read `var()` from the global `:root`).
pub fn build_osk_themed(payload: &Value, viewport: (f64, f64), body: &str, theme: &str, rp: &mut Replay) -> OskBuild {
    let osk_ink = Ink::of(theme).osk();
    let (vw, vh) = viewport;
    let (sans, _) = crate::render::fontpresets::preset_stacks("default");
    let font = osk_font(vw, rp, sans);
    let field = payload.get("field").cloned().unwrap_or(Value::Null);
    let str_of = |k: &str| field.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let raw_mode = str_of("mode");
    let raw_submit = str_of("submit");
    let mode = osk_mode(&raw_mode);
    let (layer, shift, caps) = show_osk_for_state(mode);
    let submit = osk_submit_label(&raw_submit);
    let geom = layout_osk(vw, vh, mode, layer, shift, caps, submit, &font);

    let mut b = Builder::new(vw, vh);
    let osk = format!("{body}>{}", seg("div", &["show"], Some("osk"), OSK_DIV_IDX));
    b.push_box(px(geom.panel), &panel_style(sans, &osk_ink), &osk);

    let (keys, labels) = push_keys(&mut b, &geom, &osk, sans, vw, vh, &osk_ink, rp);

    // The field the keyboard was opened on: probe host, the input, and its value (or placeholder).
    let (boxst, inputst) = probe_styles(sans);
    let probe = format!("{body}>{}", seg("div", &[], Some("__oskprobe"), PROBE_DIV_IDX));
    b.push_box(PROBE, &boxst, &probe);
    let input_key = format!("{probe}>{}", seg("input", &["oskfield", "oskfocus"], None, 0));
    b.push_box(FIELD, &inputst, &input_key);
    let (text, ink) = (str_of("value"), str_of("placeholder"));
    let (shown, mut st) = if text.is_empty() { (ink, bare("input", &["oskfield"], sans, FIELD_FS, &osk_ink.dim)) } else { (text, inputst.clone()) };
    st.display = "inline-block".into();
    if !shown.is_empty() {
        b.push_text(FIELD_INK, &shown, &st, rp, &input_key);
    }

    let unsupported = b.unsupported.clone();
    OskBuild { items: b.into_items(), geom, keys, labels, unsupported }
}

/// Every cap the geometry paints, in paint order, under the `#osk` owner `osk`: the `.oskkey` box
/// and its centred label run. Shared by the capture-shaped [`build_osk`] and the LIVE keyboard
/// ([`build_osk_panel`]) so a cap's ink can never differ between the gate and the device.
pub(crate) fn push_keys(b: &mut Builder, geom: &OskGeom, osk: &str, family: &str, vw: f64, vh: f64, ink: &OskInk, rp: &mut Replay) -> (usize, usize) {
    let key_px = clamp_vw(vw, 1.4, 18.0, 22.0);
    let wide_px = clamp_vw(vw, 1.05, 14.0, 18.0);
    let (mut keys, mut labels) = (0usize, 0usize);
    for (ri, row) in geom.rows.iter().enumerate() {
        let row_cls: Vec<&str> = row.cls.split_whitespace().collect();
        let row_key = format!("{osk}>{}", seg("div", &row_cls, None, ri));
        for (ki, k) in row.keys.iter().enumerate() {
            let r = px(k.rect);
            if !visible(r, vw, vh) {
                continue; // WebKit painted no rect for a fully clipped cap; see the module docs
            }
            let classes: Vec<&str> = k.cls.split_whitespace().collect();
            let wide = classes.contains(&"wide");
            let owner = format!("{row_key}>{}", seg("button", &classes, None, ki));
            let st = key_style(family, if wide { wide_px } else { key_px }, wide, classes.contains(&"osksubmit"), classes.contains(&"on"), ink);
            b.push_box(r, &st, &owner);
            keys += 1;
            // `<button>` centres one anonymous line box in its content box; the ink box is that
            // line box, so the run's left edge is the content-box centre minus half the run.
            let m = rp.measure_cached(&k.label, family, 400, st.font.size as f32, 0.0);
            let content_w = r[2] - 2.0 * (KEY_BORDER + KEY_PAD_INLINE);
            let x = r[0] + KEY_BORDER + KEY_PAD_INLINE + (content_w - m.width as f64) / 2.0;
            let gh = (m.ascent + m.descent) as f64;
            b.push_text([x, r[1] + (r[3] - gh) / 2.0, m.width.max(1.0) as f64, gh.max(1.0)], &k.label, &st, rp, &owner);
            labels += 1;
        }
    }
    (keys, labels)
}

/// The LIVE keyboard panel: `#osk` + every cap, for the state `osk_live::OskLive` currently holds.
///
/// Two differences from the capture-shaped [`build_osk`], both deliberate:
/// * the panel is placed by the APP cascade (`panel_app`, `left:50%` + `translateX(-50%)`) — the
///   live kiosk has no capture frame override, and this is the box a tap must be tested against;
/// * no probe field: the field being edited is painted by `kiosk::textfield_paint` inside the
///   owning app's body, where it actually lives.
///
/// The caller APPENDS these items after the app shell's, which is the paint order 1.5.26 gets from
/// `#osk{position:fixed;bottom:0;z-index:10020}` over any app panel (`popups-alerts-maps` bundle).
pub fn build_osk_panel(vw: f64, vh: f64, tree: &Value, body: &str, rp: &mut Replay) -> (Vec<Arc<Item>>, OskGeom) {
    build_osk_panel_themed(vw, vh, tree, body, "basic", rp)
}

/// The LIVE keyboard under an explicit theme — the same paint as [`build_osk_themed`], placed by
/// the app cascade (`panel_app`) and without the capture host's probe field.
pub fn build_osk_panel_themed(vw: f64, vh: f64, tree: &Value, body: &str, theme: &str, rp: &mut Replay) -> (Vec<Arc<Item>>, OskGeom) {
    let osk_ink = Ink::of(theme).osk();
    let (sans, _) = crate::render::fontpresets::preset_stacks("default");
    let font = osk_font(vw, rp, sans);
    let mut geom = crate::layout::osk_geom::layout_osk_from(tree, vw, vh, &font);
    // `layout_osk_from` emits every box in the CAPTURE frame (pinned `left:0` + the cascade's
    // `translateX(-50%)`, so the panel sits at a NEGATIVE x). The live kiosk has no frame override:
    // its `#osk` is `left:50%;translateX(-50%)`, i.e. `panel_app`. Re-base the whole subtree by the
    // difference so the panel and the caps it paints stay one picture — a live keyboard whose keys
    // sat half a viewport from its panel would fail every tap.
    let dx = geom.panel_app.x - geom.panel.x;
    geom.panel = geom.panel_app;
    for r in geom.rows.iter_mut() {
        r.rect.x += dx;
        for k in r.keys.iter_mut() {
            k.rect.x += dx;
        }
    }
    if let Some(h) = geom.hint.as_mut() {
        h.x += dx;
    }
    let mut b = Builder::new(vw, vh);
    let osk = format!("{body}>{}", seg("div", &["show"], Some("osk"), OSK_DIV_IDX));
    b.push_box(px(geom.panel), &panel_style(sans, &osk_ink), &osk);
    push_keys(&mut b, &geom, &osk, sans, vw, vh, &osk_ink, rp);
    (b.into_items(), geom)
}

/// One LIVE cap's screen rect, for a caller's own hit table — the same `px` the panel paints with
/// (`build_osk_panel` re-based the subtree, so this is viewport space).
pub fn key_rect(k: &crate::layout::osk_geom::KeyBox) -> Rect {
    px(k.rect)
}

/// The LIVE `#osk` panel's own screen rect (`build_osk_panel` re-based it onto `panel_app`): a press
/// here is the keyboard's, never the surface's below it.
pub fn panel_rect(geom: &OskGeom) -> Rect {
    px(geom.panel)
}

/// One cap's screen rect for a LIVE keyboard: the hit target of a tap on `#osk`.
pub fn key_at(geom: &OskGeom, x: f64, y: f64) -> Option<&crate::layout::osk_geom::KeyBox> {
    // Panel-wide guard first: a tap outside the panel is the app's, never a key's. (`build_osk_panel`
    // re-based the subtree onto the live panel, so `panel` and the caps share one frame.)
    let p = px(geom.panel);
    if x < p[0] || y < p[1] || x >= p[0] + p[2] || y >= p[1] + p[3] {
        return None;
    }
    geom.rows.iter().flat_map(|r| r.keys.iter()).find(|k| {
        let r = px(k.rect);
        x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
    })
}

/// LayoutUnit rect → CSS px.
fn px(r: crate::layout::launcher::RectL) -> Rect {
    [r.x as f64 * LU, r.y as f64 * LU, r.w as f64 * LU, r.h as f64 * LU]
}

/// Does any part of `r` land in the viewport? (a cap fully past an edge paints nothing)
fn visible(r: Rect, vw: f64, vh: f64) -> bool {
    r[0] + r[2] > 0.0 && r[1] + r[3] > 0.0 && r[0] < vw && r[1] < vh
}
