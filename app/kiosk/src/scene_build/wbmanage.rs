//! F18c — `#pop.calendarrecurringmanage`: the RECURRING-EVENT MANAGE popup
//! (`calendarWritebackRecurringManage`, `app/ui/js/calendar-writeback.js:78-104`), painted 1:1 from
//! `app/ui/css/dashboard/calendar-writeback.css:76-82` + the generic `#pop` shell.
//!
//! ## What 1.5.26 paints (`:78-104`)
//! `popupOpenTransaction({mode:"calendarrecurringmanage",title:"Manage recurring event",
//! when:<FMT.popDay of the occurrence>})`, then a `section.calendar-writeback-recurring` holding, in
//! DOM order: the scope note, the "This occurrence" card (`h3`, one `p`, and — per capability — the
//! `Edit this occurrence` / `Skip this occurrence` pair), the "Entire series" card (`h3`, then
//! either the edit copy + `Edit entire series`, or the advanced-repeat note), and the
//! `Back to event` row. Which buttons exist is the capability, not the event:
//! * `canOccurrenceEdit` -> `Edit this occurrence` (opens the form in `scope:"occurrence"`),
//! * `canSkip` -> `Skip this occurrence` (opens `calendarWritebackConfirm(ev,"skip",occurrenceMs)`),
//! * `canSeriesEdit` -> `Edit entire series` (opens the form in `scope:"series"`), else the note.
//!
//! ## Geometry (proven by `fixtures/visual/scenes/calrecur_1920x1080.json`)
//! Shell: `#pop{max-width:560px}` + `#pop.calendarrecurringmanage{width:min(94vw,720px)}` => 560 px
//! at every kiosk viewport; `#pophead{padding:18px 20px 14px}`, title 26/1.25 (32), `#popwhen`
//! mono 19 + 8 margin, `#popbody{padding:18px 24px 24px;font-size:18;line-height:1.55;
//! color:var(--dim)}` with the writeback override `padding-bottom:18px`.
//! Body: `.calendar-writeback-recurring{display:grid;gap:13px}`, each scope card
//! `.calendar-writeback-recurring-scope{display:grid;gap:9px;padding:12px;border:1px;
//! border-radius:12}` — `h3{font-size:15}` inherits the 1.55 line box (floor 23.25 -> 23) and
//! `#popbody`'s dim colour, `p{font-size:13;line-height:1.4}` (floor 18.2 -> 18), buttons 47 px
//! (`min-height:46` under a 27.9 content line). `Back to event` sits in
//! `.calendar-writeback-form-actions{padding-top:4}` so its box starts 4 px below the last card's
//! grid gap.
use std::sync::Arc;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::StyleTable;

use super::keys::seg;
use super::paint::wrap_lines;
use super::popup_event::SANS;
use super::simplepop_style::{box_rect, font, four, measure, mk_style, quad, Tokens};
use super::wbform_paint::{btn_w, normal, text, BTN_H, CLOSE_SIDE, TITLE_FS, TITLE_LH};
use super::Builder;

/// The four buttons the popup can paint (ids the router's `press` switch agrees on).
pub const B_OCCURRENCE: u16 = 60;
pub const B_SKIP: u16 = 61;
pub const B_SERIES: u16 = 62;
pub const B_BACK: u16 = 63;

/// `#pop.calendarrecurringmanage #popbody{padding-bottom:18px}`.
pub const BODY_PAD_BOTTOM: f64 = 18.0;
/// `.calendar-writeback-recurring{gap:13px}`.
pub const ROOT_GAP: f64 = 13.0;
/// `.calendar-writeback-recurring-scope{gap:9px;padding:12px;border:1px}`.
pub const CARD_GAP: f64 = 9.0;
pub const CARD_PAD: f64 = 12.0;
/// `.calendar-writeback-recurring-scope h3{font-size:15}` under a unitless 1.55 line box.
pub const H3_FS: f64 = 15.0;
pub const H3_LH: f64 = 23.0;
/// `.calendar-writeback-recurring-scope p{font-size:13px;line-height:1.4}` -> floor(18.2) = 18.
pub const P_FS: f64 = 13.0;
pub const P_LH: f64 = 18.0;
/// `.calendar-writeback-note{font-size:13px;line-height:1.35}` -> floor(17.55) = 17.
pub const NOTE_LH: f64 = 17.0;
/// `.calendar-writeback-form-actions{padding-top:4px}`.
pub const TAIL_PAD: f64 = 4.0;

