//! S5c — the compliment lane's `#comptext` run: the rotating message text under the calendar.
//!
//! 1.5.26 sources: the box is `#comptext` inside `#compliment` — padding 13px / 34px
//! (app/ui/css/dashboard/sidebar-weather-messages.css:147-149), the flex row centred text beside
//! the fixed 46px launcher (chrome.rs, responsive.css:175-190). The font SIZE is owned by the JS
//! fit, not CSS (family-board-footer.css:18): `computeComplimentFit` (messages-fit.js:268) →
//! `complimentLiteFit` / `complimentLiteLargestForLines` (messages-lite-fit.js:159-218, ported in
//! `layout::lite_fit::search`). The capture's `#comptext` style keeps the unfitted 61px cap.
//!
//! Text is painted as VALUE items (`k:"v"`), the same live-item shape the clock uses
//! (`kiosk::regions::Clock`), so the run loop can swap a line without re-shaping it at build time.
//! Two line slots are always emitted (an empty second line paints nothing) so a rotation can
//! replace a fixed pair of items whatever the message's line count.
use serde_json::json;
use std::sync::Arc;

use crate::layout::lite_fit::{
    display_text, fit as lite_fit, fit_line_height, largest_for_lines, line_pieces, lite_width,
    readable_threshold, reading_floors, visual_caps, HARD_FLOOR, LiteMetrics, MeasureCtx,
};
use crate::data::typography::MsgType;
use crate::render::{Item, Replay, Scene};
use crate::visual::styles::StyleTable;

use super::keys::{seg, style};
use super::Rect;

/// Lines the lane plans for at most (1.5.26 lite fit targets 1-3; the lane height here fits 2).
pub const MAX_LINES: usize = 2;

/// The `#comptext` face the fit and the value items draw with.
#[derive(Clone, Debug)]
pub struct Face {
    pub family: String,
    pub weight: u32,
    pub px: f64,
    pub ls: f64,
    pub color: [f32; 4],
    pub tier: String,
}

fn rgba(c: [f32; 4]) -> String {
    format!("rgba({}, {}, {}, {})", c[0].round() as i32, c[1].round() as i32, c[2].round() as i32, c[3])
}

impl Face {
    /// The lite-fit metrics for a `w × h` content box (messages-lite-fit.js:23-41 shape).
    fn metrics(&self, w: f64, h: f64) -> LiteMetrics {
        LiteMetrics {
            tier: self.tier.clone(),
            outer_width: w,
            outer_height: h,
            content_width: w,
            content_height: h,
            el_pad_v: 0.0,
            el_pad_h: 0.0,
            family: self.family.clone(),
            weight: self.weight.to_string(),
            style: "normal".into(),
            letter_spacing: self.ls,
            fonts_ready: true,
            layout_lines: None,
        }
    }
}

/// Greedy word wrap at `size` (the same rule `paint::wrap_lines` applies), at most `MAX_LINES`
/// lines; the tail past the last line is dropped (the value item clips at its box).
fn wrap(ctx: &mut MeasureCtx, text: &str, size: f64, m: &LiteMetrics, width: f64) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for wd in words {
        let cand = if cur.is_empty() { wd.to_string() } else { format!("{cur} {wd}") };
        if cur.is_empty() || lite_width(ctx, &cand, size, m) <= width {
            cur = cand;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = wd.to_string();
            if out.len() == MAX_LINES { return out; }
        }
    }
    if !cur.is_empty() { out.push(cur); }
    out.truncate(MAX_LINES);
    out
}

/// The lane-fit verdict, decided by the lite-fit planner (G6b task 1) — the native form of
/// 1.5.26's readable gate (`pickReadableCompliment`, messages-schedule.js:165-192, whose fit
/// check is `Lite.fit`, messages-lite-fit.js:193-218): **readable ⇔ the planner returns a size
/// at or above the 1.5.26 minimum readable size for the lane's box** (`COMP_READABLE.drop`,
/// messages-fit.js:9-14, via `readable_threshold`). The web box may reflow to 3 line slots
/// (`MAX_TARGET_LINES`, messages-lite-fit.js); the native lane paints a fixed `MAX_LINES`
/// (`msglane.rs`), so when the plain verdict needs more slots the search re-runs against the
/// lane's slots: preferred floor first (`reading_floors[slots-1]`), then the tier's minimum
/// (`COMP_READABLE.drop`, or `COMP_READABLE.priority`/emergency floor for priority items,
/// which are never rejected — messages-lite-fit.js:196-200). `None` = unreadable in this
/// lane. Returns `(size, target_lines, lines)`.
pub fn lane_plan(
    rp: &mut Replay,
    text: &str,
    f: &Face,
    w: f64,
    h: f64,
    priority: bool,
    mult: f64,
) -> Option<(f64, i64, Vec<String>)> {
    let mut ctx = MeasureCtx::new(rp);
    plan_with(&mut ctx, text, f, w, h, priority, mult)
}

