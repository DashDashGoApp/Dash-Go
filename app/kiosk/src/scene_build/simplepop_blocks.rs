//! F6 — the simple popup's BODY BLOCKS: heights and paint for text, detail boxes, the date
//! field, button grids, app-calendar rows and routine cards. Split out of `simplepop`.
//!
//! Line boxes are the CSS `floor(font-size * line-height)` values the F6b captures fixed:
//! `.healthwarning-copy` 17/1.38 -> 23, `.managed-schedule-intro` 18(INHERITED)/1.42 -> 25,
//! `.healthwarning-prompt` 13/1.55(inherited) -> 20, `.managed-schedule-label` .86em/1.55 -> 23,
//! `<strong>` 18/1.55 -> 27, `<small>` 15(UA .833em)/1.55 -> 23, `.healthwarning-note` 14/1.35 ->
//! 18, `.appgroup-note` 16/1.35 -> 21, `.managed-schedule-subhead` 18/1.55 -> 27,
//! `.appgroup-action-section` 12/1.25 -> 16 and `.healthwarning-status`'s EMPTY box = its
//! `min-height:1.25em` (17.5) with content at 14/1.32 -> 18.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;

use super::keys::seg;
use super::paint::wrap_lines;
use super::popup_event::SANS;
use super::simplepop::{Block, Btn, BtnKind, Row, TextCls};
use super::simplepop_style::{four, font, measure, mk_style, quad, run, Tokens};
use super::Builder;
const BODY_LH: f64 = 27.0; // 18 * 1.55 = 27.9 FLOORED (`popups-alerts-maps.css:39`)
const COPY_LH: f64 = 23.0; // 17 * 1.38 = 23.46 FLOORED (`.healthwarning-copy`)
const INTRO_LH: f64 = 25.0; // 18 (inherited) * 1.42 FLOORED (`.managed-schedule-intro`)
const INTRO_FS: f64 = 18.0;
const PROMPT_BOX: f64 = 20.0; // 13 * 1.55 inherited FLOORED
const STATUS_EMPTY: f64 = 17.5; // `min-height:1.25em` at 14 px
const STATUS_LH: f64 = 18.0; // 14 * 1.32 FLOORED
const NOTE_FS: f64 = 14.0;
const NOTE_LH: f64 = 18.0; // 14 * 1.35 = 18.9 FLOORED
const GROUP_NOTE_LH: f64 = 21.0; // 16 * 1.35 = 21.6 FLOORED
const SECTION_BOX: f64 = 16.0; // mono 12, uppercase caption
const EM_SMALL: f64 = 15.0; // `<small>`'s UA 0.833em of the body's 18 px

/// One wrapped line count at `w` for `t` at `fs`.
fn lines(t: &str, w: f64, fs: f64, rp: &mut Replay) -> usize {
    wrap_lines(t, w, &mut |s| rp.measure_cached(s, SANS, 400, fs as f32, 0.0).width as f64).len().max(1)
}

pub(super) fn block_h(b: &Block, w: f64, rp: &mut Replay) -> f64 {
    match b {
        Block::Text(TextCls::Copy, t) => lines(t, w, 17.0, rp) as f64 * COPY_LH,
        Block::Text(TextCls::Intro, t) => lines(t, w, INTRO_FS, rp) as f64 * INTRO_LH,
        Block::Text(TextCls::Prompt, _) => PROMPT_BOX,
        Block::Text(TextCls::Status, t) => if t.is_empty() { STATUS_EMPTY } else { STATUS_LH },
        Block::Text(TextCls::Note | TextCls::DeviceNote, t) => 12.0 + lines(t, w, NOTE_FS, rp) as f64 * NOTE_LH,
        Block::Text(TextCls::GroupNote, t) => lines(t, w, 16.0, rp) as f64 * GROUP_NOTE_LH,
        Block::Text(TextCls::Subhead, _) => BODY_LH,
        Block::Text(TextCls::Section, _) => SECTION_BOX,
        Block::Text(TextCls::Message, _) => 20.68, // 1.25em at 18*.92 = 16.56
        // `.managed-schedule-detail`: 1 px border + `12px 14px` padding + label 23 + 3 + the
        // 27 px value, plus 3 + 23 for the `Currently …` note line.
        Block::Detail { note, .. } => 26.0 + 23.0 + 3.0 + 27.0 + if note.is_some() { 3.0 + 23.0 } else { 0.0 },
        // `.managed-schedule-custom`: row 1 = the 46 px input (the label is centred in it), a 10 px
        // gap, then the hint at the 187.5 px label column (three 23 px lines in the capture).
        Block::Field { hint, .. } => {
            let lab_w = (0.6 * (w - 10.0) / 1.6).max(130.0);
            46.0 + 10.0 + lines(hint, lab_w, EM_SMALL, rp) as f64 * 23.0
        }
        Block::Buttons { cols, gap, btn_h, buttons } => {
            let rows = (buttons.len() as f64 / *cols as f64).ceil().max(1.0);
            let h = if *btn_h > 0.0 { *btn_h } else { managed_btn_h(buttons, w, *cols, *gap, rp) };
            rows * h + (rows - 1.0) * gap
        }
        Block::Row(_) => 62.0,
        Block::Card { .. } => 52.0,
        // A pure spacer: it contributes its own gap, never a box.
        Block::Gap(_) => 0.0,
    }
}

