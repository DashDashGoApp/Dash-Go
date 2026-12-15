//! F18 — the CALENDAR WRITEBACK surfaces: `#pop.calendareventform` (create/edit) and
//! `#pop.calendarconfirm` (delete confirmation), painted 1:1 from
//! `app/ui/css/dashboard/calendar-writeback.css` + the generic `#pop` shell.
//!
//! ## Shell (`popups-alerts-maps.css:10-40`, `calendar-writeback.css:21-22`)
//! `#pop{max-width:560px;width:88%;max-height:82vh;border:1px solid var(--line);border-radius:14px}`
//! then `#pop.calendareventform,#pop.calendarconfirm{width:min(94vw,720px)}` — a LATER file, so the
//! 720 cap wins for both modes while `max-width:560px` still bites: the used width is
//! `min(min(94vw,720px), 560px)` = 560 px at every kiosk viewport. `#pophead{padding:18px 20px 14px}`,
//! `#poptitle{font-size:26;font-weight:700;line-height:1.25}` (a 32 px box), `#popwhen{font-family:
//! var(--mono);font-size:19;margin-top:8}`, `#popbody{padding:18px 24px 24px;font-size:18;
//! line-height:1.55}` with the writeback override `padding-bottom:18px`.
//!
//! ## Body (`calendar-writeback.css`)
//! `.calendar-writeback-form{display:grid;gap:12px}` holds, in DOM order: the Calendar group
//! (`.calendar-writeback-field{display:grid;gap:6px}` label 14 px, the picker row, help 12 px/1.3),
//! the Title field, the mode pair (`.calendar-writeback-mode{display:flex;gap:8px}`), the time grid
//! (`grid-template-columns:repeat(2,minmax(0,1fr));gap:10px`), the two quick rows
//! (`.calendar-writeback-quick{grid-template-columns:64px minmax(0,1fr);gap:10px;padding:10px}`,
//! label 13/1.2 with `padding-top:13px`, a `-quick-options` flex rail of chips `min-height:46px;
//! padding:8px 12px`), the `details.calendar-writeback-more` (a 44 px summary + the Location/Notes
//! body, which `calendar-event-form.js:232-233` appends UNCONDITIONALLY — collapsed only hides it),
//! the note (13/1.35), the HIDDEN `exclusionWarning` note (`:235`, an empty `hidden` div that still
//! owns a div index), and the actions row.
//!
//! ## Owner keys
//! The V2 path indexes each element among its SAME-TAG siblings under its own parent, and counts
//! HIDDEN siblings (`calendar-writeback.js`/`calendar-event-form.js` append order): the form's divs
//! are the calendar group `[0]`, mode `[1]`, time grid `[2]`, the two quick rows `[3]`/`[4]`, the
//! note `[5]`, the hidden exclusion note `[6]` and the actions row `[7]`; `details` is `[0]`; each
//! quick row's label is `span[0]` and its rail `div.calendar-writeback-quick-options[0]`; the
//! picker is `div[0]` of its field and gains `.is-fixed` when it paints the fixed row.
//!
//! ## What this module owns
//! Geometry and paint only: field boxes and button boxes it actually painted, so the router
//! ([`crate::kiosk::calwrite`]) hit-tests the picture instead of re-deriving a rect.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;
use crate::visual::styles::StyleTable;

use super::keys::seg;
use super::paint::wrap_lines;
use super::popup_event::SANS;
use super::simplepop_style::{box_rect, font, four, mk_style, quad, Tokens};
use super::Builder;

use super::wbform_paint::{
    btn_w, chip_w, normal, prop_w, opts_id, paint_field, paint_field_in, text, BTN_H, CHIP_H, CLOSE_SIDE, COPY_GAP, FORM_GAP, HELP_FS, HELP_LH, INPUT_H, LABEL_FS, LABEL_GAP, LABEL_LH, META_LH, NAME_LH, NOTE_LH,
    PICK_H, QUICK_LABEL_LH, QUICK_PAD_TOP, TITLE_FS, TITLE_LH,
};
pub use super::wbform_types::*;

