//! `popup_event`'s meta block: the `.eventpopupmeta` grid of `.eventmetaitem` rows
//! (`eventPopupDetails`, `app/ui/js/event-popup.js:34-53`), split out so the popup module stays
//! inside the 400-line budget. Geometry is proven against
//! `fixtures/visual/scenes/evpop_1920x1080.json` in `tests/popup_event_capture.rs`.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;
use crate::visual::styles::FontStyle;

use super::keys::seg;
use super::paint::{paint_run_style, wrap_lines};
use super::popup_event::{font, four, measure, mk_style, paint_run, EventFacts, BODY_LH, SANS};
use super::Builder;

/// `.eventmetakey`'s mono 11 px / 1.1 label box (`event-popup-compact.css:20-23`): the explicit
/// line-height FLOORS to a whole px (11*1.1=12.1 -> 12), which is what makes a location item
/// exactly `12 + 4 + 62 = 78` and therefore the stretched calendar box 78 in `evpop2`.
pub(super) const KEY_LH: f64 = 12.0;
/// `.eventlocationtext`'s 17 px / 1.28 value box (`:31`): floors to 21.
pub(super) const LOC_LH: f64 = 21.0;
/// `.eventcalname`'s 17 px / 1.18 value box (`:28`).
pub(super) const NAME_LH: f64 = 20.06;
/// `.locbtn`'s 17 px / 1.35 value box (`popups-alerts-maps.css:70-77`): floors to 22.
pub(super) const LOCBTN_LH: f64 = 22.0;
/// `.locbtn .hint` — the line 1.5.26 paints under the location (D17: OSM wording of the same
/// sentence; the boxes are identical).
pub(super) const LOCBTN_HINT: &str = "Tap to open interactive OpenStreetMap";

fn loc_lh() -> f64 { LOCBTN_LH }

/// One `.eventmetaitem`. `bx/by/bw/bh` are panel-relative. `inside` marks the CALENDAR row, whose
/// own div IS the bordered box (`.eventcalendar` carries the border/background/padding and stacks
/// the key above the name in a centred column, `event-popup-compact.css:24-28`); the location row
/// is a label above a bordered value span (`.eventlocationtext`), so its box starts below the label.
pub(super) struct MetaItem { key_label: String, lines: Vec<String>, bx: f64, by: f64, bw: f64, bh: f64, inside: bool, pad: f64 }

pub(super) struct MetaRow { pub items: Vec<MetaItem>, pub row_h: f64, pub locbtn: Option<[f64; 4]> }