/// `.managed-schedule-button`: `min-height:48px`, `padding:8px 10px`, 1 px border, 18 px at
/// `line-height:1.15` (floored 20) — a wrapped label (`Skip this occurrence` in a 164.66 px cell)
/// makes the row 58 px and `grid` STRETCHES its siblings to the same height.
fn managed_btn_h(buttons: &[Btn], w: f64, cols: usize, gap: f64, rp: &mut Replay) -> f64 {
    let cw = (w - (cols as f64 - 1.0) * gap) / cols as f64;
    if buttons.iter().any(|b| b.detail.is_some()) {
        // title 21 + 3 + `.83em` detail 17 inside `8px 10px` padding and a 1 px border.
        return 2.0 + 16.0 + 21.0 + 3.0 + 17.0;
    }
    let n = buttons.iter().map(|b| lines(&b.label, cw - 20.0, 18.0, rp)).max().unwrap_or(1);
    (2.0 + 16.0 + n as f64 * 20.0).max(48.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_block(b: &mut Builder, blk: &Block, tk: &Tokens, body: &str, idx: usize, x: f64, y: f64, w: f64, h: f64, hits: &mut Vec<(u16, [f64; 4])>, rp: &mut Replay) {
    match blk {
        Block::Gap(_) => {}
        Block::Text(cls, t) => {
            let key = format!("{body}>{}", body_seg(*cls, idx));
            paint_text(b, *cls, t, tk, &key, x, y, w, rp)
        }
        Block::Detail { label, value, note } => {
            let key = format!("{body}>{}", seg("div", &["managed-schedule-detail"], None, idx));
            b.push_box([x, y, w, h], &mk_style(&tk.panel2, [1.0; 4], four(&tk.line), [14.0; 4], "", font(SANS, 18.0, "400", BODY_LH)), &key);
            let ix = x + 15.0;
            let lab = format!("{key}>{}", seg("span", &["managed-schedule-label"], None, 0));
            run(b, &format!("{lab}~t0"), &tk.muted, SANS, EM_SMALL, 400, 23.0, ix, y + 13.0, label, rp);
            let val = format!("{key}>{}", seg("strong", &[], None, 0));
            run(b, &format!("{val}~t0"), &tk.fg, SANS, 18.0, 400, BODY_LH, ix, y + 39.0, value, rp);
            if let Some(n) = note {
                let nt = format!("{key}>{}", seg("span", &["managed-schedule-note"], None, 1));
                run(b, &format!("{nt}~t0"), &tk.muted, SANS, EM_SMALL, 400, 23.0, ix, y + 69.0, n, rp);
            }
        }
        Block::Field { value, hint } => {
            let key = format!("{body}>{}", seg("label", &["managed-schedule-custom"], None, idx));
            // `grid-template-columns:minmax(130px,.6fr) minmax(0,1fr)`, 10 px gap: .6fr of the
            // 500 px free span = 187.5 (the capture's input starts at x+197.5).
            // `minmax(130px,.6fr) minmax(0,1fr)`: the fr share of the module is .6/1.6 of the free
            // span (the capture's 187.5 px label column in 500 px).
            let lab_w = (0.6 * (w - 10.0) / 1.6).max(130.0);
            run(b, &format!("{key}>{}~t0", seg("span", &[], None, 0)), &tk.fg, SANS, 18.0, 400, BODY_LH, x, y + 10.0, "Move to a date", rp);
            let ix = x + lab_w + 10.0;
            let input = format!("{key}>{}", seg("input", &["managed-schedule-date"], None, 0));
            b.push_box([ix, y, w - lab_w - 10.0, 46.0], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [12.0; 4], "", font(SANS, 18.0, "400", 46.0)), &input);
            run(b, &format!("{input}~t0"), &tk.fg, SANS, 18.0, 400, 46.0, ix + 13.0, y + 1.0, value, rp);
            for (i, line) in wrap_lines(hint, lab_w, &mut |s| rp.measure_cached(s, SANS, 400, EM_SMALL as f32, 0.0).width as f64).iter().enumerate() {
                run(b, &format!("{key}>{}~t{i}", seg("small", &[], None, 0)), &tk.muted, SANS, EM_SMALL, 400, 23.0, x, y + 56.0 + i as f64 * 23.0, line, rp);
            }
        }
        Block::Buttons { cols, gap, btn_h, buttons } => {
            let cw = (w - (*cols as f64 - 1.0) * gap) / *cols as f64;
            let bh = if *btn_h > 0.0 { *btn_h } else { managed_btn_h(buttons, w, *cols, *gap, rp) };
            for (i, btn) in buttons.iter().enumerate() {
                let bw = if btn.kind == BtnKind::Ghost { 108.0f64.min(cw) } else { cw };
                let bx = x + (i % *cols) as f64 * (cw + gap) + (cw - bw);
                let r = [bx, y + (i / *cols) as f64 * (bh + gap), bw, bh];
                // The button's OWN grid container (`calendar.css:720`, `popups-alerts-maps.css:377`
                // and `managed-schedules-popup.css:5-11`): the flat block model names it here so the
                // owner path is the DOM's.
                let grid = match btn.kind {
                    BtnKind::Duration => Some(("div", "healthwarning-duration-grid")),
                    BtnKind::Choice => Some(("div", "healthwarning-warning-list")),
                    BtnKind::Plain | BtnKind::Primary | BtnKind::Danger => Some(match *cols as u32 {
                        4 => ("div", "managed-schedule-shifts"),
                        3 => ("div", "managed-schedule-custom-actions"),
                        _ => ("div", "managed-schedule-actions"),
                    }),
                    BtnKind::Action => Some(("div", "managed-schedule-actions")),
                    _ => None,
                };
                let parent = match grid {
                    Some((tag, cls)) => format!("{body}>{}", seg(tag, &[cls], None, idx)),
                    None => body.to_string(),
                };
                // A `.managed-schedule-action` carries the title/detail pair, whatever its fill.
                let sel = if btn.detail.is_some() && matches!(btn.kind, BtnKind::Action | BtnKind::Primary) {
                    "button.managed-schedule-button.managed-schedule-action".to_string()
                        + if btn.kind == BtnKind::Primary { ".primary" } else { "" }
                } else {
                    btn_sel(btn.kind)
                };
                let key = format!("{parent}>{sel}[{i}]");
                paint_btn(b, tk, &key, r, btn, rp);
                hits.push((btn.id, r));
            }
        }
        Block::Row(row) => {
            paint_group_row(b, tk, &format!("{body}>{}", seg("article", &["appgroup-action-row"], None, idx)), x, y, w, row, rp);
            // The checkbox is the press target, and only an identified row has an id to press.
            if let Some(pid) = row.press {
                hits.push((pid, check_rect(x, y)));
            }
        }
        Block::Card { title, detail } => {
            let key = format!("{body}>{}", seg("button", &["appgroup-item"], None, idx));
            b.push_box([x, y, w, h], &mk_style(&tk.card, [0.0; 4], four(""), [9.0; 4], "", font(SANS, 18.0, "400", BODY_LH)), &key);
            run(b, &format!("{key}~t0"), &tk.fg, SANS, 18.0, 760, 22.0, x + 12.0, y + 10.0, title, rp);
            run(b, &format!("{key}~t1"), &tk.dim, SANS, 14.0, 400, 18.0, x + 12.0, y + 34.0, detail, rp);
        }
    }
}

/// The DOM signature of one text block (`TextCls` -> tag.class), so owner keys are the real paths.
pub(super) fn body_seg(cls: TextCls, idx: usize) -> String {
    let (tag, class) = match cls {
        TextCls::Copy => ("div", "healthwarning-copy"),
        TextCls::Intro => ("p", "managed-schedule-intro"),
        TextCls::Prompt => ("div", "healthwarning-prompt"),
        TextCls::Status => ("div", "healthwarning-status"),
        TextCls::Note => ("div", "healthwarning-note"),
        TextCls::GroupNote => ("p", "appgroup-note"),
        TextCls::Subhead => ("div", "managed-schedule-subhead"),
        TextCls::Section => ("div", "appgroup-action-section"),
        TextCls::Message => ("div", "managed-schedule-message"),
        TextCls::DeviceNote => ("div", "healthwarning-device-note"),
    };
    seg(tag, &[class], None, idx)
}

fn btn_sel(k: BtnKind) -> String {
    match k {
        BtnKind::Primary => "button.managed-schedule-button.primary".into(),
        BtnKind::Danger => "button.managed-schedule-button.danger".into(),
        _ => format!("button.{}", btn_cls(k).replace(' ', ".")),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_text(b: &mut Builder, cls: TextCls, t: &str, tk: &Tokens, key: &str, x: f64, y: f64, w: f64, rp: &mut Replay) {
    match cls {
        TextCls::Copy | TextCls::Intro => {
            let (color, lh, fs) = if cls == TextCls::Intro { (&tk.muted, INTRO_LH, INTRO_FS) } else { (&tk.fg, COPY_LH, 17.0) };
            for (i, line) in wrap_lines(t, w, &mut |s| rp.measure_cached(s, SANS, 400, fs as f32, 0.0).width as f64).iter().enumerate() {
                run(b, &format!("{key}~t{i}"), color, SANS, fs, 400, lh, x, y + i as f64 * lh, line, rp);
            }
        }
        TextCls::Prompt => {
            let mut st = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 13.0, "800", PROMPT_BOX));
            st.font.letter_spacing = 0.65;
            st.font.text_transform = "uppercase".into();
            super::paint::paint_run_style(b, &st, &format!("{key}~t0"), [x, y, w, PROMPT_BOX], PROMPT_BOX, &t.to_uppercase(), rp);
        }
        TextCls::Status => {
            if !t.is_empty() {
                run(b, &format!("{key}~t0"), &tk.dim, SANS, NOTE_FS, 400, STATUS_LH, x, y, t, rp);
            }
        }
        TextCls::Note | TextCls::DeviceNote => {
            // `.healthwarning-note` / `.healthwarning-device-note` IS the box: a `border-top` rule plus `padding-top:11px`.
            // FX43: ONE wrap for both the box height and the runs (this used to wrap the same text twice).
            let lines = wrap_lines(t, w, &mut |s| rp.measure_cached(s, SANS, 400, NOTE_FS as f32, 0.0).width as f64);
            b.push_box([x, y, w, 12.0 + lines.len() as f64 * NOTE_LH],
                &mk_style("rgba(0, 0, 0, 0)", [1.0, 0.0, 0.0, 0.0], quad(&tk.line_soft, "", "", ""), [0.0; 4], "", font(SANS, NOTE_FS, "400", NOTE_LH)), key);
            for (i, line) in lines.iter().enumerate() {
                run(b, &format!("{key}~t{i}"), &tk.dimmer, SANS, NOTE_FS, 400, NOTE_LH, x, y + 12.0 + i as f64 * NOTE_LH, line, rp);
            }
        }
        TextCls::GroupNote => {
            for (i, line) in wrap_lines(t, w, &mut |s| rp.measure_cached(s, SANS, 400, 16.0, 0.0).width as f64).iter().enumerate() {
                run(b, &format!("{key}~t{i}"), &tk.dim, SANS, 16.0, 400, GROUP_NOTE_LH, x, y + i as f64 * GROUP_NOTE_LH, line, rp);
            }
        }
        TextCls::Subhead => run(b, &format!("{key}~t0"), &tk.fg, SANS, 18.0, 700, BODY_LH, x, y, t, rp),
        TextCls::Message => {
            if !t.is_empty() {
                run(b, &format!("{key}~t0"), &tk.dimmer, SANS, 16.56, 400, 21.0, x, y, t, rp);
            }
        }
        TextCls::Section => {
            let mut st = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 12.0, "800", 12.0));
            st.font.letter_spacing = 0.6;
            st.font.text_transform = "uppercase".into();
            // The caption's glyph box starts ON the block top in the capture (mono 12 px).
            super::paint::paint_run_style(b, &st, &format!("{key}~t0"), [x, y + 1.8, w, 12.0], 12.0, &t.to_uppercase(), rp);
        }
    }
}

