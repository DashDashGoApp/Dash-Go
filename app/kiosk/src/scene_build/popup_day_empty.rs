//! FX15 (4) — the EMPTY day's popup: `showDayPopup` on a day with no events at all
//! (`day-popup.js:151-154`).
//!
//! 1.5.26's branch, verbatim:
//! ```js
//! if(!evs.length){
//!   const root=el("div","dt-popup-session");
//!   root.appendChild(el("div","dt-empty","No events."));
//!   session={token,afterCommit(){calendarWritebackMountDayAdd(root,day,token);}};
//!   …
//!   return root;
//! }
//! ```
//! So the surface is the SAME `#pop.daytimelinepop` chrome as every other day (scrim, panel, head
//! with `#poptitle`/`#popwhen`, `#popclose`, `#popbody`), whose body holds ONE
//! `div.dt-popup-session` → `div.dt-empty` "No events." — and, when any calendar is writable,
//! `calendarWritebackMountDayAdd`'s `div.calendar-writeback-day-add` row. There is NO view bar:
//! `dtBuildViewBar` is only called on the `else` branch, so a day with nothing to show has nothing
//! to switch between (this is the `.dt-empty` branch's own shape, not a lite-tier view choice —
//! `dtLiteDayPopupProfile()`/`initial` only decide between Timeline and List for a day WITH rows).
//!
//! `.dt-empty` has no CSS rule anywhere in 1.5.26 (the JS above is its only mention), so it is a
//! plain block inside `#popbody`: `#popbody`'s own font (`18px`) and the day popup's
//! `line-height:1.35`, i.e. a 24.3 px line box at the body's content origin, in `var(--dim)`.
//!
//! FX10.4/native note: before FX15 the builder refused an empty day outright (`PopupDay::empty()`),
//! so `daypop::open` returned false and the loop kept its `ACTION DayPopup … (emitted)` line — the
//! owner could not reach the day at all. The OWNER RULING for Dash-Go 2.0.0 is that EVERY day cell
//! opens this popup (with or without events, writable or not): the `+ Add event` row is the point,
//! and a day with no calendar to write to still opens with "No events." alone.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::launcher::LPU;
use crate::render::Replay;

use super::day_text::DayText;
use super::keys::seg;
use super::popup_day::{font, four, mk_style, paint_run, DayView, Frame, PopupDay, PopupView, Tokens};
use super::popup_view::{self, Chrome, Geom};
use super::Builder;

/// `#popbody`'s own font-size (`popups-alerts-maps.css:47`) at the day popup's
/// `line-height:1.35` (`day-timeline-popup.css:9-15`): the `.dt-empty` line box.
const EMPTY_FONT: f64 = 18.0;
const EMPTY_LINE_H: f64 = EMPTY_FONT * 1.35;

fn lu(x: f64) -> i64 { (x * 64.0) as i64 }

/// Build the empty day's popup, or an empty [`PopupDay`] when the display list cannot carry it (the
/// caller then keeps its `ACTION … (emitted)` line, exactly as before).
pub(super) fn build(f: &Frame, day: &DayText, tk: &Tokens, head_px: f64, writeback: bool, rp: &mut Replay) -> PopupDay {
    let view = build_view(f, day, tk, head_px, writeback, rp);
    if view.items.is_empty() {
        return PopupDay { items: Vec::new(), boxes: 0, runs: 0, views: Vec::new(), active: 0 };
    }
    let boxes = view.items.iter().filter(|i| matches!(i.kind, crate::render::scene::Kind::Box(_))).count();
    let runs = view.items.len() - boxes;
    let items = view.items.clone();
    PopupDay { items, boxes, runs, views: vec![view], active: 0 }
}

fn build_view(f: &Frame, day: &DayText, tk: &Tokens, head_px: f64, writeback: bool, rp: &mut Replay) -> PopupView {
    let (vw, vh) = (f.vw, f.vh);
    let (pad_x, pad_b) = super::popup_day::tier(vw);
    let head_lu = (head_px * 64.0) as i64;
    // `calendarWritebackMountDayAdd` inserts the row as the session's FIRST child (`:169`), which is
    // why `#popbody`'s content starts with it and the `.dt-empty` line follows.
    let inset = if writeback { crate::layout::day_boxes::day_add_h() } else { 0 };
    let empty_lu = lu(EMPTY_LINE_H);
    let content = inset + empty_lu + pad_b * LPU;
    // `#pop.daytimelinepop`: `width:min(92vw,980px)` / `min(94vw,980px)` under 900 px, `max-height:88vh`
    // (`day-timeline-popup.css:2-5`), centred by `#scrim`'s flex box (`popups-alerts-maps.css:3-7`).
    let panel_w = lu(if vw < 900.0 { (0.94 * vw).min(980.0) } else { (0.92 * vw).min(980.0) });
    let panel_h = lu(vh * 0.88).min(head_lu + 2 * LPU + content);
    let panel_x = ((vw * 64.0 - panel_w as f64) as i64).max(0) / 2;
    let panel_y = ((vh * 64.0 - panel_h as f64) as i64).max(0) / 2;
    let body_y = panel_y + LPU + head_lu;
    let inner_w = panel_w - 2 * LPU;
    let content_x = panel_x + LPU + pad_x * LPU;
    let content_w = inner_w - 2 * pad_x * LPU;
    let g = Geom { panel: [panel_x, panel_y, panel_w, panel_h], viewbar: [0; 4], inset: 0, body_y, content_h: content, bar: false };
    // The body paints at scrollHeight (never taller than the panel here), the same clamp the two
    // event views use. The empty surface cannot overflow, so the viewport is all it needs.
    let mut b = Builder::new(vw, vh.max((body_y + content) as f64 / 64.0 + 8.0));
    let plain = font(MONO_VAR_STACK, 19.0, "400", 25.0);
    let Chrome { panel, close, buttons, body, session_key, .. } = popup_view::paint(&mut b, tk, &plain, f, &g, head_px, day, 0, &[], rp);
    if inset > 0 {
        super::popup_day::paint_day_add(&mut b, tk, &session_key, crate::layout::day_boxes::day_add_row(content_x, content_w, body_y), rp);
    }
    // `div.dt-empty` "No events." (`day-popup.js:153`): a plain block at the body's content origin.
    let key = format!("{session_key}>{}", seg("div", &["dt-empty"], None, 0));
    let x = content_x as f64 / 64.0;
    let y = (body_y + inset) as f64 / 64.0;
    let empty = mk_style("rgba(0, 0, 0, 0)", [0.0; 4], four(""), [0.0; 4], "", plain.clone());
    b.push_box([x, y, content_w as f64 / 64.0, EMPTY_LINE_H], &empty, &key);
    paint_run(&mut b, &format!("{key}~t0"), &tk.dim, "Libre Franklin", EMPTY_FONT, "400", EMPTY_LINE_H, x, y, "No events.", rp);
    b.pop_clip(); // #popbody
    b.pop_clip(); // #pophead
    b.pop_clip(); // #pop
    PopupView {
        view: DayView::List,
        items: b.into_items(),
        panel,
        dismiss: Some(close),
        buttons,
        body,
        content_h: content as f64 / 64.0,
        base: 0.0,
        key: session_key,
    }
}
