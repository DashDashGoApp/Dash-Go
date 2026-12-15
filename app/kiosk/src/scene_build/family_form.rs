//! F15 — the Family Board's FORM, INBOX and DELETE-CONFIRM shapes (`app/ui/family-board.js`
//! `renderForm` `:98-125`, `renderInbox` `:154-165`, `renderConfirm` `:166`).
//!
//! Form geometry (`family-board.css`):
//! * `.fb-card{display:grid;gap:12px;padding:14px}`; `.fb-card-title{font:850 18px/1.2}`.
//! * `.fb-field{display:grid;gap:6px;font-size:14px;font-weight:800}` with
//!   `.fb-field input{min-height:52px;border:1px solid var(--line);border-radius:14px;
//!   font:700 17px/1.2;padding:0 13px}`.
//! * `.fb-choice{display:flex;gap:8px;align-items:center;flex-wrap:wrap}`;
//!   `.fb-choice-label{font-size:14px;font-weight:800;margin-right:4px}`.
//! * `.fb-check{gap:8px}` with a 22x22 checkbox.
//! * `.fb-expiration{display:grid;gap:10px;padding-top:2px;border-top:1px solid var(--line-soft)}`.
//! * `.fb-expiress-presets .fb-choice-button{min-height:42px}` — the quick choices.
//! * `.fb-confirm{position:absolute;inset:0;display:grid;place-items:center;
//!   background:rgba(0,0,0,.55)}` with a `min(460px,100%)` card.
use crate::data::family_api as api;
use crate::kiosk::apps::family::{FamilyApp, Form};
use crate::render::Replay;
use serde_json::Value;

use super::chorewheel_kit::{font, run, style};
use super::family::{action, button_w, note_line, wrap, Cursor, FamilyBody, ACTION_H, GAP, NOTE_LH, PAD};
use super::hit::Hit;
use super::{keys::seg, Builder, Rect};

const FIELD_H: f64 = 52.0;
const CHOICE_H: f64 = 42.0;

pub(crate) fn title(b: &mut Builder, out: &mut FamilyBody, r: Rect, text: &str, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{key}>div~t0"), &st, [r[0], r[1], r[2], 22.0], 22.0, text, false);
}

