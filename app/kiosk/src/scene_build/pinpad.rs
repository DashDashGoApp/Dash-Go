//! F10 — the PEOPLE / CONTROL PIN KEYPAD surface: the numeric pad `openPINField` opens
//! (`app/ui/js/control-people.js:93-101` → `control-people-pin-keypad.js`), ported as paint items.
//!
//! ## What 1.5.26 builds, and the CSS that wins
//! The pad is a body-level fixed overlay, not a Control page: `#people-inbox-pin-keypad{position:
//! fixed;inset:0;z-index:10050;display:none;place-items:center;box-sizing:border-box;
//! padding:clamp(12px,3vw,28px);background:rgba(0,0,0,.64)}` + `.show{display:grid}`
//! (`control/people-pin-keypad.css:4-5`). Inside it one `section.people-pin-keypad-panel`:
//! `width:min(100%,390px);display:grid;gap:12px;padding:clamp(16px,3vw,24px);border:1px solid
//! var(--line);border-radius:18px;background:var(--card);color:var(--fg);
//! box-shadow:0 20px 50px rgba(0,0,0,.42)` (`:6`), then title / detail / display / notice / grid /
//! actions as its six grid rows.
//!
//! Paint cascade per element (the two stylesheets load in this order — `dashboard.css` in the head
//! at `index.html:8`, `control-layout.css` appended by `ensureControlStyles()`, so the control
//! sheet wins an equal-specificity tie):
//! * `.cbtn` — `dashboard/control-overlay.css:48-52` `background:rgba(255,255,255,0.07);
//!   border:1px solid var(--line);color:var(--fg);border-radius:9px;padding:12px 16px;
//!   font:17px var(--sans);min-height:48px` — then `control-status-maintenance.css:14` (later in
//!   the SAME dashboard bundle) re-declares `border-radius:10px` and
//!   `display:inline-flex;align-items:center;justify-content:center;gap:6px`. So a key is a
//!   CENTRED inline-flex box with radius 10 and 12/16 px padding.
//! * `.people-pin-keypad-grid .cbtn` — `people-pin-keypad.css:13` `min-height:58px;font-size:22px;
//!   font-weight:850` (`:20` drops the height to 54 px under `@media(max-width:760px)`);
//!   `.people-pin-keypad-small` `:14` `font-size:15px`.
//! * display — `:11` `min-height:64px;display:flex;align-items:center;justify-content:center;
//!   border:1px solid var(--line);border-radius:14px;background:var(--panel);
//!   font:900 30px var(--mono);letter-spacing:.2em` (1.5.26's `--mono` quantises to whole-px
//!   advances; `Builder::push_text` re-anchors a uniform-pitch run exactly the same way).
//! * title `:9` `21px/1.2 900`, detail `:10` `margin-top:-5px;14px/1.38 var(--dim)`, notice `:12`
//!   `min-height:1.25em;13px/1.35 750;text-align:center`.
//!
//! ## Quirks recorded
//! * **`var(--warn)` is UNDEFINED in 1.5.26.** Neither `dashboard/base.css` nor the theme runtime
//!   sets `--warn` (only `--sun`/`--pay` exist), so `color:var(--warn)` on the notice is an invalid
//!   declaration at computed-value time and the notice inherits the panel's `color` (`--fg`). The
//!   notice is therefore painted in the ordinary foreground colour, NOT amber — a port that
//!   "fixes" this would repaint every warning.
//! * There is no shake/animation on a wrong PIN anywhere in 1.5.26: the pad clears the value and
//!   sets a plain notice (`control-location-lock.js:325-328`), so only resting frames exist to
//!   capture.
//! * The dots run is `"•".repeat(n)`, or the em dash `"—"` at zero digits (`:69`).
//!
//! Witness: `fixtures/visual/scenes/pinpad_<WxH>.json` — the REAL 1.5.26 pad opened through
//! `peopleOpenInboxPINKeypad` with the People page's own copy, two digits entered and the
//! "Enter 4–8 digits, or tap Cancel." notice shown (`wk_scenes.py` unit `pinpad`).
//! Gate: `tests/pinpad_surface.rs` (boxes <= 1 px, glyph placement <= 1.5 px).
use std::sync::Arc;

use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use crate::layout::calendar::cal_wrap::quantized_width;

use super::app_theme::Colors;
use super::keys::seg;
use super::paint::paint_run_style;
use super::{Builder, Rect};

