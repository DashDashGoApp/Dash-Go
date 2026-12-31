//! The day popup's TIMELINE view: the ALL-DAY section of a mixed day (`.dt-allday`) above the
//! hour grid with its event cards. Split out of `popup_day` for the source-size guard; the
//! painting is the captured one, tombstoned by `tests/popup_day.rs` / `tests/popup_allday.rs`.
//!
//! Only a day with at least one timed row ever paints this view: an all-day-only day opens on the
//! List and its Timeline toggle does not exist (`event-popup.js:335-349`), so the
//! `.dt-allday.dt-allday-only` variant is unreachable and never painted here — the all-day-only
//! surface is `popup_list`.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::day_boxes::DayGeom;
use crate::layout::day_timeline::{format_hour, timeline_card, DayModel};
use crate::layout::launcher::LPU;
use crate::render::Replay;
use crate::visual::styles::FontStyle;

use super::day_text::DayText;
use super::keys::seg;
use super::popup_day::{four, mk_style, paint_run, quad, r, Frame, Tokens};
use super::paint::paint_run_style;
use super::Builder;

/// The laid-out rect of `sel` at `idx` in the day box model, if that box exists.
fn at(g: &DayGeom, sel: &str, idx: usize) -> Option<[i64; 4]> {
    g.boxes.iter().find(|b| b.sel == sel && b.idx == idx).map(|b| [b.x, b.y, b.w, b.h])
}