/// The meta block when the event carries a location or a calendar name. Auto-placement follows the
/// DOM order `eventPopupDetails` appends in: location first, then calendar. Under 640 px the grid
/// drops to a single column, so the items stack with the 8 px row gap (`:87`).
pub(super) fn meta_row(vw: f64, facts: &EventFacts, rp: &mut Replay, inner_w: f64) -> Option<MetaRow> {
    let stacked = vw <= 640.0;
    // `.eventpopupmeta` (`:13-18`): `minmax(0,1fr) minmax(132px,auto)`, 10 px column gap — the `auto`
    // track grows to the calendar name, the `1fr` takes what is left (a 120 px floor for location).
    // A lone calendar row lands in the `1fr` track, which is why the capture's box is 580 px of the
    // 722 px inner width (722 - 10 - 132), not the full width.
    let cal_w = if facts.calendar.is_empty() { 132.0 } else { (measure(rp, &facts.calendar, SANS, 750, 17.0) + 22.0).max(132.0) };
    let col2 = cal_w.min((inner_w - 130.0).max(132.0));
    let cols = if stacked { [inner_w, inner_w] } else { [(inner_w - 10.0 - col2).max(20.0), col2] };
    let gap = if stacked { 0.0 } else { 10.0 };
    let mut items = Vec::new();
    let mut row_h: f64 = 0.0;
    let mut prev_h: f64 = 0.0;
    let mut n = 0usize;
    let col_of = |n: usize| if stacked { 0 } else { n.min(1) };
    if !facts.location.is_empty() {
        let w = cols[col_of(0)];
        let lines = wrap_lines(&facts.location, (w - 2.0 - 20.0).max(20.0), &mut |s| rp.measure_cached(s, SANS, 400, 17.0, 0.0).width as f64);
        // `min-height:54px`, `padding:9px 10px`, 1px border, two lines of a 21 px line box.
        // F21: with `showInteractiveMaps` on, 1.5.26 paints `.locbtn` INSTEAD of
        // `.eventlocationtext` (`event-popup.js:39-42`) — `padding:7px 10px`, a 1.35 line box and
        // the 12 px `.hint` line under it (`popups-alerts-maps.css:70-77`).
        let bh = if crate::data::map::enabled() {
            2.0 + 14.0 + lines.len().max(1) as f64 * loc_lh() + 4.0 + 15.0
        } else {
            (2.0 + 18.0 + lines.len().max(1) as f64 * LOC_LH).max(54.0)
        };
        // `by` is the ITEM top: the label sits there and the bounded value box starts `KEY_LH+4` below it.
        items.push(MetaItem { key_label: "Location".into(), lines, bx: 0.0, by: 0.0, bw: w, bh, inside: false, pad: 0.0 });
        prev_h = KEY_LH + 4.0 + bh;
        row_h = prev_h;
        n += 1;
    }
    if !facts.calendar.is_empty() {
        let col = col_of(n);
        // `.eventcalendar`: 1px border + `8px 10px` padding + `min-height:58px`, a centred column
        // holding the label (12.1 px) + its 4 px margin + the name (20.06 px).
        let mut bh = 58.0_f64.max(2.0 + 16.0 + KEY_LH + 4.0 + NAME_LH);
        let top = if stacked && n > 0 { prev_h + 8.0 } else { 0.0 };
        // `align-items:stretch`: in the desktop grid the calendar's own div fills the row the
        // taller location item sets (evpop2: 78 px, not its 58 px min-height). Stacked keeps 58.
        if !stacked && n > 0 {
            bh = bh.max(prev_h);
        }
        let pad = ((bh - 2.0 - 16.0) - (KEY_LH + 4.0 + NAME_LH)).max(0.0) / 2.0;
        items.push(MetaItem { key_label: "Calendar".into(), lines: vec![facts.calendar.clone()], bx: if col == 1 { cols[0] + gap } else { 0.0 }, by: top, bw: cols[col], bh, inside: true, pad });
        row_h = row_h.max(top + bh);
    }
    if items.is_empty() {
        return None;
    }
    Some(MetaRow { items, row_h, locbtn: None })
}