/// Which pad 1.5.26 shows. The People pad (`openPINField`) carries a backspace key and a
/// Cancel/OK action row; the Control unlock pad (`#ctrlpin`, `control-overlay.css:110-113`) is the
/// same 3-column numeric grid in the order 1–9, Clear, 0, OK with no backspace and no cancel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadKind {
    People,
    Control,
}

impl PadKind {
    /// The twelve grid labels, in DOM order (`control-people-pin-keypad.js:96-104`;
    /// `control-location-lock.js:326-330` for Control).
    pub fn keys(self) -> [&'static str; 12] {
        match self {
            PadKind::People => ["1", "2", "3", "4", "5", "6", "7", "8", "9", "Clear", "0", "\u{232b}"],
            PadKind::Control => ["1", "2", "3", "4", "5", "6", "7", "8", "9", "Clear", "0", "OK"],
        }
    }
}

/// The literal tones with no theme variable: the `.cbtn` fill (`dashboard/control-overlay.css:48`)
/// and the pad's own scrim/shadow (`people-pin-keypad.css:4,6`).
const KEY_FILL: &str = "rgba(255, 255, 255, 0.07)";
const SCRIM: &str = "rgba(0, 0, 0, 0.64)";
const PANEL_SHADOW: &str = "rgba(0, 0, 0, 0.42) 0px 20px 50px 0px";

const PANEL_MAX_W: f64 = 390.0;
const GAP: f64 = 12.0;
const GRID_GAP: f64 = 9.0;
const KEY_H: f64 = 58.0;
const KEY_H_NARROW: f64 = 54.0;
const ACTION_H: f64 = 52.0;
const DISPLAY_H: f64 = 64.0;
/// `.cbtn` padding is `12px 16px`; only the inline padding enters a centred run's x.
const KEY_PAD_X: f64 = 16.0;
/// `#people-inbox-pin-keypad` is body's 17th `div` child in the captured scene
/// (`div.people-pin-keypad.show#people-inbox-pin-keypad[17]`); the pad is appended after the
/// dashboard's own overlays, so the index moves only if the page's DOM shape changes.
pub const ROOT_DIV_IDX: usize = 17;

fn clamp(lo: f64, pct: f64, hi: f64, vw: f64) -> f64 {
    (vw * pct / 100.0).clamp(lo, hi)
}

/// `fr` track sizing: the share loop in f64 with a carried leftover, each track truncated to
/// 1/64 px (WebKit's `GridTrackSizingAlgorithm`, see the skill's geometry rules). The remainder
/// lands on the last track.
pub fn fr_tracks(total: f64, n: usize) -> Vec<f64> {
    let share = total / n as f64;
    let mut left = 0.0f64;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let f = share + left;
        let t = (f * 64.0).trunc() / 64.0;
        left = (f - t).max(0.0);
        out.push(t);
    }
    out
}

