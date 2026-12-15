//! The day popup's LIST view (`dtBuildListView`, `event-popup.js:308-322`): a `div.dt-list`
//! holding one `button.dt-list-card` per event, in `list_order` (all-day first, then start, end,
//! title). Each card is `div.dt-list-top` > (`div.dt-list-title`, `div.dt-list-time`) where the
//! time reads `All day` for an all-day row and the day-segment range otherwise
//! (`dtBuildListCard`, `:277-303`; `dtTimeRangeText`, `:154-157`).
//!
//! An ALL-DAY-ONLY day opens on this view (`initial`, `day-popup.js:145`) and its view bar has no
//! Timeline button (`dtBuildViewBar(…, model.timed.length > 0)`, `event-popup.js:335-349`), so a
//! day of nothing but all-day events is exactly this list.
//!
//! Split out of `popup_day` for the source-size guard. `day_boxes::list_boxes` owns the geometry;
//! the numbers come from `dashboard/day-timeline-popup.css:106-118` and are STRUCTURE (the live
//! device capture `fixtures/day.json` agrees on card width and the 10px stack — see `list_boxes`).
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::launcher::LPU;
use crate::render::Replay;
use crate::visual::styles::FontStyle;

use super::keys::seg;
use super::popup_day::{four, mk_style, paint_run, quad, r, Frame, Tokens};
use super::Builder;