/// `renderForm` — the add / edit / restore card.
#[allow(clippy::too_many_arguments)]
pub fn form_view(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, form: &Form, _bottom: f64, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let inner_w = cur.w - 2.0 * PAD;
    let mut h = PAD + 22.0 + GAP; // title
    h += NOTE_LH + 6.0 + FIELD_H + GAP; // label + input
    h += NOTE_LH + GAP; // character meter
    h += CHOICE_H + GAP; // priority
    h += 22.0 + GAP; // pin checkbox
    if form.priority != "urgent" { h += 2.0 * NOTE_LH + GAP; }
    if !app.board.alerts_enabled() { h += 2.0 * NOTE_LH + GAP; }
    h += 10.0 + CHOICE_H + NOTE_LH + GAP; // expiration label row + one note line
    h += ACTION_H + PAD;
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["fb-card", "fb-form"], None, 0));
    b.push_box(r, &st, &ckey);

    let mut y = r[1] + PAD;
    let head = if form.mode == "add" { "Add household message" } else { "Edit Family Note" };
    title(b, out, [r[0] + PAD, y, inner_w, 22.0], head, &ckey, rp);
    y += 22.0 + GAP;

    // `.fb-field` label + input (the OSK target).
    let flabel = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{ckey}>label~t0"), &flabel, [r[0] + PAD, y, inner_w, NOTE_LH], NOTE_LH, "Household message", false);
    y += NOTE_LH + 6.0;
    let input = [r[0] + PAD, y, inner_w, FIELD_H];
    let ist = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
    b.push_box(input, &ist, &format!("{ckey}>{}", seg("input", &[], None, 0)));
    let shown = if form.text.is_empty() { "" } else { form.text.as_str() };
    run(b, rp, &mut out.runs, &format!("{ckey}>input~t0"), &ist, [input[0] + 13.0, y, inner_w - 26.0, 20.0], 20.0, shown, false);
    out.fields.push(input);
    y += FIELD_H + GAP;

    note_line(b, out, [r[0] + PAD, y, inner_w, NOTE_LH], &format!("{}/320 characters", form.text.chars().count()), &ckey, rp);
    y += NOTE_LH + GAP;

    // Priority choice.
    y = choice_row(b, out, [r[0] + PAD, y], inner_w, "Priority", &[("normal", "Normal"), ("urgent", "Urgent")], &form.priority, "prio", &ckey, rp) + GAP;

    // `.fb-check`: a 22 px checkbox + label.
    let box_r = [r[0] + PAD, y, 22.0, 22.0];
    let cst = style(C.card, 1.0, if form.pinned { C.accent } else { C.line }, 6.0, C.fg, font("Libre Franklin", 16.0, "400"));
    b.push_box(box_r, &cst, &format!("{ckey}>{}", seg("input", &["fb-check"], None, 0)));
    if form.pinned {
        let mark = style("transparent", 0.0, C.line, 0.0, C.accent, font("Libre Franklin", 16.0, "800"));
        run(b, rp, &mut out.runs, &format!("{ckey}>check~t0"), &mark, box_r, 22.0, "\u{2713}", true);
    }
    out.hits.push(Hit::new([r[0] + PAD, y, inner_w, 22.0], "pin".into()));
    let pin_label = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "700"));
    run(b, rp, &mut out.runs, &format!("{ckey}>label[1]~t0"), &pin_label, [r[0] + PAD + 30.0, y, inner_w - 30.0, 22.0], 22.0, "Pin as the dashboard message when urgent", false);
    y += 22.0 + GAP;

    if form.priority != "urgent" {
        for line in wrap("Pinned normal notes stay inside Family Message Board. Only urgent notes use the dashboard alert.", inner_w, rp) {
            note_line(b, out, [r[0] + PAD, y, inner_w, NOTE_LH], &line, &ckey, rp);
            y += NOTE_LH;
        }
        y += GAP;
    }
    if !app.board.alerts_enabled() {
        note_line(b, out, [r[0] + PAD, y, inner_w, NOTE_LH], "Urgent Family Board alerts are currently off on the dashboard.", &ckey, rp);
        y += NOTE_LH;
        action(b, out, [r[0] + PAD, y], "Turn urgent alerts on", "settings:toggle", "", &ckey, 0, rp);
        y += ACTION_H + GAP;
    }

    // Expiration section (`.fb-expiration` bordered top, 10 px gap).
    let sep = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 14.0, "400"));
    let mut sep_st = sep;
    sep_st.border_width = [1.0, 0.0, 0.0, 0.0];
    sep_st.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
    sep_st.border_color = [C.line_soft.into(), C.line.into(), C.line.into(), C.line.into()];
    b.push_box([r[0] + PAD, y, inner_w, 1.0], &sep_st, &format!("{ckey}>{}", seg("section", &["fb-expiration"], None, 0)));
    y += 10.0;
    let kinds: Vec<(&str, &str)> = if form.mode == "edit" && form.expiration.get("expiresAt").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
        vec![("keep", "Keep current"), ("none", "No expiration"), ("date", "On a date"), ("duration", "After a duration")]
    } else {
        vec![("none", "No expiration"), ("date", "On a date"), ("duration", "After a duration")]
    };
    let kind = form.expiration.get("kind").and_then(Value::as_str).unwrap_or("none").to_string();
    y = choice_row(b, out, [r[0] + PAD, y], inner_w, "Expiration", &kinds, &kind, "exp", &ckey, rp) + 10.0;
    let exp_note = match kind.as_str() {
        "keep" => api::expiration_label(&form.expiration, &crate::time::tz::Zone::load_default(), 0),
        "date" => "The note expires at the next local midnight after this date.".to_string(),
        "duration" => "Minutes: 1\u{2013}1,440. Hours: 1\u{2013}168. The server starts the duration when you save.".to_string(),
        _ => "Keeps until archived.".to_string(),
    };
    for line in wrap(&exp_note, inner_w, rp).into_iter().take(2) {
        note_line(b, out, [r[0] + PAD, y, inner_w, NOTE_LH], &line, &ckey, rp);
        y += NOTE_LH;
    }
    if kind == "date" {
        let date = form.expiration.get("date").and_then(Value::as_str).unwrap_or("");
        let fr = [r[0] + PAD, y, inner_w, FIELD_H];
        let dst = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
        b.push_box(fr, &dst, &format!("{ckey}>{}", seg("input", &["fb-date"], None, 0)));
        run(b, rp, &mut out.runs, &format!("{ckey}>date~t0"), &dst, [fr[0] + 13.0, y, inner_w - 26.0, 20.0], 20.0, if date.is_empty() { "YYYY-MM-DD" } else { date }, false);
        out.fields.push(fr);
        y += FIELD_H + 10.0;
    }
    if kind == "duration" {
        let amount = form.expiration.get("amount").and_then(Value::as_str).unwrap_or("30");
        let fr = [r[0] + PAD, y, inner_w, FIELD_H];
        let dst = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
        b.push_box(fr, &dst, &format!("{ckey}>{}", seg("input", &["fb-amount"], None, 0)));
        run(b, rp, &mut out.runs, &format!("{ckey}>amount~t0"), &dst, [fr[0] + 13.0, y, inner_w - 26.0, 20.0], 20.0, amount, false);
        out.fields.push(fr);
        y += FIELD_H + 10.0;
        y = choice_row(b, out, [r[0] + PAD, y], inner_w, "Unit", &[("minutes", "Minutes"), ("hours", "Hours")], form.expiration.get("unit").and_then(Value::as_str).unwrap_or("minutes"), "unit", &ckey, rp) + 10.0;
        let mut x = r[0] + PAD;
        let plabel = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
        run(b, rp, &mut out.runs, &format!("{ckey}>presets~t0"), &plabel, [x, y, 100.0, NOTE_LH], NOTE_LH, "Quick choices", false);
        x += 104.0;
        for (amount_v, unit, label) in [("15", "minutes", "15 min"), ("30", "minutes", "30 min"), ("1", "hours", "1 hour"), ("2", "hours", "2 hours"), ("4", "hours", "4 hours")] {
            let w = button_w(label, rp);
            let tag = format!("preset:{amount_v}:{unit}");
            action(b, out, [x, y], label, &tag, "", &ckey, 0, rp);
            x += w + 8.0;
        }
        y += CHOICE_H + 10.0;
    }

    let save = action(b, out, [r[0] + PAD, y], "Save Family Note", "save", "primary", &ckey, 0, rp);
    action(b, out, [r[0] + PAD + save + 8.0, y], "Cancel", "cancel", "", &ckey, 0, rp);
}