/// LayoutUnit truncation (`1/64 px`) — the grid WebKit lays every box out on.
fn lu(v: f64) -> f64 {
    (v * 64.0) as i64 as f64 / 64.0
}

/// The popup's used width: `min(94vw, 720)` capped by `#pop{max-width:560px}`.
fn panel_w(vw: f64) -> f64 {
    (0.94 * vw).min(720.0).min(560.0)
}

/// Every block's CSS content height, in form order (0 = the block is not painted).
fn heights(spec: &Spec, rp: &mut Replay, inner: f64) -> [f64; 10] {
    let field = LABEL_LH + LABEL_GAP + INPUT_H;
    let mut h = [0.0f64; 10];
    let help_lines = if spec.cal_help.is_empty() { 0.0 } else { wrap_lines(&spec.cal_help, inner, &mut |s| rp.measure_cached(s, SANS, 500, HELP_FS as f32, 0.0).width as f64).len() as f64 };
    h[0] = LABEL_LH + LABEL_GAP + PICK_H + if help_lines > 0.0 { LABEL_GAP + help_lines * HELP_LH } else { 0.0 };
    if !spec.cal_unavailable && !spec.cal_fixed && spec.options_open {
        h[0] += 8.0 + 6.0 + spec.options.len() as f64 * (PICK_H + 6.0) + 6.0;
    }
    h[1] = field;
    h[2] = BTN_H; // mode pair
    h[3] = if spec.all_day { 0.0 } else { field * 2.0 + 10.0 };
    for row in 0..2 {
        if spec.all_day {
            continue;
        }
        let labels: &[(&str, i64)] = if row == 0 { &CAL_START_CHIPS } else { &CAL_LENGTH_CHIPS };
        let avail = inner - 20.0 - 64.0 - 10.0;
        let (mut lines, mut x) = (1.0, 0.0);
        for (l, _) in labels {
            let w = chip_w(rp, l);
            if x > 0.0 && x + w > avail {
                lines += 1.0;
                x = 0.0;
            }
            x += w + 8.0;
        }
        h[4 + row] = 2.0 + 20.0 + lines * CHIP_H + (lines - 1.0) * 8.0;
    }
    // `details.calendar-writeback-more`: 1+1 border + the 44 px summary; open adds the body's
    // `padding:0 11px 11px` + `gap:12px` and its two fields (`:72`).
    h[6] = 46.0 + if spec.more_open { 12.0 + field * 2.0 + 12.0 + 11.0 } else { 0.0 };
    let note_lines = if spec.note.is_empty() { 0.0 } else { wrap_lines(&spec.note, inner, &mut |s| rp.measure_cached(s, SANS, 400, 13.0, 0.0).width as f64).len() as f64 };
    h[7] = note_lines * NOTE_LH;
    // `.calendar-writeback-note.error`: 1 px border, `padding:10px 12px`, 13/1.35 copy.
    h[8] = if spec.error.is_some() { 2.0 + 20.0 + NOTE_LH } else { 0.0 };
    h[9] = 4.0 + BTN_H; // `.calendar-writeback-form-actions{padding-top:4px}`
    h
}