/// The popup's own strings (`calendar-writeback.js:82-102`), verbatim.
pub const NOTE: &str = "Choose whether this change affects only the selected occurrence or the repeating series.";
pub const OCC_H3: &str = "This occurrence";
pub const SERIES_H3: &str = "Entire series";
pub const SERIES_COPY: &str = "Change the title, date, time, location, or notes for this simple repeating series. Its repeat rule stays unchanged.";
pub const SERIES_NOTE: &str = "This series has an advanced repeat pattern. You can change this occurrence here; manage the repeating rule in Google, iCloud, or its original calendar app.";
pub const BACK: &str = "Back to event";

/// The built surface: painted items, the panel/close rects read back off them, and every button box
/// the router hit-tests (so a press never re-derives a rect).
pub struct WbManage {
    pub items: Vec<Arc<Item>>,
    pub panel: [f64; 4],
    pub close: Option<[f64; 4]>,
    pub buttons: Vec<(u16, [f64; 4])>,
    pub content_h: f64,
}

/// The capability slice this surface reads (the same `kiosk::calwrite::Cap` the event popup used).
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub occurrence_edit: bool,
    pub skip: bool,
    pub series_edit: bool,
}

impl Caps {
    fn occurrence_row(self) -> bool {
        self.occurrence_edit || self.skip
    }
    fn series_row(self) -> bool {
        self.series_edit
    }
}

fn lu(v: f64) -> f64 {
    (v * 64.0) as i64 as f64 / 64.0
}

/// The occurrence label (`FMT.popDay.format(new Date(occurrenceMs||+ev.start))`), e.g. "Thu, Nov 19".
pub fn occurrence_label(z: &crate::time::tz::Zone, occurrence_ms: i64, start_ms: i64) -> String {
    super::popup_event::pop_day(z, if occurrence_ms > 0 { occurrence_ms } else { start_ms })
}

/// One scope card's height: 1+1 border, 12+12 padding, the h3 line, 9 gap, the copy lines and —
/// when the card paints an action row — 9 gap + 47 button.
fn card_h(copy_lines: f64, row: bool) -> f64 {
    2.0 + 2.0 * CARD_PAD + H3_LH + CARD_GAP + copy_lines * P_LH + if row { CARD_GAP + BTN_H } else { 0.0 }
}