/// Paint `.dt-list` and its cards. `vc_key` is the `.dt-viewcontent` owner key (`popup_view`);
/// `rows` is `DayText::list_rows` — `(payload index, title, time text)` in list order.
pub(super) fn paint(
    b: &mut Builder,
    tk: &Tokens,
    _f: &Frame,
    plain: &FontStyle,
    lg: &crate::layout::day_boxes::ListGeom,
    vc_key: &str,
    rows: &[(usize, String, String)],
    day: &super::day_text::DayText,
    rp: &mut Replay,
) {
    let list = lg.list;
    let list_key = format!("{vc_key}>{}", seg("div", &["dt-list"], None, 0));
    // `.dt-list` itself paints nothing (`display:flex;flex-direction:column;gap:10px`, `:106`): the
    // box is pushed transparent so the subtree keeps an owner and a clip, the same way `.dt-hours`
    // carries a structural box.
    b.push_box(r(list[0], list[1], list[2], list[3]), &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &list_key);
    b.push_clip(r(list[0], list[1], list[2], list[3]));

    // `button.dt-list-card` (`:107-114`): `padding:12px 13px`, 1px `rgba(127,214,168,.32)` border,
    // 6px `var(--accent)` left border, radius 12 + `0 1px 2px` shadow (`:107-114`; D52 dropped the
    // Lite radius-3 / no-shadow override, `:127-129`),
    // `rgba(127,214,168,.10)` background. Both border colours and the background are OVERRIDDEN by
    // `dtApplyCardColor(card, dtEventColor(ev), "list", model)` (`event-popup.js:281`): the stock
    // green above only paints for a card whose tint does not replace it at all — every list card
    // here goes through `popup_tint`, so these literals are documentation, not the paint.
    let (rad, shadow) = (12.0, "0 1px 2px rgba(0,0,0,0.16)");
    for (k, ((idx, title, time), card)) in rows.iter().zip(lg.cards.iter()).enumerate() {
        let tn = super::popup_tint::tint(&day.cal_color(*idx), super::popup_tint::Kind::List, tk);
        let card_style = mk_style(&tn.bg, [1.0, 1.0, 1.0, 6.0],
            quad(&tn.border, &tn.border, &tn.border, &tn.border), [rad; 4], shadow, plain.clone());
        let key = format!("{list_key}>{}", seg("button", &["dt-list-card"], None, k));
        b.push_box(r(card[0], card[1], card[2], card[3]), &card_style, &key);
        b.push_clip(r(card[0] + LPU, card[1] + LPU, card[2] - 2 * LPU, card[3] - 2 * LPU));
        // `.dt-list-top` is a flex row (`:115`): the title at its start, the time at its end. The
        // card's content box starts after the 6px left border + 13px padding and the 1px top
        // border + 12px padding (`:107`).
        let top = format!("{key}>{}", seg("div", &["dt-list-top"], None, 0));
        let (x, y) = (card[0] as f64 / 64.0 + 19.0, card[1] as f64 / 64.0 + 13.0);
        // `.dt-list-title`: 19px/1.18 800 `var(--fg)`, one clipped line (`:116`; the kiosk paints
        // single-line runs, `nowrap`).
        // `.dt-list-title{font-size:19px}` -> `17px` under 900 px (`:116,172`); `1.18` leading.
        let title_lh = (lg.title_fs * 1.18).floor();
        paint_run(b, &format!("{top}>{}~t0", seg("div", &["dt-list-title"], None, 0)), &tk.fg, "Libre Franklin", lg.title_fs, "800", title_lh, x, y, title, rp);
        // `.dt-list-time`: mono 13/800 `var(--dim)`, right-aligned (`:117`), line box inherited
        // from `#popbody`'s 1.35 (`:13`) — placed from the row's right edge (card width - 13px
        // padding - 1px border). WebKit hints a MONO run's advance to whole CSS px (`mono_run`
        // documents the same hint for the toggle): the capture's `09:00 – 10:30` is 104 px and
        // `All day` is 56 px, i.e. 8 px per glyph, not the 7.8 the face measures un-hinted.
        let m = rp.measure_cached(time, MONO_VAR_STACK, 800, lg.time_fs as f32, 0.0);
        let n = time.chars().count().max(1) as f64;
        let tw = n * (m.width as f64 / n).round();
        // `@media(max-width:640px)`: `.dt-list-top{flex-direction:column;gap:5px}` +
        // `.dt-list-time{text-align:left}` (`day-timeline-popup.css:176-177`) — the time drops
        // under the title, at the content box's left edge, one 5 px gap below it.
        // The wide branch keeps its captured 17.55 exactly; the small branches use the LU value.
        let time_lh = if lg.time_fs == 13.0 { 17.55 } else { lg.time_lh as f64 / 64.0 };
        let (tx, ty) = if lg.compact {
            (x, y + title_lh + 5.0)
        } else {
            (card[0] as f64 / 64.0 + card[2] as f64 / 64.0 - 14.0 - tw, y)
        };
        paint_run(b, &format!("{top}>{}~t0", seg("div", &["dt-list-time"], None, 1)), &tk.dim, MONO_VAR_STACK, lg.time_fs, "800", time_lh, tx, ty, time, rp);
        // `.dt-list-meta` (`:118`): `margin-top:6px`, a 15 px line box holding `.dt-card-cal`
        // (`:49-52`, mono 12/1.25) whose `.dt-card-dot` is the 8 px accent pill (`:54`) at the
        // content-box left, centred in that line: card top + 1 border + 12 padding + 22 title
        // line + 6 margin + (15 - 8)/2 = +44.5 px — the capture's offset in both
        // `daylist_1920x1080` (392 → 436.5) and `dayallday_1920x1080` (550 → 594.5). The row's
        // NAME span has no source in the day payload (no `cal` object), so only the box that the
        // block model needs is painted — the same exclusion `tests/popup_day.rs` makes for
        // `div.dt-card-cal>span` runs.
        let meta = format!("{key}>{}", seg("div", &["dt-list-meta"], None, 1));
        let cal = format!("{meta}>{}", seg("div", &["dt-card-cal"], None, 0));
        let dot = format!("{cal}>{}", seg("span", &["dt-card-dot"], None, 0));
        let dsh = "inset 0 0 0 1px rgba(255,255,255,0.35)";
        // `.dt-card-dot` is `dtEventColor(ev)` (`event-popup.js:257`), the card's calendar colour.
        // Wide: 1 border + 12 padding + 22 title + 6 margin + (15-8)/2 = +44.5. Compact adds the
        // stacked time line (+5 gap + 17.55) and uses the 11 px label's 13.75 px line box
        // (`:179`); the dot stays centred in that shorter line.
        let dot_dy = if lg.compact {
            let tl = time_lh;
            let ml = crate::layout::day_boxes::list_meta_h_compact() as f64 / 64.0;
            1.0 + 12.0 + title_lh + 5.0 + tl + 6.0 + (ml - 8.0) / 2.0
        } else {
            44.5
        };
        b.push_box([card[0] as f64 / 64.0 + 19.0, card[1] as f64 / 64.0 + dot_dy, 8.0, 8.0], &mk_style(&tn.dot, [0.0; 4], four(""), [999.0; 4], dsh, plain.clone()), &dot);
        b.pop_clip();
    }
    b.pop_clip();
}