/// The pad's box geometry for one viewport: every rect the builder paints.
#[derive(Clone, Debug)]
pub struct PinLayout {
    pub root: Rect,
    pub panel: Rect,
    pub title: Rect,
    pub detail: Rect,
    pub display: Rect,
    pub notice: Rect,
    pub keys: Vec<(Rect, &'static str)>,
    pub actions: Vec<(Rect, &'static str)>,
    pub narrow: bool,
}

/// One key's label run inside its centred inline-flex box: `border 1 + padding 16` on each side,
/// then the run centred in what is left.
fn key_run(k: Rect, run_w: f64) -> Rect {
    let content = k[2] - 2.0 - 2.0 * KEY_PAD_X;
    [k[0] + 1.0 + KEY_PAD_X + (content - run_w).max(0.0) / 2.0, k[1], run_w.max(1.0), k[3]]
}

/// Lay the pad out for `kind` at `(vw, vh)`.
pub fn layout(vw: f64, vh: f64, kind: PadKind) -> PinLayout {
    let narrow = vw <= 760.0;
    let root_pad = if narrow { 10.0 } else { clamp(12.0, 3.0, 28.0, vw) };
    let panel_w = PANEL_MAX_W.min(vw - 2.0 * root_pad);
    let pad = clamp(16.0, 3.0, 24.0, vw);
    let inner_w = panel_w - 2.0 - 2.0 * pad;
    let title_lh = (21.0f64 * 1.2).floor(); // explicit line-height floors to whole px
    let detail_lh = (14.0f64 * 1.38).floor();
    let detail_h = detail_lh - 5.0; // `margin-top:-5px` shrinks the auto track by 5
    let notice_lh = (13.0f64 * 1.35).floor();
    let notice_h = notice_lh.max(1.25 * 13.0); // `min-height:1.25em`
    let key_h = if narrow { KEY_H_NARROW } else { KEY_H };
    let grid_h = 4.0 * key_h + 3.0 * GRID_GAP;
    let actions_h = if kind == PadKind::People { ACTION_H } else { 0.0 };
    let rows = if kind == PadKind::People { 6.0 } else { 5.0 };
    let content_h = title_lh + detail_h + DISPLAY_H + notice_h + grid_h + actions_h + (rows - 1.0) * GAP;
    let panel_h = content_h + 2.0 + 2.0 * pad;
    let panel_x = (vw - panel_w) / 2.0;
    let panel_y = if narrow { vh - root_pad - panel_h } else { (vh - panel_h) / 2.0 };
    let panel = [panel_x, panel_y, panel_w, panel_h];

    let x = panel_x + 1.0 + pad;
    let mut y = panel_y + 1.0 + pad;
    let title = [x, y, inner_w, title_lh];
    y += title_lh + GAP;
    // The detail row's box rides 5 px ABOVE the track (negative margin), so its run is 5 px high.
    let detail = [x, y - 5.0, inner_w, detail_lh];
    y += detail_h + GAP;
    let display = [x, y, inner_w, DISPLAY_H];
    y += DISPLAY_H + GAP;
    let notice = [x, y, inner_w, notice_h];
    y += notice_h + GAP;

    let cols = fr_tracks(inner_w - 2.0 * GRID_GAP, 3);
    let mut keys = Vec::with_capacity(12);
    for (i, label) in kind.keys().iter().enumerate() {
        let row = i / 3;
        let col = i % 3;
        let kx = x + cols[..col].iter().sum::<f64>() + col as f64 * GRID_GAP;
        let ky = y + row as f64 * (key_h + GRID_GAP);
        keys.push(([kx, ky, cols[col], key_h], *label));
    }
    y += grid_h + GAP;

    let mut actions = Vec::new();
    if kind == PadKind::People {
        let acols = fr_tracks(inner_w - GRID_GAP, 2);
        actions.push(([x, y, acols[0], ACTION_H], "Cancel"));
        actions.push(([x + acols[0] + GRID_GAP, y, acols[1], ACTION_H], "OK"));
    }
    PinLayout { root: [0.0, 0.0, vw, vh], panel, title, detail, display, notice, keys, actions, narrow }
}

/// Everything the builder paints, plus the keys and runs the capture gate matches by owner.
pub struct PinPadBuild {
    pub items: Vec<Arc<Item>>,
    pub layout: PinLayout,
    pub keys: Vec<String>,
    /// `(owner key, first glyph x, first glyph y, text)` per text run — the numbers AND the string
    /// the captured display list carries, so the gate scores placement and content, not just the box.
    pub runs: Vec<(String, f64, f64, String)>,
    pub unsupported: Vec<&'static str>,
}

/// What the pad shows: identity (which pad) plus the six pieces of copy its rows carry.
pub struct PinPadSpec<'a> {
    pub kind: PadKind,
    pub title: &'a str,
    pub detail: &'a str,
    /// Digits entered (painted masked); empty paints the em dash.
    pub value: &'a str,
    pub notice: &'a str,
    /// `#people-inbox-pin-keypad`'s same-tag sibling index (body's div children).
    pub root_idx: usize,
    /// `lite` puts `html.profile-lite[0]` in the owner key, like every other builder.
    pub profile: &'a str,
}

fn font(family: &str, size: f64, weight: &str, ls: f64) -> FontStyle {
    FontStyle {
        family: family.to_string(),
        size,
        weight: weight.to_string(),
        style: "normal".into(),
        letter_spacing: ls,
        line_height: "normal".into(),
        text_transform: "none".into(),
        text_align: "start".into(),
        white_space: "normal".into(),
        text_overflow: "clip".into(),
    }
}

fn style(tag: &str, classes: &[&str], bg: &str, bw: f64, radius: f64, shadow: &str, color: &str, bc: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: tag.to_string(),
        classes: classes.iter().map(|c| c.to_string()).collect(),
        background_color: bg.to_string(),
        background_image: String::new(),
        color: color.to_string(),
        opacity: 1.0,
        border_width: [bw; 4],
        border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| bc.to_string()),
        border_radius: [radius; 4],
        box_shadow: shadow.to_string(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f,
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// One run on a line box, recording its first glyph (appshell's `put`).
fn put(b: &mut Builder, runs: &mut Vec<(String, f64, f64, String)>, rp: &mut Replay, s: &PaintStyle, key: &str, r: Rect, line_h: f64, text: &str) {
    let w = s.font.weight.parse::<u32>().unwrap_or(400);
    let m = rp.measure_cached(text, &s.font.family, w, s.font.size as f32, s.font.letter_spacing as f32);
    let gh = (m.ascent + m.descent) as f64;
    runs.push((key.to_string(), r[0], r[1] + (line_h - gh) / 2.0, text.to_string()));
    paint_run_style(b, s, key, r, line_h, text, rp);
}

/// The masked value 1.5.26's `draw()` paints (`control-people-pin-keypad.js:69`).
pub fn masked(value: &str) -> String {
    if value.is_empty() { "\u{2014}".to_string() } else { "\u{2022}".repeat(value.chars().count()) }
}

/// Build the pad for `spec`. Pure: layout runs off the viewport, paint off the CSS above.
pub fn build(spec: &PinPadSpec, vp: (f64, f64), rp: &mut Replay) -> PinPadBuild {
    build_themed(spec, vp, "basic", rp)
}

/// [`build`] painting the ACTIVE theme (`people-pin-keypad.css` panel/display/text are `var(--)`).
pub fn build_themed(spec: &PinPadSpec, vp: (f64, f64), theme: &str, rp: &mut Replay) -> PinPadBuild {
    let c = Colors::of(theme); let C = c.strs();
    let (vw, vh) = vp;
    let l = layout(vw, vh, spec.kind);
    let mut b = Builder::new(vw, vh);
    let html = crate::tier::root_class(&spec.profile);
    let root_key = format!("{html}>body[0]>{}", seg("div", &["people-pin-keypad", "show"], Some("people-inbox-pin-keypad"), spec.root_idx));
    let panel_key = format!("{root_key}>{}", seg("section", &["people-pin-keypad-panel"], None, 0));
    let mut keys = vec![root_key.clone(), panel_key.clone()];
    let mut runs: Vec<(String, f64, f64, String)> = Vec::new();

    b.push_box(l.root, &style("div", &["people-pin-keypad", "show"], SCRIM, 0.0, 0.0, "", C.fg, C.line, font("Libre Franklin", 16.0, "400", 0.0)), &root_key);
    b.push_box(l.panel, &style("section", &["people-pin-keypad-panel"], C.card, 1.0, 18.0, PANEL_SHADOW, C.fg, C.line, font("Libre Franklin", 16.0, "400", 0.0)), &panel_key);
    b.push_clip(l.panel);

    let title_key = format!("{panel_key}>{}~t0", seg("div", &["people-pin-keypad-title"], None, 0));
    put(&mut b, &mut runs, rp, &style("div", &["people-pin-keypad-title"], "transparent", 0.0, 0.0, "", C.fg, C.line, font("Libre Franklin", 21.0, "900", 0.0)), &title_key, l.title, l.title[3], spec.title);
    keys.push(title_key);

    let detail_key = format!("{panel_key}>{}~t0", seg("div", &["people-pin-keypad-detail"], None, 1));
    put(&mut b, &mut runs, rp, &style("div", &["people-pin-keypad-detail"], "transparent", 0.0, 0.0, "", C.dim, C.line, font("Libre Franklin", 14.0, "400", 0.0)), &detail_key, l.detail, l.detail[3], spec.detail);
    keys.push(detail_key);

    let display_key = format!("{panel_key}>{}", seg("div", &["people-pin-keypad-display"], None, 2));
    b.push_box(l.display, &style("div", &["people-pin-keypad-display"], C.panel, 1.0, 14.0, "", C.fg, C.line, font("DM Mono", 30.0, "900", 6.0)), &display_key);
    keys.push(display_key.clone());
    let dots = masked(spec.value);
    let m = rp.measure_cached(&dots, "DM Mono", 900, 30.0, 6.0);
    let dx = l.display[0] + 1.0 + (l.display[2] - 2.0 - m.width as f64) / 2.0;
    let dots_key = format!("{display_key}~t0");
    let dst = style("div", &["people-pin-keypad-display"], "transparent", 0.0, 0.0, "", C.fg, C.line, font("DM Mono", 30.0, "900", 6.0));
    put(&mut b, &mut runs, rp, &dst, &dots_key, [dx, l.display[1], m.width.max(1.0) as f64, l.display[3]], l.display[3], &dots);
    keys.push(dots_key);

    let notice_key = format!("{panel_key}>{}~t0", seg("div", &["people-pin-keypad-notice"], None, 3));
    // CSS asks for 750; WebKit's css-fonts-4 matching for a weight above 500 looks at the heavier
    // faces first and the bundle ships 400/600/700/800, so 750 resolves to the 800 face. Measuring
    // and painting at 800 is what the capture shows (glyph box 16 px tall, run 5 px wider than the
    // 700 face).
    let notice_st = style("div", &["people-pin-keypad-notice"], "transparent", 0.0, 0.0, "", C.fg, C.line, font("Libre Franklin", 13.0, "800", 0.0));
    if spec.notice.is_empty() {
        keys.push(notice_key);
    } else {
        // `text-align:center` on the notice's own line box, centred on WebKit's HINTED run width:
        // at 13 px this face's advances quantize per glyph (the capture's pens step 9, 8, 5, 8 …
        // where the shaped advances are 8.62, 7.55, 5.58, 7.64), so a centring computed from the
        // raw shaped width lands 2.5 px left. `cal_wrap::quantized_width` is the established model
        // for that quantisation (`layout/calendar/cal_wrap.rs:150`).
        let mut measure = |t: &str, stack: &str, w: u32, px: f32, ls: f32| rp.measure_cached(t, stack, w, px, ls).width as f64;
        let w = quantized_width(spec.notice, "Libre Franklin", 800, 13.0, 0.0, &mut measure);
        let nx = l.notice[0] + (l.notice[2] - w) / 2.0;
        put(&mut b, &mut runs, rp, &notice_st, &notice_key, [nx, l.notice[1], w.max(1.0), l.notice[3]], l.notice[3], spec.notice);
        keys.push(notice_key);
    }

    let grid_key = format!("{panel_key}>{}", seg("div", &["people-pin-keypad-grid"], None, 4));
    for (i, (k, label)) in l.keys.iter().enumerate() {
        let small = label.len() > 1;
        let mut classes = vec!["cbtn", "people-pin-keypad-key"];
        if small {
            classes.push("people-pin-keypad-small");
        }
        let key = format!("{grid_key}>{}", seg("button", &classes, None, i));
        let size = if matches!(label, &"Clear" | &"\u{232b}") { 15.0 } else { 22.0 };
        let st = style("button", &classes, KEY_FILL, 1.0, 10.0, "", C.fg, C.line, font("Libre Franklin", size, "850", 0.0));
        b.push_box(*k, &st, &key);
        keys.push(key.clone());
        let m = rp.measure_cached(label, "Libre Franklin", 850, size as f32, 0.0);
        let run = key_run(*k, m.width as f64);
        let rk = format!("{key}~t0");
        let gh = (m.ascent + m.descent) as f64;
        runs.push((rk.clone(), run[0], k[1] + (k[3] - gh) / 2.0, label.to_string()));
        b.push_text([run[0], k[1] + (k[3] - gh) / 2.0, run[2], gh.max(1.0)], label, &st, rp, &rk);
        keys.push(rk);
    }

    let actions_key = format!("{panel_key}>{}", seg("div", &["people-pin-keypad-actions"], None, 5));
    for (i, (a, label)) in l.actions.iter().enumerate() {
        let classes: Vec<&str> = if *label == "OK" { vec!["cbtn", "on"] } else { vec!["cbtn"] };
        let key = format!("{actions_key}>{}", seg("button", &classes, None, i));
        let st = style("button", &classes, KEY_FILL, 1.0, 10.0, "", C.fg, C.line, font("Libre Franklin", 17.0, "400", 0.0));
        b.push_box(*a, &st, &key);
        keys.push(key.clone());
        let m = rp.measure_cached(label, "Libre Franklin", 400, 17.0, 0.0);
        let run = key_run(*a, m.width as f64);
        let rk = format!("{key}~t0");
        let gh = (m.ascent + m.descent) as f64;
        runs.push((rk.clone(), run[0], a[1] + (a[3] - gh) / 2.0, label.to_string()));
        b.push_text([run[0], a[1] + (a[3] - gh) / 2.0, run[2], gh.max(1.0)], label, &st, rp, &rk);
        keys.push(rk);
    }
    b.pop_clip();

    let unsupported = b.unsupported.clone();
    PinPadBuild { items: b.into_items(), layout: l, keys, runs, unsupported }
}