pub fn build(spec: &Spec, table: &StyleTable, base: &crate::render::Scene, rp: &mut Replay) -> WbForm {
    let tk = Tokens::of(table);
    let (vw, vh, body_root) = super::popup_alert::frame_of(base, table);
    let w = panel_w(vw);
    let (hpad, bpad) = (20.0, 24.0);
    let inner = w - 2.0 - 2.0 * bpad; // #pop border 1+1 + #popbody padding 24+24

    let tfs = TITLE_FS;
    let title_w = (w - 2.0 - 2.0 * hpad - CLOSE_SIDE - 16.0).max(40.0);
    let mut title = wrap_lines(&spec.title, title_w, &mut |s| rp.measure_cached(s, SANS, 700, tfs as f32, 0.0).width as f64);
    if title.is_empty() {
        title.push(spec.title.clone());
    }
    // `#poptop` = max(`#poptitle`, `#popclose` 46 with its -4 top margin) — `pop_head_height`.
    let top_h = (title.len() as f64 * TITLE_LH).max(CLOSE_SIDE - 4.0);
    let when_box = normal(rp, MONO_VAR_STACK, 400, 19.0);
    let head_h = 18.0 + top_h + 8.0 + when_box + 14.0 + 1.0;

    let h = heights(spec, rp, inner);
    let mut body_h = 0.0;
    for x in h.iter().filter(|x| **x > 0.0) {
        if body_h > 0.0 {
            body_h += FORM_GAP;
        }
        body_h += *x;
    }
    let total_h = lu(2.0 + head_h + 18.0 + body_h + 18.0).min(lu(0.82 * vh));
    let panel_x = (vw - w) * 0.5;
    let panel_y = lu((vh - total_h) * 0.5);

    let mut b = Builder::new(vw, vh);
    let pop = format!("{body_root}>{}", seg("div", &["show"], Some("scrim"), 7));
    let panel = format!("{pop}>{}", seg("div", &["calendareventform"], Some("pop"), 0));
    let plain = font(MONO_VAR_STACK, 17.0, "400", 17.0);
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box([panel_x, panel_y, w, total_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);

    b.push_clip([panel_x + 1.0, panel_y + 1.0, w - 2.0, total_h - 2.0]);
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    let head_y = panel_y + 1.0;
    b.push_box([panel_x + 1.0, head_y, w - 2.0, head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], tk.lt.head_shadow(), plain.clone()), &head);
    let top = format!("{head}>{}", seg("div", &[], Some("poptop"), 0));
    let tx = panel_x + 1.0 + hpad;
    for (i, line) in title.iter().enumerate() {
        let key = format!("{top}>{}~t{i}", seg("div", &[], Some("poptitle"), 0));
        text(&mut b, &key, &tk.fg, SANS, tfs, 700, TITLE_LH, tx, head_y + 18.0 + i as f64 * TITLE_LH, line, rp);
    }
    let close = format!("{top}>{}", seg("button", &[], Some("popclose"), 0));
    let close_r = [panel_x + w - 1.0 - hpad - CLOSE_SIDE + 4.0, head_y + 18.0 - 4.0, CLOSE_SIDE, CLOSE_SIDE];
    b.push_box(close_r, &mk_style("rgba(255,255,255,0.055)", [1.0; 4], four(&tk.line_soft), [999.0; 4], "", plain.clone()), &close);
    text(&mut b, &format!("{close}~t0"), &tk.dim, SANS, 22.0, 400, 22.0, close_r[0] + 14.0, close_r[1] + 12.0, "\u{d7}", rp);
    if !spec.when.is_empty() {
        let when_key = format!("{head}>{}~t0", seg("div", &[], Some("popwhen"), 1));
        text(&mut b, &when_key, &tk.dim, MONO_VAR_STACK, 19.0, 400, when_box, tx, head_y + 18.0 + top_h + 8.0, &spec.when, rp);
    }
    b.pop_clip();

    b.push_clip([panel_x + 1.0, head_y + head_h, w - 2.0, (total_h - 2.0 - head_h).max(0.0)]);
    let body_key = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    let form_key = format!("{body_key}>{}", seg("form", &["calendar-writeback-form"], None, 0));
    let ox = panel_x + 1.0 + bpad;
    let mut y = head_y + head_h + 18.0;
    let mut fields: Vec<(u16, [f64; 4])> = Vec::new();
    let mut buttons: Vec<(u16, [f64; 4])> = Vec::new();
    let mut first = true;
    macro_rules! block {
        ($i:expr) => {
            if h[$i] > 0.0 {
                if !first {
                    y += FORM_GAP;
                }
                first = false;
            }
        };
    }

    // 0 — the Calendar group.
    block!(0);
    let cal_field = format!("{form_key}>{}", seg("div", &["calendar-writeback-field"], None, 0));
    text(&mut b, &format!("{cal_field}>{}~t0", seg("span", &["calendar-writeback-label"], None, 0)), &tk.fg, SANS, LABEL_FS, 760, LABEL_LH, ox, y, "Calendar", rp);
    let ry = y + LABEL_LH + LABEL_GAP;
    // `calendarWritebackCalendarPicker`: `.is-fixed` when the row is fixed, PLUS `.is-unavailable`
    // (`calendar-event-form.js:93-97`).
    let pick_cls: &[&str] = if spec.cal_unavailable {
        &["calendar-writeback-calendar-picker", "is-fixed", "is-unavailable"]
    } else if spec.cal_fixed {
        &["calendar-writeback-calendar-picker", "is-fixed"]
    } else {
        &["calendar-writeback-calendar-picker"]
    };
    let picker = format!("{cal_field}>{}", seg("div", pick_cls, None, 0));
    let copy = |owner: &str| format!("{owner}>{}", seg("span", &["calendar-writeback-calendar-copy"], None, 0));
    if spec.cal_unavailable || spec.cal_fixed {
        let fr = format!("{picker}>{}", seg("div", &["calendar-writeback-calendar-fixed"], None, 0));
        let bg = if spec.cal_unavailable { &tk.panel } else { &tk.card };
        let bc = if spec.cal_unavailable { &tk.today } else { &tk.line_soft };
        b.push_box([ox, ry, inner, PICK_H], &mk_style(bg, [1.0; 4], four(bc), [10.0; 4], "", font(SANS, 18.0, "400", 27.0)), &fr);
        let c = copy(&fr);
        text(&mut b, &format!("{c}>{}~t0", seg("span", &["calendar-writeback-calendar-name"], None, 0)), &tk.fg, SANS, 18.0, 800, NAME_LH, ox + 12.0, ry + 11.0, &spec.cal_name, rp);
        text(&mut b, &format!("{c}>{}~t0", seg("span", &["calendar-writeback-calendar-meta"], None, 1)), &tk.dim, SANS, 12.0, 600, META_LH, ox + 12.0, ry + 11.0 + NAME_LH + COPY_GAP, &spec.cal_meta, rp);
    } else {
        let trig = format!("{picker}>{}", seg("button", &["calendar-writeback-calendar-trigger"], None, 0));
        b.push_box([ox, ry, inner, PICK_H], &mk_style(&tk.card, [1.0; 4], four(if spec.options_open { &tk.accent } else { &tk.line_soft }), [10.0; 4], "", font(SANS, 18.0, "400", 27.0)), &trig);
        let c = copy(&trig);
        text(&mut b, &format!("{c}>{}~t0", seg("span", &["calendar-writeback-calendar-name"], None, 0)), &tk.fg, SANS, 18.0, 800, NAME_LH, ox + 12.0, ry + 11.0, &spec.cal_name, rp);
        text(&mut b, &format!("{c}>{}~t0", seg("span", &["calendar-writeback-calendar-meta"], None, 1)), &tk.dim, SANS, 12.0, 600, META_LH, ox + 12.0, ry + 11.0 + NAME_LH + COPY_GAP, &spec.cal_meta, rp);
        buttons.push((B_MORE + 100, [ox, ry, inner, PICK_H]));
        // `.calendar-writeback-calendar-chevron{font-size:21px;line-height:1}` is the grid's second
        // column (`auto`): right-aligned at the 12 px padding edge, vertically centred in the
        // 39 px copy row (`align-items:center`).
        let ch = format!("{trig}>{}~t0", seg("span", &["calendar-writeback-calendar-chevron"], None, 1));
        let adv = prop_w(rp, "\u{2304}", 400, 21.0);
        text(&mut b, &ch, &tk.accent, SANS, 21.0, 400, 21.0, ox + inner - 13.0 - adv, ry + 11.0 + (39.0 - 21.0) / 2.0, "\u{2304}", rp);
    }
    let help_lines = if spec.cal_help.is_empty() { 0.0 } else { wrap_lines(&spec.cal_help, inner, &mut |s| rp.measure_cached(s, SANS, 500, HELP_FS as f32, 0.0).width as f64).len() as f64 };
    if help_lines > 0.0 {
        let hy = ry + PICK_H + LABEL_GAP;
        for (i, line) in wrap_lines(&spec.cal_help, inner, &mut |s| rp.measure_cached(s, SANS, 500, HELP_FS as f32, 0.0).width as f64).iter().enumerate() {
            text(&mut b, &format!("{cal_field}>{}~t{i}", seg("span", &["calendar-writeback-help"], None, 1)), &tk.dim, SANS, HELP_FS, 500, HELP_LH, ox, hy + i as f64 * HELP_LH, line, rp);
        }
    }
    if !spec.cal_unavailable && !spec.cal_fixed && spec.options_open {
        let oy = ry + PICK_H + LABEL_GAP + if help_lines > 0.0 { help_lines * HELP_LH } else { 0.0 } + 8.0;
        let opts = format!("{picker}>{}", opts_id());
        b.push_box([ox, oy, inner, 6.0 + spec.options.len() as f64 * (PICK_H + 6.0)], &mk_style(&tk.panel, [1.0; 4], four(&tk.line_soft), [12.0; 4], "", font(SANS, 18.0, "400", 27.0)), &opts);
        let mut y2 = oy + 6.0;
        for (i, (name, meta, sel)) in spec.options.iter().enumerate() {
            let o = format!("{opts}>{}", seg("button", &["calendar-writeback-calendar-option"], None, i));
            b.push_box([ox + 6.0, y2, inner - 12.0, PICK_H], &mk_style(if *sel { &tk.card } else { &tk.panel }, [1.0; 4], four(if *sel { &tk.accent } else { &tk.line_soft }), [10.0; 4], "", font(SANS, 18.0, "400", 27.0)), &o);
            let c = copy(&o);
            text(&mut b, &format!("{c}>{}~t0", seg("span", &["calendar-writeback-calendar-name"], None, 0)), &tk.fg, SANS, 18.0, 800, NAME_LH, ox + 18.0, y2 + 11.0, name, rp);
            text(&mut b, &format!("{c}>{}~t0", seg("span", &["calendar-writeback-calendar-meta"], None, 1)), &tk.dim, SANS, 12.0, 600, META_LH, ox + 18.0, y2 + 11.0 + NAME_LH + COPY_GAP, meta, rp);
            buttons.push((B_MORE + 101 + i as u16, [ox + 6.0, y2, inner - 12.0, PICK_H]));
            y2 += PICK_H + 6.0;
        }
    }
    y += h[0];

    // 1 — Title.
    block!(1);
    let fh = paint_field(&mut b, &tk, &form_key, 0, F_TITLE, "Title", &spec.values.title, "Event title", ox, y, inner, rp, &mut fields);
    y += fh;

    // 2 — the mode pair (`display:flex;gap:8px`; the flex items keep their intrinsic widths).
    block!(2);
    let mode = format!("{form_key}>{}", seg("div", &["calendar-writeback-mode"], None, 1));
    let mut bx = ox;
    for (i, (id, label, active)) in [(B_TIMED, "At a time", !spec.all_day), (B_ALLDAY, "All day", spec.all_day)].iter().enumerate() {
        let bw = btn_w(rp, label);
        let r = [bx, y, bw, BTN_H];
        let cls: &[&str] = if *active { &["calendar-writeback-btn", "is-active"] } else { &["calendar-writeback-btn"] };
        let bk = format!("{mode}>{}", seg("button", cls, None, i));
        let (bc, fg) = if *active { (&tk.accent, &tk.accent) } else { (&tk.line_soft, &tk.fg) };
        b.push_box(r, &mk_style(&tk.card, [1.0; 4], four(bc), [10.0; 4], "", font(SANS, 18.0, "760", 27.0)), &bk);
        text(&mut b, &format!("{bk}~t0"), fg, SANS, 18.0, 760, 27.0, bx + 14.0, y + 10.0, label, rp);
        buttons.push((*id, r));
        bx += bw + 8.0;
    }
    y += h[2];

    // 3 — the time grid (2 x 2).
    block!(3);
    if !spec.all_day {
        let cw = (inner - 10.0) / 2.0;
        let grid = format!("{form_key}>{}", seg("div", &["calendar-writeback-time-grid"], None, 2));
        for (row, (d_id, d_lab, d_val, t_id, t_lab, t_val)) in [
            (F_START_DATE, "Start date", &spec.values.start_date, F_START_TIME, "Start time", &spec.values.start_time),
            (F_END_DATE, "End date", &spec.values.end_date, F_END_TIME, "End time", &spec.values.end_time),
        ]
        .iter()
        .enumerate()
        {
            let ry = y + row as f64 * (fh + 10.0);
            let k0 = format!("{grid}>{}", seg("label", &["calendar-writeback-field"], None, row * 2));
            paint_field_in(&mut b, &tk, &k0, *d_id, d_lab, d_val, "YYYY-MM-DD", ox, ry, cw, rp, &mut fields);
            let k1 = format!("{grid}>{}", seg("label", &["calendar-writeback-field"], None, row * 2 + 1));
            paint_field_in(&mut b, &tk, &k1, *t_id, t_lab, t_val, "HH:MM", ox + cw + 10.0, ry, cw, rp, &mut fields);
        }
    }
    y += h[3];

    // 4/5 — the quick rows.
    for (row_i, (label, chips)) in [("Start", &CAL_START_CHIPS[..]), ("Length", &CAL_LENGTH_CHIPS[..])].iter().enumerate() {
        block!(4 + row_i);
        if spec.all_day {
            continue;
        }
        let key = format!("{form_key}>{}", seg("div", &["calendar-writeback-quick"], None, 3 + row_i));
        b.push_box([ox, y, inner, h[4 + row_i]], &mk_style(&tk.panel, [1.0; 4], four(&tk.line_soft), [12.0; 4], "", font(SANS, 18.0, "400", 27.0)), &key);
        text(&mut b, &format!("{key}>{}~t0", seg("span", &["calendar-writeback-quick-label"], None, 0)), &tk.dim, SANS, 13.0, 800, QUICK_LABEL_LH, ox + 10.0, y + 11.0 + QUICK_PAD_TOP, label, rp);
        let rail = format!("{key}>{}", seg("div", &["calendar-writeback-quick-options"], None, 0));
        let avail = inner - 20.0 - 64.0 - 10.0;
        let x0 = ox + 10.0 + 64.0 + 10.0;
        let (mut cx, mut cy) = (x0, y + 11.0);
        for (ci, (cl, _)) in chips.iter().enumerate() {
            let cwid = chip_w(rp, cl);
            if cx > x0 && cx + cwid > x0 + avail {
                cx = x0;
                cy += CHIP_H + 8.0;
            }
            let r = [cx, cy, cwid, CHIP_H];
            let bk = format!("{rail}>{}", seg("button", &["calendar-writeback-quick-chip"], None, ci));
            b.push_box(r, &mk_style(&tk.card, [1.0; 4], four(&tk.line_soft), [10.0; 4], "", font(SANS, 14.0, "760", 21.0)), &bk);
            text(&mut b, &format!("{bk}~t0"), &tk.fg, SANS, 14.0, 760, 21.0, cx + 13.0, cy + 1.0 + 8.0 + 3.5, cl, rp);
            buttons.push((B_CHIP0 + (row_i as u16) * 5 + ci as u16, r));
            cx += cwid + 8.0;
        }
        y += h[4 + row_i];
    }

    // 6 — `details.calendar-writeback-more`: the 44 px summary + the (collapsed) body fields. The
    // body is ALWAYS in the DOM (`calendar-event-form.js:232-233`); `details` without `open` only
    // makes it `display:none`, so its boxes exist and the capture joins them at `y + 46`.
    block!(6);
    let more = format!("{form_key}>{}", seg("details", &["calendar-writeback-more"], None, 0));
    b.push_box([ox, y, inner, h[6]], &mk_style(&tk.panel, [1.0; 4], four(&tk.line_soft), [10.0; 4], "", font(SANS, 18.0, "400", 27.0)), &more);
    let sum = format!("{more}>{}", seg("summary", &[], None, 0));
    text(&mut b, &format!("{sum}~t0"), &tk.fg, SANS, 18.0, 760, 27.0, ox + 11.0, y + 1.0 + (44.0 - 27.0) / 2.0, "More details", rp);
    buttons.push((B_MORE, [ox, y, inner, 44.0]));
    let body_key2 = format!("{more}>{}", seg("div", &["calendar-writeback-more-body"], None, 0));
    // `.calendar-writeback-more-body{padding:0 11px 11px;gap:12px}` sits INSIDE the 1 px details
    // border, directly under the 44 px summary.
    let bx = ox + 12.0;
    let bw = inner - 2.0 - 22.0;
    let by2 = y + 1.0 + 44.0;
    let k0 = format!("{body_key2}>{}", seg("label", &["calendar-writeback-field"], None, 0));
    paint_field_in(&mut b, &tk, &k0, F_LOCATION, "Location", &spec.values.location, "Location (optional)", bx, by2, bw, rp, &mut fields);
    let k1 = format!("{body_key2}>{}", seg("label", &["calendar-writeback-field"], None, 1));
    paint_field_in(&mut b, &tk, &k1, F_NOTES, "Notes", &spec.values.notes, "Notes (optional)", bx, by2 + fh + 12.0, bw, rp, &mut fields);
    y += h[6];

    // 7 — the note.
    block!(7);
    if !spec.note.is_empty() {
        for (i, line) in wrap_lines(&spec.note, inner, &mut |s| rp.measure_cached(s, SANS, 400, 13.0, 0.0).width as f64).iter().enumerate() {
            text(&mut b, &format!("{form_key}>{}~t{i}", seg("div", &["calendar-writeback-form-note"], None, 5)), &tk.dim, SANS, 13.0, 400, NOTE_LH, ox, y + i as f64 * NOTE_LH, line, rp);
        }
    }
    y += h[7];

    // 8 — the error note (`calendarWritebackShowError`, `:44-47`).
    block!(8);
    if let Some(err) = &spec.error {
        let key = format!("{form_key}>{}", seg("div", &["calendar-writeback-note", "error"], None, 6));
        b.push_box([ox, y, inner, h[8]], &mk_style(&tk.panel, [1.0; 4], four(&tk.danger), [10.0; 4], "", font(SANS, 13.0, "400", NOTE_LH)), &key);
        text(&mut b, &format!("{key}~t0"), &tk.fg, SANS, 13.0, 400, NOTE_LH, ox + 12.0 + 4.0, y + 11.0, err, rp);
    }
    y += h[8];

    // 9 — the actions row (`justify-content:space-between`, `padding-top:4px`).
    block!(9);
    let acts = format!("{form_key}>{}", seg("div", &["calendar-writeback-form-actions"], None, 7));
    let by = y + 4.0;
    let cw = btn_w(rp, "Cancel");
    let ck = format!("{acts}>{}", seg("button", &["calendar-writeback-btn"], None, 0));
    b.push_box([ox, by, cw, BTN_H], &mk_style(&tk.card, [1.0; 4], four(&tk.line_soft), [10.0; 4], "", font(SANS, 18.0, "760", 27.0)), &ck);
    text(&mut b, &format!("{ck}~t0"), &tk.fg, SANS, 18.0, 760, 27.0, ox + 14.0, by + 10.0, "Cancel", rp);
    buttons.push((B_CANCEL, [ox, by, cw, BTN_H]));
    let sw = btn_w(rp, &spec.save);
    let sx = ox + inner - sw;
    let sk = format!("{acts}>{}", seg("button", &["calendar-writeback-btn", "primary"], None, 1));
    b.push_box([sx, by, sw, BTN_H], &mk_style(&tk.card, [1.0; 4], four(&tk.accent), [10.0; 4], "", font(SANS, 18.0, "760", 27.0)), &sk);
    text(&mut b, &format!("{sk}~t0"), &tk.accent, SANS, 18.0, 760, 27.0, sx + 14.0, by + 10.0, &spec.save, rp);
    buttons.push((B_SAVE, [sx, by, sw, BTN_H]));
    b.pop_clip();

    let items = b.into_items();
    let panel_r = box_rect(&items, "div.calendareventform#pop[0]").unwrap_or([panel_x, panel_y, w, total_h]);
    WbForm { close: box_rect(&items, "button#popclose[0]"), panel: panel_r, fields, buttons, items, content_h: total_h }
}