pub(super) fn btn_cls(k: BtnKind) -> &'static str {
    match k {
        BtnKind::Plain | BtnKind::Primary | BtnKind::Danger => "managed-schedule-button",
        BtnKind::Duration => "healthwarning-btn duration",
        BtnKind::Choice => "healthwarning-btn warning-choice",
        BtnKind::Ghost => "healthwarning-btn ghost",
        BtnKind::Action => "managed-schedule-button managed-schedule-action",
        BtnKind::Open => "appgroup-open-action",
    }
}

pub(super) fn paint_btn(b: &mut Builder, tk: &Tokens, key: &str, r: [f64; 4], btn: &Btn, rp: &mut Replay) {
    let (bg, bc, fg): (String, String, String) = match btn.kind {
        BtnKind::Duration => ("rgba(127, 214, 168, 0.08)".into(), "rgba(127, 214, 168, 0.34)".into(), tk.fg.clone()),
        BtnKind::Ghost => ("rgba(0, 0, 0, 0)".into(), "rgba(0, 0, 0, 0)".into(), tk.dim.clone()),
        BtnKind::Open => (tk.card.clone(), tk.accent.clone(), tk.accent.clone()),
        BtnKind::Primary => (tk.accent.clone(), tk.accent.clone(), "rgb(16, 35, 27)".into()),
        BtnKind::Danger => (tk.panel2.clone(), tk.line.clone(), "rgb(223, 120, 110)".into()),
        _ => (tk.panel2.clone(), tk.line.clone(), tk.fg.clone()),
    };
    let rad = if matches!(btn.kind, BtnKind::Open) { [10.0; 4] } else { [12.0; 4] };
    let bw = if matches!(btn.kind, BtnKind::Ghost) { [0.0; 4] } else { [1.0; 4] };
    if btn.kind == BtnKind::Open {
        // `width:100%` inside the 720 px section — the capture's box is 2 px wider than the body
        // padding allows (recorded as a 1.5.26 quirk: the sticky action keeps its own inline size).
        let r = [r[0], r[1], r[2] + 2.0, r[3]];
        b.push_box(r, &mk_style(&bg, bw, four(&bc), rad, "", font(SANS, 18.0, "760", 48.0)), key);
        let tw = measure(rp, &btn.label, SANS, 760, 18.0);
        run(b, &format!("{key}~t0"), &fg, SANS, 18.0, 760, 21.0, r[0] + (r[2] - tw) / 2.0, r[1] + 13.0, &btn.label, rp);
        return;
    }
    b.push_box(r, &mk_style(&bg, bw, four(&bc), rad, "", font(SANS, 18.0, "800", 48.0)), key);
    if btn.detail.is_some() && matches!(btn.kind, BtnKind::Action | BtnKind::Primary) {
        let title = format!("{key}>{}", seg("span", &["managed-schedule-action-title"], None, 0));
        run(b, &format!("{title}~t0"), &tk.fg, SANS, 18.0, 800, 21.0, r[0] + 11.0, r[1] + 8.0, &btn.label, rp);
        if let Some(d) = &btn.detail {
            let det = format!("{key}>{}", seg("span", &["managed-schedule-action-detail"], None, 1));
            run(b, &format!("{det}~t0"), &tk.muted, SANS, EM_SMALL, 500, 17.0, r[0] + 11.0, r[1] + 32.0, d, rp);
        }
        return;
    }
    if matches!(btn.kind, BtnKind::Plain | BtnKind::Primary | BtnKind::Danger) {
        // `.managed-schedule-button` is a `<button>`: centred text, 18 px at `line-height:1.15`
        // (a 20 px line box), wrapped inside the `10px` padding, the whole block centred in the box.
        let lines = wrap_lines(&btn.label, r[2] - 20.0, &mut |s| rp.measure_cached(s, SANS, 700, 18.0, 0.0).width as f64);
        let top = r[1] + (r[3] - lines.len() as f64 * 20.0) / 2.0;
        for (i, line) in lines.iter().enumerate() {
            let tw = measure(rp, line, SANS, 700, 18.0);
            run(b, &format!("{key}~t{i}"), &fg, SANS, 18.0, 700, 20.0, r[0] + (r[2] - tw) / 2.0, top + i as f64 * 20.0, line, rp);
        }
        return;
    }
    // `.healthwarning-btn`'s label is centred on the SHAPED advance at 18/1.18 (a 21 px line box).
    let tw = measure(rp, &btn.label, SANS, 800, 18.0);
    let m = rp.measure_cached(&btn.label, SANS, 800, 18.0, 0.0);
    let _gh = (m.ascent + m.descent) as f64;
    let tx = match btn.kind {
        BtnKind::Choice => r[0] + 13.0,
        _ => r[0] + (r[2] - tw) / 2.0,
    };
    run(b, &format!("{key}~t0"), &fg, SANS, 18.0, 800, 21.0, tx, r[1] + (r[3] - 21.0) / 2.0, &btn.label, rp);
}