/// Paint one `.eventmetaitem`: `.eventmetakey` plus its value. Location: label above a bordered
/// `.eventlocationtext` span. Calendar: `.eventcalendar` IS the bordered box (padding `8px 10px`,
/// centred column) with the label and `.eventcalname` inside it (`event-popup-compact.css:24-28`).
pub(super) fn paint_meta(b: &mut Builder, row: &mut MetaRow, tk: &super::popup_event::Tokens, rp: &mut Replay, key: &str, ox: f64, y: f64) -> Option<[f64; 4]> {
    let mut locbtn = None;
    for (i, it) in row.items.iter().enumerate() {
        // The CLASS follows the DOM node, not the slot: a calendar-only event puts its calendar
        // row in the grid's first track and the owner key must still say `.eventcalendar`.
        let cls: &[&str] = if it.inside { &["eventmetaitem", "eventcalendar"] } else { &["eventmetaitem", "eventlocation"] };
        let item_key = format!("{key}>{}", seg("div", cls, None, i));
        // `.eventmetakey`: mono 11 / 800, `.07em` tracking, uppercase, `var(--dimmer)`,
        // `margin:0 0 4px 1px` (`event-popup-compact.css:19-23`).
        let label = mk_style(&tk.dimmer, [0.0; 4], four(""), [0.0; 4], "", FontStyle {
            family: MONO_VAR_STACK.into(), size: 11.0, weight: "800".into(), style: "normal".into(),
            letter_spacing: 0.77, line_height: format!("{KEY_LH}").into(), text_transform: "uppercase".into(),
            text_align: "start".into(), white_space: "nowrap".into(), text_overflow: "clip".into(),
        });
        let bx = ox + it.bx;
        let top = y + it.by;
        let kl = format!("{item_key}>{}~t0", seg("span", &["eventmetakey"], None, 0));
        let utext = it.key_label.to_uppercase();
        if it.inside {
            // The calendar row's own div is the box; the label is its first padded child.
            b.push_box([bx, top, it.bw, it.bh], &mk_style("rgba(255,255,255,0.035)", [1.0; 4], four(&tk.line_soft), [9.0; 4], "", font(MONO_VAR_STACK, 17.0, "400", BODY_LH)), &item_key);
            let content = top + 1.0 + 8.0 + it.pad;
            paint_run_style(b, &label, &kl, [bx + 11.0, content, 80.0, KEY_LH], KEY_LH, &utext, rp);
            let vkey = format!("{item_key}>{}", seg("span", &["eventcalname"], None, 1));
            paint_run(b, &format!("{vkey}~t0"), &tk.fg, SANS, 17.0, "750", NAME_LH, bx + 10.0, content + KEY_LH + 4.0, &it.lines[0], rp);
            continue;
        }
        paint_run_style(b, &label, &kl, [bx + 1.0, top, 80.0, KEY_LH], KEY_LH, &utext, rp);
        // `.eventlocationtext` (padding `9px 10px`, min-height 54): 1px `var(--line-soft)`,
        // 9 radius, `rgba(255,255,255,.035)` (`event-popup-compact.css:29-33`).
        let by = top + KEY_LH + 4.0;
        if crate::data::map::enabled() {
            // F21 — `eventPopupDetails`' interactive branch (`event-popup.js:39-42`): the location
            // becomes a BUTTON that opens the full-screen map. `padding:7px 10px`, radius 8,
            // `var(--line-soft)`, `rgba(255,255,255,.055)`, the 12 px accent `.hint` under it.
            let btn_key = format!("{item_key}>{}", seg("button", &["locbtn"], None, 1));
            b.push_box([bx, by, it.bw, it.bh], &mk_style("rgba(255,255,255,0.055)", [1.0; 4], four(&tk.line_soft), [8.0; 4], "", font(SANS, 17.0, "400", LOCBTN_LH)), &btn_key);
            for (j, line) in it.lines.iter().enumerate() {
                paint_run(b, &format!("{btn_key}~t{j}"), &tk.fg, SANS, 17.0, "400", LOCBTN_LH, bx + 11.0, by + 1.0 + 7.0 + j as f64 * LOCBTN_LH, line, rp);
            }
            let hy = by + 1.0 + 7.0 + it.lines.len().max(1) as f64 * LOCBTN_LH + 4.0;
            let hkey = format!("{btn_key}>{}~t0", seg("span", &["hint"], None, 2));
            paint_run(b, &hkey, &tk.accent, MONO_VAR_STACK, 12.0, "400", 15.0, bx + 11.0, hy, LOCBTN_HINT, rp);
            locbtn = Some([bx, by, it.bw, it.bh]);
            continue;
        }
        let vkey = format!("{item_key}>{}", seg("span", &["eventlocationtext"], None, 1));
        b.push_box([bx, by, it.bw, it.bh], &mk_style("rgba(255,255,255,0.035)", [1.0; 4], four(&tk.line_soft), [9.0; 4], "", font(MONO_VAR_STACK, 17.0, "400", BODY_LH)), &vkey);
        for (j, line) in it.lines.iter().enumerate() {
            paint_run(b, &format!("{vkey}~t{j}"), &tk.fg, SANS, 17.0, "400", LOC_LH, bx + 11.0, by + 1.0 + 9.0 + j as f64 * LOC_LH, line, rp);
        }
    }
    row.locbtn = locbtn;
    locbtn
}
