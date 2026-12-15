//! S3b — the AGENDA list inside the sidebar: `.agday` blocks, their `.lbl` day labels and the
//! `.agev` rows (`.at > .start/.end`, `.at.allday`, `.agtitle`), built from the C6b content model
//! (`render_agenda`) laid out by C6b2 `agenda_geom::agenda_boxes`.
//!
//! Coordinates: `agenda_boxes` is relative to the `#agendalist` border box at scrollTop 0; the
//! caller passes that origin. Text runs sit on their slot box (agenda_geom already applies the
//! 1.22 line-height rows) and are clipped to the list.
use serde_json::Value;
use std::sync::Arc;

use crate::data::caltype::CalType;
use crate::layout::calendar::agenda_geom::ABox;
use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::StyleTable;

use super::keys::seg;
use super::paint::{cls_of, kids, paints, txt};
use super::{Builder, Rect};

/// Style from the CLEAN key, paint with the uid-MARKED owner (`super::evuid`): the mark must never
/// take part in a table lookup, so the two are separate strings.
fn slot_own(b: &mut Builder, table: &StyleTable, key: &str, own: &str, tag: &str, classes: &[&str], r: Rect, visible_only: bool, missing: &mut Vec<String>) {
    match super::keys::style(table, key, tag, classes, missing) {
        Some(s) if !visible_only || paints(s) => b.push_box(r, s, own),
        _ => {}
    }
}

/// A `.at`/`.start`/`.end` run (Q16/Q18): the mono time text paints at the PER-TIER size
/// (`clamp(--agenda-event-size * .95|.82)` — the captured style's 18/16 px is the base tier's
/// value, not every tier's) inside the fixed 24-hour column, ellipsized when a 12-hour time is
/// wider than it.
#[allow(clippy::too_many_arguments)]
fn time_run(b: &mut Builder, table: &StyleTable, key: &str, own: &str, tag: &str, classes: &[&str], r: Rect, line_h: f64, text: &str, size: f64, rp: &mut Replay, missing: &mut Vec<String>) {
    let Some(s0) = super::keys::style(table, key, tag, classes, missing) else { return };
    // Q16 only needs its OWN copy of the style when the tier's clamp actually moves the captured
    // font size; at the base tier it resolves to the captured size, so the clone (a dozen
    // allocations per run — `PaintStyle` is ten strings) is skipped. Same pixels either way.
    let resized = (s0.font.size != size).then(|| { let mut c = s0.clone(); c.font.size = size; c });
    let s = resized.as_ref().unwrap_or(s0);
    let wt = s.font.weight.parse::<u32>().unwrap_or(400);
    let (fam, px, ls) = (s.font.family.as_str(), size as f32, s.font.letter_spacing as f32);
    let shown = super::paint::ellipsize(text, r[2], &mut |c| rp.measure_cached(c, fam, wt, px, ls).width as f64);
    super::paint::paint_run_style(b, s, own, r, line_h, &shown, rp);
}

/// Build every agenda block/row. `ox`/`oy` = page position of `#agendalist`'s content origin.
pub struct ListArgs<'a> {
    pub list_key: &'a str,
    /// The enclosing opaque `section` — its background is what the WebKit mask reveals (B12).
    pub panel_key: &'a str,
    /// Page position of `#agendalist`'s content origin.
    pub ox: f64,
    pub oy: f64,
    pub h: f64,
    /// `line122(.agtitle font-size)` — one title line box.
    pub title_lh: f64,
    /// Q16: `.agev .at`'s resolved font (the per-tier clamp of `--agenda-event-size`), which is
    /// what the captured style's own 18 px no longer is outside the base tier.
    pub at_fs: f64,
    /// Q16: `.end`/`.at.allday`'s resolved font (the `* .82` clamp).
    pub end_fs: f64,
    /// F3b-4b: the resolved calendar-event typography (`data::caltype::CalType`) applied to the
    /// `.agtitle` runs — the same rule as the chip `.etitle` (F3b-4a).
    pub cal: &'a CalType,
}