/// Paint the all-day section and the grid inside `#popbody`. `vc_key` is the `.dt-viewcontent`
/// owner key from `popup_view`; the body clip is left pushed for the caller to pop.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    b: &mut Builder,
    tk: &Tokens,
    f: &Frame,
    plain: &FontStyle,
    model: &DayModel,
    day: &DayText,
    g: &DayGeom,
    vc_key: &str,
    rp: &mut Replay,
) {
    let vw = f.vw;
    let t = model.timeline.as_ref().expect("the Timeline view needs a timeline");
    let wrap_key = format!("{vc_key}>{}", seg("div", &["dt-wrap"], None, 0));
    let gk = format!("{wrap_key}>{}", seg("div", &["dt-grid"], None, 0));

    // The all-day section (`day-popup.js:56-66`): 1px `var(--line-soft)`, radius 14,
    // `rgba(255,255,255,.035)` (`day-timeline-popup.css:124`). In a mixed day it is the first child
    // of `.dt-wrap`; an all-day-only day never gets
    // here (it opens on the List). NO capture of an all-day day exists, so the section's own
    // numbers are a structural block model (`day_boxes::allday_section_h`).
    if let Some(sec) = at(g, ".dt-allday", 0) {
        let mut cards = Vec::new();
        while let Some(card) = at(g, ".dt-allday-card", cards.len()) {
            let i = model.all_day_idx[cards.len()];
            cards.push((card, day.all_day_title(i), day.cal_color(i)));
        }
        let section = super::popup_allday::Section {
            key: format!("{wrap_key}>{}", seg("div", &["dt-allday"], None, 0)),
            rect: sec,
            label: at(g, ".dt-section-label", 0),
            cards,
        };
        super::popup_allday::paint(b, tk, plain, &section, rp);
    }

    // The grid, clipped by #popbody and its own border box (`overflow:hidden`, `:68-71`).
    let Some(grid) = at(g, ".dt-grid", 0) else { return };
    b.push_clip(r(grid[0] + LPU, grid[1] + LPU, grid[2] - 2 * LPU, grid[3] - 2 * LPU));
    // `.dt-grid` fill (dark `:68`, light `:148-150`); D52 dropped the Lite `var(--bg)` / radius-4
    // override (`:123`).
    let (gbg, grad) = (tk.lt.dt_grid().to_string(), 14.0);
    b.push_box(r(grid[0], grid[1], grid[2], grid[3]), &mk_style(&gbg, [1.0; 4], four(&tk.line_soft), [grad; 4], "", plain.clone()), &gk);
    // `.dt-hours`: right border only (`:72`).
    let hk = format!("{gk}>{}", seg("div", &["dt-hours"], None, 0));
    let hbc = tk.lt.dt_hours_rule().to_string();
    if let Some(hours) = at(g, ".dt-hours", 0) {
        b.push_box(r(hours[0], hours[1], hours[2], hours[3]), &mk_style("transparent", [0.0, 1.0, 0.0, 0.0], quad("", &hbc, "", ""), [0.0; 4], "", plain.clone()), &hk);
        let (label_w, fs) = if vw < 900.0 { (52, 15.0) } else { (62, 17.0) };
        let lh = fs * 1.35;
        let hs = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", super::popup_day::font(MONO_VAR_STACK, fs, "700", fs * 1.35));
        for k in 0..=((t.end_hour - t.start_hour) as usize) {
            let Some(hb) = at(g, ".dt-hour", k) else { continue };
            let txt = format_hour(t.start_hour + k as i64, crate::data::clockfmt::clock24());
            let m = rp.measure_cached(&txt, MONO_VAR_STACK, 700, fs as f32, 0.0);
            let pad = if k == 0 { 5.0 } else { 0.0 };
            let x = hb[0] as f64 / 64.0 + label_w as f64 - 8.0 - m.width as f64;
            let key = format!("{hk}>{}~t0", seg("div", &["dt-hour"], None, k));
            let mut s2 = hs.clone();
            s2.opacity = 0.86;
            let gh = (m.ascent + m.descent) as f64;
            paint_run_style(b, &s2, &key, [x, hb[1] as f64 / 64.0 + pad, (m.width as f64).max(1.0), gh], lh, &txt, rp);
        }
    }
    // Grid lines: 1px border-top, 0-height box (`:79-80`).
    let lk = format!("{gk}>{}", seg("div", &["dt-lines"], None, 1));
    let lbc = tk.lt.dt_rule().to_string();
    let mut k = 0;
    while let Some(l) = at(g, ".dt-line", k) {
        let key = format!("{lk}>{}", seg("div", &["dt-line"], None, k));
        b.push_box(r(l[0], l[1], l[2], l[3]), &mk_style("transparent", [1.0, 0.0, 0.0, 0.0], quad(&lbc, "", "", ""), [0.0; 4], "", plain.clone()), &key);
        k += 1;
    }
    // Event cards (`:82-89`) + the `.dt-card-cal` dot row (`:53-54`).
    let ek = format!("{gk}>{}", seg("div", &["dt-events"], None, 2));
    let erilt = 11.0;
    let eshadow = "0 1px 2px rgba(0,0,0,0.22)";
    let mut e = 0;
    while let Some(ev) = at(g, ".dt-event", e) {
        let Some(card) = t.laid.get(e).map(|s| timeline_card(s, t)) else { break };
        // `LaidSeg::i` IS the payload row of the segment (`assign_lanes` is fed the payload index),
        // so `timed_idx` must not be indexed by it: with all-day rows in the day those two spaces
        // diverge (`timed_idx` only holds the timed positions).
        let ev_idx = t.laid.get(e).map(|s| s.i).unwrap_or(e);
        // `dtApplyCardColor(card, dtEventColor(ev), "timeline", model)` (`day-popup.js:46`).
        let tn = super::popup_tint::tint(&day.cal_color(ev_idx), super::popup_tint::Kind::Timeline, tk);
        let key = format!("{ek}>{}", seg("button", &["dt-event", &format!("dt-event-{}", card.mode)], None, e));
        b.push_box(r(ev[0], ev[1], ev[2], ev[3]), &mk_style(&tn.bg, [1.0, 1.0, 1.0, 6.0], quad(&tn.border, &tn.border, &tn.border, &tn.border), [erilt; 4], eshadow, plain.clone()), &key);
        // `dtAddEventContents` (`event-popup.js:216-224`): the title in every mode, the monospace
        // time range except on `tiny` cards. `t.laid[e].i` is the TIMED index, `timed_idx` the
        // payload event row; `mt` is `padding-top` + the 1px border, `ml` `border-left` + padding
        // (`day-timeline-popup.css:84,95-101`, the `max-width:900px` overrides `:168`).
        let (tt_fs, tt_lh, tm_fs, tm_lh, mt, ml, tm_mt) = match card.mode.as_str() {
            "tiny" => (15.0, 16.0, 0.0, 0.0, if vw < 900.0 { 9.0 } else { 6.0 }, if vw < 900.0 { 17.0 } else { 22.0 }, 0.0),
            "compact" => (17.0, 18.0, if vw < 900.0 { 13.0 } else { 12.0 }, if vw < 900.0 { 13.0 } else { 12.0 }, if vw < 900.0 { 9.0 } else { 8.0 }, 24.0, 2.0),
            _ => (if vw < 900.0 { 18.0 } else { 19.0 }, if vw < 900.0 { 20.0 } else { 21.0 }, if vw < 900.0 { 13.0 } else { 14.0 }, if vw < 900.0 { 15.0 } else { 16.0 }, if vw < 900.0 { 9.0 } else { 10.0 }, 24.0, 3.0),
        };
        // `LaidSeg::i` IS the payload row of the segment: `timed_idx` must not be indexed by it.
        let (etitle, etime) = day.card(ev_idx, &card.mode);
        let (ex, ey) = (ev[0] as f64 / 64.0 + ml, ev[1] as f64 / 64.0 + mt);
        b.push_clip(r(ev[0] + LPU, ev[1] + LPU, ev[2] - 2 * LPU, ev[3] - 2 * LPU));
        // `tiny` centres its single line in the content box (`.dt-event-tiny{justify-content:center}`).
        let ty = if card.mode == "tiny" { ey + ((ev[3] as f64 / 64.0 - 2.0 - 2.0 * (mt - 1.0) - tt_lh) / 2.0) } else { ey };
        paint_run(b, &format!("{key}>{}~t0", seg("div", &["dt-event-title"], None, 0)), &tk.fg, "Libre Franklin", tt_fs, "800", tt_lh, ex, ty, &etitle, rp);
        if !etime.is_empty() {
            let tk_y = ty + tt_lh + tm_mt;
            paint_run(b, &format!("{key}>{}~t0", seg("div", &["dt-event-time"], None, 1)), &tk.dim, MONO_VAR_STACK, tm_fs, "400", tm_lh, ex, tk_y, &etime, rp);
        }
        if card.mode != "tiny" {
            // Capture-verified: the dot row's centre sits a fixed offset below the card top —
            // 56.5px normal (title 19/1.12 + time 14/1.16 + 4px margin + half the 11/1.25 row),
            // 45.5px compact (17/1.08 + 12/1.05 + 2/3 margins). Same at 1920 and 1024.
            let dy = if card.mode == "compact" { 45.5 } else { 56.5 };
            let cal = format!("{key}>{}", seg("div", &["dt-card-cal"], None, 2));
            let dot = format!("{cal}>{}", seg("span", &["dt-card-dot"], None, 0));
            let dsh = tk.lt.dt_dot_shadow();
            // `dtCalendarMeta`'s dot: `dot.style.backgroundColor = dtEventColor(ev)`
            // (`event-popup.js:257`) — the card's own calendar colour, not the accent.
            b.push_box([ev[0] as f64 / 64.0 + 24.0, ev[1] as f64 / 64.0 + dy, 8.0, 8.0], &mk_style(&tn.dot, [0.0; 4], four(""), [999.0; 4], dsh, plain.clone()), &dot);
            // The card clip is popped with the dot row, exactly as the committed painter did: a
            // `tiny` card keeps its clip pushed (pre-existing shape, kept so the captured frames
            // stay byte-identical).
            b.pop_clip();
        }
        e += 1;
    }
    b.pop_clip();
}