/// A `.fb-choice` row: label then pill buttons; returns the row's bottom `y`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn choice_row(b: &mut Builder, out: &mut FamilyBody, at: [f64; 2], w: f64, label: &str, options: &[(&str, &str)], value: &str, prefix: &str, key: &str, rp: &mut Replay) -> f64 {
    let cl = out.colors.clone();
    let C = cl.strs();
    let lw = rp.measure_cached(label, "Libre Franklin", 800, 14.0, 0.0).width as f64 + 4.0;
    let lst = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{key}>label[{prefix}]~t0"), &lst, [at[0], at[1], lw, CHOICE_H], CHOICE_H, label, false);
    let mut x = at[0] + lw;
    for (id, name) in options {
        let on = *id == value;
        let bw = button_w(name, rp);
        let r = [x, at[1], bw, CHOICE_H];
        let (border, color) = if on { (C.accent, C.accent) } else { (C.line, C.fg) };
        let st = style(C.card, 1.0, border, 14.0, color, font("Libre Franklin", 15.0, "800"));
        let bkey = format!("{key}>{}", seg("button", &["fb-choice-button"], None, 0));
        b.push_box(r, &st, &bkey);
        run(b, rp, &mut out.runs, &format!("{bkey}~t0"), &st, r, CHOICE_H, name, true);
        out.hits.push(Hit::new(r, format!("{prefix}:{id}")));
        x += bw + 8.0;
        if x > at[0] + w - 40.0 { break }
    }
    at[1] + CHOICE_H
}