/// [`lane_plan`] down the pre-FX42 UNCACHED width seam (`MeasureCtx::reference`) — the
/// reference side of the FX42 equivalence test (`tests/message_fit_equiv.rs`). Production never
/// calls it: both paths run the identical ported algorithm, so the pair must agree bit for bit.
pub fn lane_plan_reference(
    rp: &mut Replay,
    text: &str,
    f: &Face,
    w: f64,
    h: f64,
    priority: bool,
    mult: f64,
) -> Option<(f64, i64, Vec<String>)> {
    let mut ctx = MeasureCtx::reference(rp);
    plan_with(&mut ctx, text, f, w, h, priority, mult)
}

/// The planner proper, over an injected width seam (the whole difference between the cached and
/// the reference paths is which [`MeasureCtx`] the caller built).
fn plan_with(
    ctx: &mut MeasureCtx,
    text: &str,
    f: &Face,
    w: f64,
    h: f64,
    priority: bool,
    mult: f64,
) -> Option<(f64, i64, Vec<String>)> {
    let t = display_text(text);
    if t.trim().is_empty() {
        return None;
    }
    let m = f.metrics(w, h);
    let plan = lite_fit(ctx, &t, &m, &json!(1), priority, mult);
    let slots = MAX_LINES as i64;
    if plan.readable && plan.target_lines <= slots {
        let size = plan.size as f64;
        return Some((size, plan.target_lines, line_pieces(&mut *ctx, &t, size, &m, plan.target_lines)));
    }
    // The web reflows the box for a 3-slot verdict; the native lane keeps `MAX_LINES` slots
    // (`msglane.rs`), so re-search those slots. Priority items re-search even when `fit` said
    // unreadable (it always says readable for priority; the clamp lives here either way).
    if !priority && !plan.readable {
        return None;
    }
    let floors = reading_floors(&m.tier, mult);
    let caps = visual_caps(&m, mult);
    let min_floor = if priority {
        readable_threshold(&m.tier, "priority", mult).max(HARD_FLOOR)
    } else {
        readable_threshold(&m.tier, "drop", mult)
    };
    let cap = caps[(slots - 1) as usize];
    for floor in [floors[(slots - 1) as usize].max(min_floor), min_floor] {
        let size = largest_for_lines(&mut *ctx, &t, &m, slots, floor, cap.max(floor));
        if size > 0 {
            let sf = size as f64;
            return Some((sf, slots, line_pieces(&mut *ctx, &t, sf, &m, slots)));
        }
        if (floor - min_floor).abs() < 1e-9 {
            break;
        }
    }
    None
}

/// Fit `text` into the lane box: the planner verdict (`lane_plan`) when it renders — the same
/// decision the rotation gate made for this message — else the largest size in
/// [readable floor, CSS cap] that wraps into `MAX_LINES` lines (`largest_for_lines`,
/// messages-lite-fit.js:181) with the legacy greedy wrap.
///
/// F3c-2 — a size the search REJECTED is never painted. The two mechanisms that clipped the
/// lane (measured at 45af44e, 1920x1080, tier=base, where the lane's `#comptext` box is
/// 1285x98: lane 956..1080 minus the 13px comptext padding on each edge):
///
/// 1. `largest_for_lines` returns 0 when even its LOW bound fails the box
///    (`if(!fits(low))return 0`, messages-lite-fit.js:181-192 → `search.rs:79`), and this used
///    to paint the unfittable `floor` anyway: with the tier's 1-line reading floor
///    (`COMP_READABLE.base.floors[0]`=48, messages-fit.js:11) the 2-line budget is
///    `2*48*1.13 = 108.5` against `98 - vertical_fit_reserve(48,2,true) = 87`
///    (`complimentVerticalFitReserve`, messages-fit.js:82-92) — so a message the planner
///    rejected (any message below the 36px 2-line floor here) painted two 55px slots = 110px
///    in a 98px box, and line 2 left the lane's bottom edge: "two-line messages cut half off".
/// 2. The paint lays the fixed `MAX_LINES` slots out at `fit_line_height(slots)` while the
///    search budgets the size's OWN measured line count (`ratio=complimentFitLineHeight(lines)`,
///    messages-lite-fit.js:181 → `search.rs:69`): the empty fixture message fitted ONE 61px
///    line (`1*61*1.06 = 64.6 <= 98 - 9`), then `build` painted 2 slots at
///    `round(61*1.13) = 69` = 138px in the same 98px box — slot 1 ran 1038..1107 and the frame
///    clamped it at 1080, exactly the half-cut second line.
///
/// So: search down to the 1.5.26 hard floor (the ladder of `fitsIn(hardFloor,maxLines)` then
/// `findLargest(hardFloor,…)`, messages-fit.js:189) and only ever paint a size that passed the
/// height check; the pitch (`fit_line_height`) then keys on the lines actually laid out, so the
/// painted grid is the box the size was chosen for. A size that fails even at 16px ends as
/// 1.5.26's "final bounded clip" (messages-fit.js:226-228).
pub fn fit(rp: &mut Replay, text: &str, f: &Face, w: f64, h: f64) -> (Vec<String>, f64) {
    if let Some((size, _, lines)) = lane_plan(rp, text, f, w, h, false, 1.0) {
        return (lines, size);
    }
    let mut ctx = MeasureCtx::new(rp);
    fit_tail(&mut ctx, text, f, w, h)
}