pub fn build(label: &str, caps: Caps, table: &StyleTable, base: &crate::render::Scene, rp: &mut Replay) -> WbManage {
    let tk = Tokens::of(table);
    let (vw, vh, body_root) = super::popup_alert::frame_of(base, table);
    let w = (0.94 * vw).min(720.0).min(560.0);
    let (hpad, bpad) = (20.0, 24.0);
    let inner = w - 2.0 - 2.0 * bpad;
    let title = "Manage recurring event";
    let title_w = (w - 2.0 - 2.0 * hpad - CLOSE_SIDE - 16.0).max(40.0);
    let mut title_lines = wrap_lines(title, title_w, &mut |s| measure(rp, s, SANS, 700, TITLE_FS));
    if title_lines.is_empty() {
        title_lines.push(title.to_string());
    }
    let top_h = (title_lines.len() as f64 * TITLE_LH).max(CLOSE_SIDE - 4.0);
    let when_box = normal(rp, MONO_VAR_STACK, 400, 19.0);
    let head_h = 18.0 + top_h + 8.0 + when_box + 14.0 + 1.0;

    // `.calendar-writeback-recurring-scope`'s content width: the card's own 1 px border + 12 padding.
    let card_w = inner - 2.0 - 2.0 * CARD_PAD;
    let wrap = |s: &str, px: f64, weight: u32, rp: &mut Replay| wrap_lines(s, card_w, &mut |t| measure(rp, t, SANS, weight, px)).len().max(1) as f64;
    let note_lines = wrap_lines(NOTE, inner, &mut |s| measure(rp, s, SANS, 400, P_FS)).len().max(1) as f64;
    let occ_copy = format!("{label} only. Future occurrences stay unchanged.");
    let occ_lines = wrap(&occ_copy, P_FS, 400, rp);
    let series_body = if caps.series_edit { SERIES_COPY.to_string() } else { SERIES_NOTE.to_string() };
    let series_lines = wrap(&series_body, P_FS, 400, rp);

    let h_note = note_lines * NOTE_LH;
    let h_occ = card_h(occ_lines, caps.occurrence_row());
    let h_series = card_h(series_lines, caps.series_row());
    let h_tail = TAIL_PAD + BTN_H;
    let body_h = h_note + ROOT_GAP + h_occ + ROOT_GAP + h_series + ROOT_GAP + h_tail;
    let total_h = lu(2.0 + head_h + 18.0 + body_h + BODY_PAD_BOTTOM).min(lu(0.82 * vh));
    let panel_x = (vw - w) * 0.5;
    let panel_y = lu((vh - total_h) * 0.5);

    let mut b = Builder::new(vw, vh);
    let pop = format!("{body_root}>{}", seg("div", &["show"], Some("scrim"), 7));
    let panel = format!("{pop}>{}", seg("div", &["calendarrecurringmanage"], Some("pop"), 0));
    let plain = font(MONO_VAR_STACK, 17.0, "400", 17.0);
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box([panel_x, panel_y, w, total_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], "0 16px 60px rgba(0,0,0,0.48)", plain.clone()), &panel);

    b.push_clip([panel_x + 1.0, panel_y + 1.0, w - 2.0, total_h - 2.0]);
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    let head_y = panel_y + 1.0;
    b.push_box([panel_x + 1.0, head_y, w - 2.0, head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], "0 8px 18px rgba(0,0,0,0.14)", plain.clone()), &head);
    let top = format!("{head}>{}", seg("div", &[], Some("poptop"), 0));
    let tx = panel_x + 1.0 + hpad;
    for (i, line) in title_lines.iter().enumerate() {
        let key = format!("{top}>{}~t{i}", seg("div", &[], Some("poptitle"), 0));
        text(&mut b, &key, &tk.fg, SANS, TITLE_FS, 700, TITLE_LH, tx, head_y + 18.0 + i as f64 * TITLE_LH, line, rp);
    }
    let close = format!("{top}>{}", seg("button", &[], Some("popclose"), 0));
    let close_r = [panel_x + w - 1.0 - hpad - CLOSE_SIDE + 4.0, head_y + 18.0 - 4.0, CLOSE_SIDE, CLOSE_SIDE];
    b.push_box(close_r, &mk_style("rgba(255,255,255,0.055)", [1.0; 4], four(&tk.line_soft), [999.0; 4], "", plain.clone()), &close);
    text(&mut b, &format!("{close}~t0"), &tk.dim, SANS, 22.0, 400, 22.0, close_r[0] + 14.0, close_r[1] + 12.0, "\u{d7}", rp);
    let when_key = format!("{head}>{}~t0", seg("div", &[], Some("popwhen"), 1));
    text(&mut b, &when_key, &tk.dim, MONO_VAR_STACK, 19.0, 400, when_box, tx, head_y + 18.0 + top_h + 8.0, label, rp);
    b.pop_clip();

    b.push_clip([panel_x + 1.0, head_y + head_h, w - 2.0, (total_h - 2.0 - head_h).max(0.0)]);
    let body_key = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    let root = format!("{body_key}>{}", seg("section", &["calendar-writeback-recurring"], None, 0));
    let ox = panel_x + 1.0 + bpad;
    let mut y = head_y + head_h + 18.0;
    let mut buttons: Vec<(u16, [f64; 4])> = Vec::new();
    // The scope note (`p.calendar-writeback-note`, 13/1.35).
    for (i, line) in wrap_lines(NOTE, inner, &mut |s| measure(rp, s, SANS, 400, P_FS)).iter().enumerate() {
        text(&mut b, &format!("{root}>{}~t{i}", seg("p", &["calendar-writeback-note"], None, 0)), &tk.dim, SANS, P_FS, 400, NOTE_LH, ox, y + i as f64 * NOTE_LH, line, rp);
    }
    y += h_note + ROOT_GAP;

    // The two scope cards, in DOM order.
    for (idx, (h3, body, lines, h, row)) in [
        (OCC_H3, occ_copy.clone(), occ_lines, h_occ, caps.occurrence_row()),
        (SERIES_H3, series_body.clone(), series_lines, h_series, caps.series_row()),
    ]
    .iter()
    .enumerate()
    {
        let card = format!("{root}>{}", seg("section", &["calendar-writeback-recurring-scope"], None, idx));
        b.push_box([ox, y, inner, *h], &mk_style(&tk.panel2, [1.0; 4], four(&tk.line_soft), [12.0; 4], "", font(SANS, 18.0, "400", 27.0)), &card);
        let cx = ox + 1.0 + CARD_PAD;
        let cy = y + 1.0 + CARD_PAD;
        text(&mut b, &format!("{card}>{}~t0", seg("h3", &[], None, 0)), &tk.dim, SANS, H3_FS, 700, H3_LH, cx, cy, h3, rp);
        let py = cy + H3_LH + CARD_GAP;
        let cls: &[&str] = if idx == 1 && !caps.series_edit { &["calendar-writeback-note"] } else { &[] };
        let pkey = format!("{card}>{}", seg("p", cls, None, 0));
        for (i, line) in wrap_lines(body, card_w, &mut |s| measure(rp, s, SANS, 400, P_FS)).iter().enumerate() {
            let k = format!("{pkey}~t{i}");
            text(&mut b, &k, &tk.dim, SANS, P_FS, 400, P_LH, cx, py + i as f64 * P_LH, line, rp);
        }
        if *row {
            let rkey = format!("{card}>{}", seg("div", &["calendar-writeback-action-row"], None, 0));
            let by = py + lines * P_LH + CARD_GAP;
            let mut bx = cx;
            let items: &[(u16, &str, bool)] = if idx == 0 {
                &[(B_OCCURRENCE, "Edit this occurrence", true), (B_SKIP, "Skip this occurrence", false)]
            } else {
                &[(B_SERIES, "Edit entire series", false)]
            };
            for (bi, (id, lbl, primary)) in items.iter().filter(|(id, _, _)| {
                if *id == B_OCCURRENCE { caps.occurrence_edit } else if *id == B_SKIP { caps.skip } else { caps.series_edit }
            }).enumerate() {
                let bw = btn_w(rp, lbl);
                let r = [bx, by, bw, BTN_H];
                let cls: &[&str] = if *primary { &["calendar-writeback-btn", "primary"] } else { &["calendar-writeback-btn"] };
                let bk = format!("{rkey}>{}", seg("button", cls, None, bi));
                let (bc, fg) = if *primary { (&tk.accent, &tk.accent) } else { (&tk.line_soft, &tk.fg) };
                b.push_box(r, &mk_style(&tk.card, [1.0; 4], four(bc), [10.0; 4], "", font(SANS, 18.0, "760", 27.0)), &bk);
                text(&mut b, &format!("{bk}~t0"), fg, SANS, 18.0, 760, 27.0, bx + 14.0, by + 10.0, lbl, rp);
                let _ = id;
                buttons.push((*id, r));
                bx += bw + 8.0;
            }
        }
        y += *h + ROOT_GAP;
    }

    // `.calendar-writeback-form-actions{padding-top:4px}` with the single `Back to event` button.
    let tail = format!("{root}>{}", seg("div", &["calendar-writeback-form-actions"], None, 0));
    let by = y + TAIL_PAD;
    let bw = btn_w(rp, BACK);
    let bk = format!("{tail}>{}", seg("button", &["calendar-writeback-btn"], None, 0));
    b.push_box([ox, by, bw, BTN_H], &mk_style(&tk.card, [1.0; 4], four(&tk.line_soft), [10.0; 4], "", font(SANS, 18.0, "760", 27.0)), &bk);
    text(&mut b, &format!("{bk}~t0"), &tk.fg, SANS, 18.0, 760, 27.0, ox + 14.0, by + 10.0, BACK, rp);
    buttons.push((B_BACK, [ox, by, bw, BTN_H]));
    b.pop_clip();

    let items = b.into_items();
    let panel_r = box_rect(&items, "div.calendarrecurringmanage#pop[0]").unwrap_or([panel_x, panel_y, w, total_h]);
    WbManage { close: box_rect(&items, "button#popclose[0]"), panel: panel_r, buttons, items, content_h: total_h }
}