pub fn build_agenda(b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, tree: &Value, abox: &[ABox], args: &ListArgs, fades: &mut Vec<Arc<Item>>) {
    let (list_key, ox, oy, list_h) = (args.list_key, args.ox, args.oy, args.h);
    b.push_clip([ox, oy, b.vp[2] as f64 - ox, list_h]);
    // T-perf-1: one patched-`.agtitle`-style cache for the whole list (see `caltype_paint`).
    let mut cal_paint = super::caltype_paint::CalPaint::new();
    let days: Vec<Value> = tree.get("days").and_then(Value::as_array).cloned().unwrap_or_default();
    let get = |block: usize, row: i64, slot: &str| abox.iter().find(|a| a.block == block && a.row == row && a.slot == slot).cloned();
    for (bi, day) in days.iter().enumerate() {
        let cls_s = cls_of(day);
        let cls: Vec<&str> = cls_s.split_whitespace().filter(|c| !c.is_empty()).collect();
        let mut block_cls: Vec<&str> = vec!["agday"];
        for c in &cls {
            if *c != "agday" {
                block_cls.push(c);
            }
        }
        let block_key = format!("{list_key}>{}", seg("div", &block_cls, None, bi));
        if let Some(a) = get(bi, -1, "agday")
            && let Some(s) = super::daystate::agday_style(table, &block_key, &block_cls, missing) {
                b.push_box([ox + a.x, oy + a.y, a.w, a.h], &s, &block_key);
            }
        if let Some(a) = get(bi, -2, "lbl") {
            let lbl_key = format!("{block_key}>{}", seg("div", &["lbl"], None, 0));
            // FX8d: the block's day-state classes recolour the LABEL, never the block
            // (`sidebar-weather-messages.css:19-20`), and `.agday.sat|.sun .lbl` wins the
            // equal-specificity race against `.agday.today .lbl` by source order — so the style
            // (and the wrap budget measured through its face) comes from the resolved STATE.
            let lbl_st = super::daystate::ag_lbl_style(table, &lbl_key, &block_cls, missing);
            if let Some(s) = &lbl_st {
                b.push_box([ox + a.x, oy + a.y, a.w, a.h], s, &lbl_key);
            }
            let t = kids(day).iter().find(|k| cls_of(k).split_whitespace().any(|c| c == "lbl")).map(txt).unwrap_or_default();
            if let (false, Some(s)) = (t.is_empty(), &lbl_st) {
                // Q17: `.lbl` is `white-space:nowrap` — ONE line; a label too wide for the list
                // ellipsizes instead of wrapping onto a second line box.
                let line_h = a.h;
                let (fam, px, ls) = (s.font.family.clone(), s.font.size as f32, s.font.letter_spacing as f32);
                let wt = s.font.weight.parse::<u32>().unwrap_or(400);
                let shown = super::paint::ellipsize(&t, a.w, &mut |c| rp.measure_cached(c, &fam, wt, px, ls).width as f64);
                super::paint::paint_run_style(b, s, &lbl_key, [ox + a.x, oy + a.y, a.w, line_h], line_h, &shown, rp);
            }
        }
        for (ri, row) in kids(day).iter().enumerate() {
            let rcls = cls_of(row);
            if !rcls.split_whitespace().any(|c| c == "agev") {
                continue;
            }
            // `[index]` counts SAME-TAG siblings inside the block, and `.lbl` is div[0].
            let ridx = ri;
            let row_key = format!("{block_key}>{}", seg("div", &["agev"], None, ridx));
            let Some(a) = get(bi, (ridx - 1) as i64, "agev") else { continue };
            // C3 (t5-evtaps): the row's event uid rides its owner key, so a tap opens THAT event —
            // 1.5.26 resolves `[data-agenda-evid]` to `_agendaEvents[i]` (`calendar-agenda.js:9-15`).
            let uid = super::evuid::agenda_uid(row);
            let own = |k: &str| super::evuid::mark(k, uid.as_deref());
            slot_own(b, table, &row_key, &own(&row_key), "div", &["agev"], [ox + a.x, oy + a.y, a.w, a.h], true, missing);
            if rcls.split_whitespace().any(|c| c == "empty") {
                continue;
            }
            let at = kids(row).into_iter().find(|k| cls_of(k).split_whitespace().any(|c| c == "at"));
            let has_at = at.is_some();
            let title = kids(row).into_iter().find(|k| cls_of(k).split_whitespace().any(|c| c == "agtitle"));
            let r = (ridx - 1) as i64;
            if let Some(atn) = at {
                let acls = cls_of(&atn);
                let all_day = acls.split_whitespace().any(|c| c == "allday");
                let at_cls: Vec<&str> = if all_day { vec!["at", "allday"] } else { vec!["at"] };
                let at_key = format!("{row_key}>{}", seg("span", &at_cls, None, 0));
                if let Some(bx) = get(bi, r, if all_day { "at allday" } else { "at" }) {
                    slot_own(b, table, &at_key, &own(&at_key), "span", &at_cls, [ox + bx.x, oy + bx.y, bx.w, bx.h], true, missing);
                }
                if all_day {
                    if let Some(bx) = get(bi, r, "at allday") {
                        time_run(b, table, &at_key, &own(&at_key), "span", &at_cls, [ox + bx.x, oy + bx.y, bx.w, bx.h], bx.h, &txt(&atn), args.end_fs, rp, missing);
                    }
                } else {
                    let sub = kids(&atn);
                    let start = sub.iter().find(|k| cls_of(k).split_whitespace().any(|c| c == "start"));
                    let end = sub.iter().find(|k| cls_of(k).split_whitespace().any(|c| c == "end"));
                    if let (Some(sn), Some(bx)) = (start, get(bi, r, "start")) {
                        let k = format!("{at_key}>{}", seg("span", &["start"], None, 0));
                        time_run(b, table, &k, &own(&k), "span", &["start"], [ox + bx.x, oy + bx.y, bx.w, bx.h], bx.h, &txt(sn), args.at_fs, rp, missing);
                    }
                    if let (Some(en), Some(bx)) = (end, get(bi, r, "end")) {
                        let k = format!("{at_key}>{}", seg("span", &["end"], None, 1));
                        time_run(b, table, &k, &own(&k), "span", &["end"], [ox + bx.x, oy + bx.y, bx.w, bx.h], bx.h, &txt(en), args.end_fs, rp, missing);
                    }
                }
            }
            if let (Some(tn), Some(bx)) = (title, get(bi, r, "agtitle")) {
                let tk = format!("{row_key}>{}", seg("span", &["agtitle"], None, usize::from(has_at)));
                slot_own(b, table, &tk, &own(&tk), "span", &["agtitle"], [ox + bx.x, oy + bx.y, bx.w, bx.h], true, missing);
                let text = txt(&tn);
                if !text.is_empty() {
                    // The row box holds at most 2 lines; longer titles keep painting (overflow).
                    // F3b-4b: the title honours the resolved CalType exactly like the chip
                    // `.etitle` (`sidebar-weather-messages.css:21`: `.agev` takes the three
                    // `--dash-calendar-event-*` vars, `.agtitle` inherits): weight ALWAYS the
                    // resolved one, family swaps only off the default font preset, size =
                    // captured + offset. Everything else in the row — `.at`/`.start`/`.end`
                    // (mono 18/16 w600, `:22-25`) and `.lbl` — keeps the captured style.
                    let line_h = args.title_lh;
                    if let Some(s0) = super::keys::style(table, &tk, "span", &["agtitle"], missing) {
                        let st = cal_paint.style(s0, args.cal);
                        // T-perf-1: the wrap face is resolved ONCE for the row, not per candidate
                        // word (the closure used to re-parse the weight string for every width
                        // probe), and it measures through the engine's memoised measurement, which
                        // returns the same `TextMetrics` `measure` does (`measure_cached` is
                        // documented deterministic: an evicted entry rebuilds byte-identically), so
                        // no wrap decision can move.
                        let wt = st.font.weight.parse::<u32>().unwrap_or(400);
                        let (fam, px, ls) = (st.font.family.as_str(), st.font.size as f32, st.font.letter_spacing as f32);
                        let lines = super::paint::wrap_lines(&text, bx.w, &mut |t| rp.measure_cached(t, fam, wt, px, ls).width as f64);
                        for (i, line) in lines.iter().enumerate() {
                            super::paint::paint_run_style(b, st, &own(&tk), [ox + bx.x, oy + bx.y + i as f64 * line_h, bx.w, line_h], line_h, line, rp);
                        }
                    }
                }
            }
        }
    }
    b.pop_clip();
    // The list's bottom edge (audit B.1-B.2; the mechanisms + equivalence are in `super::fades`):
    // the Balanced tier masks the list itself (`-webkit-mask-image`, 22 px ramp,
    // `sidebar-weather-messages.css:207-208`) — there is NO `#agendalist::after` element on base
    // (the Lite `::after` overlay of `lite-dashboard.css:32-49` is gone with the tier). The native
    // painter expresses the mask as its pixel-equal overlay (an opaque panel behind the ramp), so
    // the fade item is owned by the LIST, never by a `::after` key, and the pixels the device has
    // always shown do not move.
    let fade_r = [ox, oy + list_h - super::fades::AGENDA_FADE_H, b.vp[2] as f64 - ox, super::fades::AGENDA_FADE_H];
    match table.for_owner(args.panel_key) {
        Ok(ps) => match super::fades::mask_fade([b.vp[0], b.vp[1], b.vp[2], b.vp[3]], fade_r, &ps.background_color, &list_key) {
            Some(f) => fades.push(f),
            None => b.note("mask-fade equivalence needs an opaque panel background"),
        },
        Err(_) => b.note("agenda fade: the panel's background is not in the table"),
    }
}