/// [`fit`] down the pre-FX42 UNCACHED width seam — the reference side of the FX42 equivalence
/// test (`tests/message_fit_equiv.rs`); production never calls it.
pub fn fit_reference(rp: &mut Replay, text: &str, f: &Face, w: f64, h: f64) -> (Vec<String>, f64) {
    if let Some((size, _, lines)) = lane_plan_reference(rp, text, f, w, h, false, 1.0) {
        return (lines, size);
    }
    let mut ctx = MeasureCtx::reference(rp);
    fit_tail(&mut ctx, text, f, w, h)
}

/// The legacy greedy-wrap tail of [`fit`], over an injected width seam.
fn fit_tail(ctx: &mut MeasureCtx, text: &str, f: &Face, w: f64, h: f64) -> (Vec<String>, f64) {
    let m = f.metrics(w, h);
    let cap = f.px.max(12.0);
    let floor = reading_floors(&f.tier, 1.0)[0].clamp(12.0, cap);
    let text = if text.trim().is_empty() { "\u{a0}" } else { text };
    let mut size = largest_for_lines(&mut *ctx, text, &m, MAX_LINES as i64, floor, cap);
    if size == 0 {
        size = largest_for_lines(&mut *ctx, text, &m, MAX_LINES as i64, HARD_FLOOR, cap);
        if size == 0 {
            size = HARD_FLOOR as i64;
        }
    }
    (wrap(ctx, text, size as f64, &m, w), size as f64)
}

/// The pitch of one laid-out lane line: the fit line-height of the lines actually painted
/// (`complimentFitLineHeight`, messages-fit.js:81), never of the fixed slot count. F3c-2.
pub fn line_pitch(size: f64, lines: usize) -> f64 {
    (size * fit_line_height(lines.max(1) as f64)).round().max(1.0)
}

/// Top of slot `i` of the fixed `MAX_LINES` grid inside a box of height `h` at `y`.
///
/// The fitted lines stack at `lh` pitch from `y`; the remaining slots exist only so a rotation
/// can swap a fixed pair of items (`msglane::place`), and the web has no extra line box for a
/// shorter fit — so a slot that would fall below the box is pulled back to its last whole line
/// slot. The painted grid is then always inside the box the size was fitted for, which is what
/// keeps `msglane::detect_scene` (and with it the next rotation's fit box) honest. F3c-2.
pub fn slot_y(y: f64, i: usize, lh: f64, h: f64) -> f64 {
    y + (i as f64 * lh).min((h - lh).max(0.0))
}

/// One value item for a fitted `text` line at `rect` (`[x, y, w, h]`).
///
/// `ta:"center"` is `#comptext{text-align:center}` (`:129`): the item's rect is the whole content
/// box (so damage and the live lane's detected box stay the box), and the run centres its glyphs
/// inside it (`render::media::paint_value`).
pub fn item(rect: [f64; 4], text: &str, size: f64, s: &Face, owner: &str) -> Arc<Item> {
    let v = json!({
        "k": "v", "op": 1.0, "r": rect, "ff": s.family, "fw": s.weight.to_string(), "fs": size,
        "ls": s.ls, "c": rgba(s.color), "text": text, "owner": owner, "ta": "center",
    });
    Scene::from_json(&json!({ "items": [v] })).items[0].clone()
}