/// `.appgroup-action-check`'s box inside a 62 px row (`app-calendar-actions.css:4`): 44 px square,
/// 15 px in, 9 px down. One function, because the hit target and the painted box must be the same
/// rect — a tap that lands on the box has to be the tap the act layer sees.
pub(super) fn check_rect(x: f64, y: f64) -> [f64; 4] {
    [x + 15.0, y + 9.0, 44.0, 44.0]
}

pub(super) fn paint_group_row(b: &mut Builder, tk: &Tokens, key: &str, x: f64, y: f64, w: f64, row: &Row, rp: &mut Replay) {
    let key = if row.done { key.replace("article.appgroup-action-row", "article.appgroup-action-row.is-complete") } else { key.to_string() };
    // `grid-template-columns:44px minmax(0,1fr) auto`, gap 9, padding `9px 11px`, a 4 px accent
    // left border (`app-calendar-actions.css:4`).
    let bc = quad(&tk.line_soft, &tk.line_soft, &tk.line_soft, &tk.accent);
    b.push_box([x, y, w, 62.0], &mk_style(&tk.card, [0.0, 0.0, 0.0, 4.0], bc, [10.0; 4], "", font(SANS, 18.0, "400", 22.0)), &key);
    let check = format!("{key}>{0}", seg("label", &["appgroup-action-check"], None, 0));
    b.push_box(check_rect(x, y), &mk_style("rgba(0, 0, 0, 0)", [1.0; 4], four(&tk.line_soft), [6.0; 4], "", font(SANS, 18.0, "400", 24.0)), &check);
    let copy = format!("{key}>{0}", seg("div", &["appgroup-action-copy"], None, 1));
    let cx = x + 15.0 + 44.0 + 9.0;
    // `.appgroup-action-copy strong` / `small` are their own elements in the DOM.
    run(b, &format!("{copy}>{}~t0", seg("strong", &[], None, 0)), &tk.fg, SANS, 18.0, 400, 22.0, cx, y + 10.0, &row.title, rp);
    run(b, &format!("{copy}>{}~t0", seg("small", &[], None, 0)), &tk.dim, SANS, 14.0, 400, 17.0, cx, y + 35.0, &row.detail, rp);
    let state = format!("{key}>{0}", seg("span", &["appgroup-action-state"], None, 2));
    let sw = measure(rp, &row.state, MONO_VAR_STACK, 760, 12.0);
    let color = if row.done { &tk.accent } else { &tk.dim };
    run(b, &format!("{state}~t0"), color, MONO_VAR_STACK, 12.0, 760, 15.0, x + w - 11.0 - sw, y + 23.0, &row.state, rp);
}
