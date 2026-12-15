//! F18 — `#pop.calendarconfirm`: the delete confirmation (`calendarWritebackConfirm`,
//! `app/ui/js/calendar-writeback.js:146-172`) painted 1:1 from
//! `app/ui/css/dashboard/calendar-writeback.css` (`#pop.calendarconfirm{width:min(94vw,720px)}`,
//! `.calendar-writeback-confirm{display:grid;gap:14px}`, `.calendar-writeback-confirm
//! p{line-height:1.42}`, the two-button `.calendar-writeback-action-row`, and — on a rejected
//! write — the `.calendar-writeback-note.error` row). Split from `wbform.rs` for the 400-line
//! size guard.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;
use crate::visual::styles::StyleTable;

use super::keys::seg;
use super::paint::wrap_lines;
use super::popup_event::SANS;
use super::simplepop_style::{box_rect, font, four, measure, mk_style, quad, Tokens};
use super::wbform::{WbForm, B_DELETE, B_KEEP};
use super::wbform_paint::{normal, text, BTN_H, CLOSE_SIDE, TITLE_FS, TITLE_LH};
use super::Builder;


/// `#pop.calendarconfirm`: one wrapped `p`, the two-button row (`calendar-writeback.css:19-22`)
/// and, when a write was rejected, the error note the JS appends to the panel root.
/// `danger` is the second button's own label — `Delete permanently` for a delete, `Skip this date`
/// for `calendarWritebackConfirm(ev,"skip",…)` (`calendar-writeback.js:151`).
///
/// The note is 1.5.26's `calendarWritebackShowError` (`calendar-writeback.js:50-53`):
/// `el("div","calendar-writeback-note error",message)` appended to the panel root, painted by
/// `.calendar-writeback-note.error{display:grid;gap:4px;padding:10px 12px;border:1px solid
/// var(--danger);border-left:4px solid var(--danger);border-radius:10px;background:var(--panel);
/// color:var(--fg)}` at `13px/1.38` (`calendar-writeback.css:5-8`). The JS removes it after 6 s;
/// the native panel keeps it until the surface closes (no timer in a pure paint).
pub fn build_confirm(title: &str, copy: &str, danger: &str, note: Option<&str>, table: &StyleTable, base: &crate::render::Scene, rp: &mut Replay) -> WbForm {
    let tk = Tokens::of(table);
    let (vw, vh, body_root) = super::popup_alert::frame_of(base, table);
    let w = (0.94 * vw).min(720.0).min(560.0);
    let hpad = 20.0;
    let bpad = 24.0;
    let inner = w - 2.0 - 2.0 * bpad;
    let mut title_lines = wrap_lines(title, (w - 2.0 - 2.0 * hpad - CLOSE_SIDE - 16.0).max(40.0), &mut |s| rp.measure_cached(s, SANS, 700, TITLE_FS as f32, 0.0).width as f64);
    if title_lines.is_empty() {
        title_lines.push(title.to_string());
    }
    let top_h = (title_lines.len() as f64 * TITLE_LH).max(CLOSE_SIDE - 4.0);
    let when_box = normal(rp, MONO_VAR_STACK, 400, 19.0);
    let head_h = 18.0 + top_h + 8.0 + when_box + 14.0 + 1.0;
    let p_lh = 26.0; // 18 * 1.42 = 25.56 FLOORED
    let lines = wrap_lines(copy, inner, &mut |s| rp.measure_cached(s, SANS, 400, 18.0, 0.0).width as f64);
    // The error note is its own grid row BELOW the action row (JS appends it to the root after
    // the buttons), 10 px padding + a 1 px border top and bottom, copy at 13 px / 1.38.
    let note_lh = 18.0; // 13 * 1.38 = 17.94 FLOORED
    let note_lines = note
        .map(|n| wrap_lines(n, inner - 2.0 - 24.0, &mut |s| rp.measure_cached(s, SANS, 400, 13.0, 0.0).width as f64))
        .unwrap_or_default();
    let note_h = if note.is_some() { note_lines.len() as f64 * note_lh + 20.0 + 2.0 } else { 0.0 };
    let note_gap = if note.is_some() { 14.0 } else { 0.0 };
    let body_h = lines.len() as f64 * p_lh + 14.0 + BTN_H + note_gap + note_h;
    let total_h = (2.0 + head_h + 18.0 + body_h + 18.0).min(0.82 * vh);
    let panel_x = (vw - w) * 0.5;
    let panel_y = (vh - total_h) * 0.5;
    let mut b = Builder::new(vw, vh);
    let pop = format!("{body_root}>{}", seg("div", &["show"], Some("scrim"), 7));
    let panel = format!("{pop}>{}", seg("div", &["calendarconfirm"], Some("pop"), 0));
    let plain = font(MONO_VAR_STACK, 17.0, "400", 17.0);
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box([panel_x, panel_y, w, total_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);
    b.push_clip([panel_x + 1.0, panel_y + 1.0, w - 2.0, total_h - 2.0]);
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    let head_y = panel_y + 1.0;
    b.push_box([panel_x + 1.0, head_y, w - 2.0, head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], tk.lt.head_shadow(), plain.clone()), &head);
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
    text(&mut b, &format!("{head}>{}~t0", seg("div", &[], Some("popwhen"), 1)), &tk.dim, MONO_VAR_STACK, 19.0, 400, when_box, tx, head_y + 18.0 + top_h + 8.0, "Calendar change", rp);
    b.pop_clip();
    b.push_clip([panel_x + 1.0, head_y + head_h, w - 2.0, (total_h - 2.0 - head_h).max(0.0)]);
    let body_key = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    let root = format!("{body_key}>{}", seg("div", &["calendar-writeback-confirm"], None, 0));
    let ox = panel_x + 1.0 + bpad;
    let mut y = head_y + head_h + 18.0;
    for (i, line) in lines.iter().enumerate() {
        text(&mut b, &format!("{root}>{}~t{i}", seg("p", &[], None, 0)), &tk.fg, SANS, 18.0, 400, p_lh, ox, y + i as f64 * p_lh, line, rp);
    }
    y += lines.len() as f64 * p_lh + 14.0;
    let row = format!("{root}>{}", seg("div", &["calendar-writeback-action-row"], None, 1));
    let mut bx = ox;
    let mut buttons = Vec::new();
    for (i, (id, label, cls, color)) in [(B_KEEP, "Keep event", "", &tk.fg), (B_DELETE, danger, "danger", &tk.danger)].iter().enumerate() {
        let bw = 2.0 + 26.0 + measure(rp, label, SANS, 760, 17.0);
        let bk = format!("{row}>{}", seg("button", &["calendar-writeback-btn", cls], None, i));
        b.push_box([bx, y, bw, BTN_H], &mk_style(&tk.card, [1.0; 4], four(if *cls == "danger" { &tk.danger } else { &tk.line_soft }), [10.0; 4], "", font(SANS, 17.0, "400", 23.0)), &bk);
        text(&mut b, &format!("{bk}~t0"), color, SANS, 17.0, 760, 23.0, bx + 14.0, y + 11.5, label, rp);
        buttons.push((*id, [bx, y, bw, BTN_H]));
        bx += bw + 8.0;
    }
    if note.is_some() {
        let ny = y + BTN_H + 14.0;
        let note_key = format!("{root}>{}", seg("div", &["calendar-writeback-note", "error"], None, 2));
        b.push_box([ox, ny, inner, note_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.danger), [10.0; 4], "", plain.clone()), &note_key);
        let bar = format!("{note_key}>{}~bar", seg("div", &[], None, 0));
        b.push_box([ox, ny, 4.0, note_h], &mk_style(&tk.danger, [1.0, 0.0, 1.0, 0.0], four(""), [10.0; 4], "", plain.clone()), &bar);
        for (i, line) in note_lines.iter().enumerate() {
            text(&mut b, &format!("{note_key}>{}~t{i}", seg("p", &[], None, 1)), &tk.fg, SANS, 13.0, 400, note_lh, ox + 12.0 + 4.0, ny + 10.0 + i as f64 * note_lh, line, rp);
        }
    }
    b.pop_clip();
    let items = b.into_items();
    let panel_r = box_rect(&items, "div.calendarconfirm#pop[0]").unwrap_or([panel_x, panel_y, w, total_h]);
    WbForm { close: box_rect(&items, "button#popclose[0]"), panel: panel_r, fields: Vec::new(), buttons, items, content_h: total_h }
}