/// The `#comptext` face and its inline padding (top, left, right) inside `lane`.
///
/// F3b-3 — `font-weight`/`font-family` follow the resolved `MsgType` (`--dash-message-weight` /
/// `--dash-message-font`, `settings-runtime.js:154-157`, consumed by
/// `sidebar-weather-messages.css:125-126`): the weight is ALWAYS the resolved one, and the family
/// keeps the table's captured string while the stack is the default (byte-identical default
/// build) and swaps to the resolved stack otherwise — exactly `WxFonts::sans()` in `weather.rs`.
pub fn face_of(table: &StyleTable, app: &str, tier: &str, vw: f64, missing: &mut Vec<String>, mt: &MsgType) -> Option<(Face, [f64; 3])> {
    let key = format!("{app}>{}>{}", seg("section", &["has-app-launcher"], Some("compliment"), 1), seg("div", &[], Some("comptext"), 1));
    let s = style(table, &key, "div", &[], missing)?;
    let family = if mt.stack == MsgType::default().stack { s.font.family.clone() } else { mt.stack.to_string() };
    // D53: the SIZE and the letter-spacing are the LITE lane's (`lane_type`), not the row's — the
    // Balanced 1920 table carries the 32 px / -0.8 fit the JS happened to write when it was captured,
    // and both numbers steer the fit (`Face.px` caps the legacy tail, `Face.ls` measures every
    // candidate width). Family, weight, colour and padding still come from the table.
    let (lane_px, lane_ls) = super::lane_type::lane_type(vw);
    let face = Face {
        family,
        weight: mt.weight,
        px: lane_px,
        ls: lane_ls,
        color: super::parse_color(&s.color),
        tier: tier.to_string(),
    };
    Some((face, [s.padding[0], s.padding[3], s.padding[1]]))
}

/// Build the lane's text items for `text` inside `lane` (`[x, y, w, h]`).
///
/// The column is `#comptext`'s box as the 1.5.26 flex row lays it out (`super::msgbox`): it starts
/// AFTER `#sun`'s full width (moon slot + gap + the measured `.suntimes` column) and ends before
/// the `#stale` pill when it shows, capped by the tier's `max-width` and centred by `margin:0 auto`.
/// `fl` is `(sun_w, pill_w)` from `msgbox::flanks_for`. Its own 34px inline padding (`:147`) is
/// inside that box, and the painted lines are centred in the content box (`text-align:center`).
#[allow(clippy::too_many_arguments)]
pub fn build(lane: Rect, vw: f64, fl: (f64, f64), app: &str, tier: &str, table: &StyleTable, missing: &mut Vec<String>, text: &str, mt: &MsgType, rp: &mut Replay) -> Vec<Arc<Item>> {
    build_in(lane, None, vw, fl, app, tier, table, missing, text, mt, rp)
}

/// [`build`] under a family-board lane mode (`css/dashboard/family-board-footer.css:19-28`):
/// `reflow` is `#comptext`'s border box and its `padding-inline` while `#familyboardfooter` shows
/// (`famfooter::Plan::comptext`). `None` is the untouched flex box — the default dashboard.
#[allow(clippy::too_many_arguments)]
pub fn build_in(lane: Rect, reflow: Option<(Rect, f64)>, vw: f64, fl: (f64, f64), app: &str, tier: &str, table: &StyleTable, missing: &mut Vec<String>, text: &str, mt: &MsgType, rp: &mut Replay) -> Vec<Arc<Item>> {
    let Some((face, mut pad)) = face_of(table, app, tier, vw, missing, mt) else { return Vec::new() };
    let bx = match reflow {
        Some((r, px)) => { pad[1] = px; pad[2] = px; r }
        None => super::msgbox::comptext_box(lane, vw, tier, fl.0, fl.1),
    };
    let x = bx[0] + pad[1];
    let y = lane[1] + pad[0];
    let w = (bx[2] - pad[1] - pad[2]).max(1.0);
    let h = (lane[3] - pad[0] * 2.0).max(1.0);
    let (mut lines, size) = fit(rp, text, &face, w, h);
    // F3c-2: the pitch is the fit line-height of the lines the size was CHOSEN for (the same
    // `ratio` `largest_for_lines`/`fitsIn` budgeted), taken before the fixed slots are padded
    // out; keying it on the slot count budgeted 1 line and painted 2 (the half-cut line 2).
    let lh = line_pitch(size, lines.len());
    lines.resize(MAX_LINES, String::new());
    let key = format!("{app}>{}>{}", seg("section", &["has-app-launcher"], Some("compliment"), 1), seg("div", &[], Some("comptext"), 1));
    lines.iter().enumerate()
        .map(|(i, l)| item([x, slot_y(y, i, lh, h), w, lh], l, size, &face, &format!("{key}>{}", seg("span", &[], None, i))))
        .collect()
}
