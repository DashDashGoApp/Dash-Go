//! FX66-1/FX66-2 — the People card's two inline editors and the inbox-PIN keypad, painted 1:1 with
//! `peopleRenameForm` / `peopleInboxPINForm` (`control-people.js:216-243`) and
//! `peopleOpenInboxPINKeypad` (`control-people-pin-keypad.js`).
//!
//! **No capture of either state exists** (the frozen `controlsetpeople` capture is the roster's
//! closed row state, which this module never touches). Both chains below are therefore derived from
//! the SAME `.people-editor` geometry the captured Add form pins: padding 15, border 1, radius 16,
//! grid `gap:10`, title 18/850 at 1.22, `.people-field` = label 13/800 uppercase + `gap:7` + the
//! 52 px `.people-text-input` (`consistency.css:51-67`), action row 48 px. The Add form's measured
//! chain (title 16, note 44, label 72, input 95) reproduces from that rule set, so the rename form is
//! the same chain with the note row removed and the PIN form is it with a wrapped note and two fields.
//!
//! CSS quoted: `.people-rename-actions{margin-top:2px}` (`people.css:15`),
//! `.people-pin-editor{border-color:var(--accent)}` (`:31`), `.people-pin-input{letter-spacing:.18em}`
//! (`:32`), and the keypad's own file: `#people-inbox-pin-keypad{position:fixed;inset:0;z-index:10050;
//! display:none;place-items:center;padding:clamp(12px,3vw,28px);background:rgba(0,0,0,.64)}` (`:7`),
//! `.people-pin-keypad-panel{width:min(100%,390px);display:grid;gap:12px;padding:clamp(16px,3vw,24px);
//! border:1px;border-radius:18px;background:var(--card);box-shadow:0 20px 50px rgba(0,0,0,.42)}` (`:9`),
//! title 21/900/1.2, detail 14/1.38 with `margin-top:-5px`, display `min-height:64` mono 30/900
//! `letter-spacing:.2em`, notice `min-height:1.25em` 13/750/1.35 centred, the 3-column 58 px key grid
//! with `gap:9`, and the two 52 px action buttons.
use serde_json::Value;

use super::control::{font, lh_explicit, lh_normal, style, Painter};
use super::control_set::OskField;
use super::control_set_ui::{field_border, pill, pill_w, run_at};
use super::control_overview::wrap_text;
use super::keys::seg;
use crate::kiosk::apps::control_pages::control_people_acts::{KeypadView, PinField, PinForm, RenameForm};

/// `.people-editor`'s own box (`people.css:4`), shared with the captured Add form.
const PAD: f64 = 15.0;
const RADIUS: f64 = 16.0;
const GAP: f64 = 10.0;
/// `#ctrl .oskfield,.people-text-input{min-height:52px;border-radius:var(--ctrl-radius-sm)=10}`.
const FIELD_H: f64 = 52.0;
const FIELD_R: f64 = 10.0;

/// `div.people-field`'s label + `gap:7` + input: its height, and where the input starts.
fn field_h(p: &mut Painter, label: &str) -> (f64, f64) {
    let _ = label;
    let lh = lh_normal(p.rp, "Libre Franklin", 800, 13.0, 0.0);
    (lh + 7.0 + FIELD_H, lh + 7.0)
}

/// One `div.people-field` inside a form: the uppercase label over the entry box.
fn field_label(p: &mut Painter, parent: &str, idx: usize, text: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let fk = format!("{parent}>{}", seg("label", &["people-field"], None, idx));
    let lk = format!("{fk}>{}", seg("span", &["people-field-label"], None, 0));
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
    lst.font.text_transform = "uppercase".into();
    let (_, input_off) = field_h(p, text);
    run_at(p, x, y, w, text, &lst, &format!("{lk}~t0"));
    y + input_off
}

/// The rename form's vertical chain, relative to the form's own top: `(title_lh, field_off,
/// actions_off, height)`. 15 pad + title 21.96 + gap + field + gap + the action row's
/// `margin-top:2px` + its 48 px + 15 pad.
pub(crate) fn rename_geom(p: &mut Painter) -> (f64, f64, f64, f64) {
    let (field_off, _) = field_h(p, "Name");
    let title_lh = lh_explicit(18.0, 1.22);
    let actions_off = PAD + title_lh + GAP + field_off + GAP + 2.0;
    (title_lh, field_off, actions_off, actions_off + 48.0 + PAD)
}

/// The row's own height while it shows the rename form (the row box is painted before its content).
pub(crate) fn rename_h(p: &mut Painter) -> f64 {
    rename_geom(p).3
}

/// `peopleRenameForm(person)`: title, the prefilled `Name` field, `Save name` + `Cancel`.
pub(crate) fn rename_form(p: &mut Painter, form: &RenameForm, osk: Option<&OskField>, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("section", &["people-editor", "people-rename-editor"], None, 0));
    let x2 = x + PAD;
    let w2 = w - 2.0 * PAD;
    let (title_lh, _, actions_off, h) = rename_geom(p);
    p.boxy([x, y, w, h], &style("rgba(255, 255, 255, 0.045)", "", 1.0, tok.line.as_str(), RADIUS, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &key);
    let tkey = format!("{key}>{}", seg("div", &["people-editor-title"], None, 0));
    run_at(p, x2, y + PAD, w2, "Rename household member", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &format!("{tkey}~t0"));
    // `.people-field`: the label, then the live input (`oskInput`'s field: the seam's value/caret
    // while focused, the form's own value otherwise).
    let iy = field_label(p, &key, 0, "Name", x2, w2, y + PAD + title_lh + GAP);
    let tag = format!("osk:people:rename:{}", form.id);
    let focused = osk.is_some_and(|o| o.tag == tag);
    let ik = format!("{key}>{}>{}", seg("label", &["people-field"], None, 0), seg("input", &["people-text-input", "oskfield"], None, 0));
    let bc = field_border(&p.t, focused);
    p.boxy([x2, iy, w2, FIELD_H], &style(tok.panel.as_str(), "", 1.0, bc, FIELD_R, "rgba(255, 255, 255, 0.035) 0px 1px 0px 0px inset", tok.fg.as_str(), font("Libre Franklin", 17.0, "700", 0.0)), &ik);
    p.hit([x2, iy, w2, FIELD_H], &tag);
    match osk.filter(|o| o.tag == tag) {
        Some(o) => super::control_set_ui::osk_value(p, &ik, [x2, iy, w2, FIELD_H], "Person name", &o.text, o.caret, 17.0, 700),
        None => run_at(p, x2 + 14.0, iy, w2 - 28.0, "Person name", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 17.0, "700", 0.0)), &format!("{ik}~t0")),
    }
    // `.ctrlrow.compact.people-rename-actions{margin-top:2px}`: `Save name` (`.on`) + `Cancel`.
    let ar = format!("{key}>{}", seg("div", &["ctrlrow", "compact", "people-rename-actions"], None, 0));
    let sy = y + actions_off;
    let (bw, cw) = (pill_w(p, "Save name", 15.0, 800), pill_w(p, "Cancel", 15.0, 800));
    pill(p, &ar, 0, "pp:rename-save", "Save name", &["on"], x2, sy, bw, 48.0);
    pill(p, &ar, 1, "pp:cancel", "Cancel", &[], x2 + bw + 12.0, sy, cw, 48.0);
    y + h
}

/// `peopleInboxPINForm`'s note (`control-people.js:131`).
const PIN_NOTE: &str = "This PIN protects this inbox on the shared display. Tap each field to open the numeric keypad. You can remove or replace a forgotten PIN here without deleting messages.";

/// The PIN form's chain, relative to its top: `(note_off, note_lh, note_lines, field_off,
/// actions_off, height)`. `.people-editor-note{margin-top:-4px}` collapses the grid's 10 px gap to 6;
/// `.people-pin-fields` has no rule of its own, so its two `.people-field` blocks stack flush.
pub(crate) fn pin_geom(p: &mut Painter, outer_w: f64) -> (f64, f64, f64, f64, f64, f64) {
    let w2 = outer_w - 2.0 * PAD;
    let note_lh = lh_explicit(14.0, 1.4);
    let note_lines = wrap_text(p, PIN_NOTE, "Libre Franklin", 400, 14.0, w2).len().max(1) as f64;
    let note_off = lh_explicit(18.0, 1.22) + 6.0;
    let (field_off, _) = field_h(p, "New personal inbox PIN");
    let actions_off = PAD + note_off + note_lh * note_lines + GAP + field_off * 2.0 + GAP;
    (note_off, note_lh, note_lines, field_off, actions_off, actions_off + 48.0 + PAD)
}

/// The row's own height while it shows the inbox-PIN form.
pub(crate) fn pin_h(p: &mut Painter, outer_w: f64) -> f64 {
    pin_geom(p, outer_w).5
}

/// `peopleInboxPINForm(person)`: title, its note, the two keypad-entry fields and the form's actions.
pub(crate) fn pin_form(p: &mut Painter, person: &Value, form: &PinForm, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let configured = PinForm::configured(person);
    let key = format!("{parent}>{}", seg("section", &["people-editor", "people-pin-editor"], None, 0));
    let x2 = x + PAD;
    let w2 = w - 2.0 * PAD;
    let title = if configured { "Change personal inbox PIN" } else { "Set personal inbox PIN" };
    let note = PIN_NOTE;
    let (note_off, note_lh, note_lines, field_off, actions_off, h) = pin_geom(p, w);
    p.boxy([x, y, w, h], &style("rgba(255, 255, 255, 0.045)", "", 1.0, "rgb(143, 196, 166)", RADIUS, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &key);
    let tkey = format!("{key}>{}", seg("div", &["people-editor-title"], None, 0));
    run_at(p, x2, y + PAD, w2, title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &format!("{tkey}~t0"));
    let nkey = format!("{key}>{}", seg("div", &["people-editor-note"], None, 1));
    let mut ny = y + PAD + note_off;
    let nst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 14.0, "400", 0.0));
    for line in wrap_text(p, note, "Libre Franklin", 400, 14.0, w2) {
        run_at(p, x2, ny, w2, &line, &nst, &format!("{nkey}~t0"));
        ny += note_lh;
    }
    let fields = format!("{key}>{}", seg("div", &["people-pin-fields"], None, 2));
    let mut fy = y + PAD + note_off + note_lh * note_lines + GAP;
    for (i, f) in [PinField::Pin, PinField::Confirm].into_iter().enumerate() {
        let label = if i == 0 { "New personal inbox PIN" } else { "Repeat personal inbox PIN" };
        let iy = field_label(p, &fields, i, label, x2, w2, fy);
        // `button.people-text-input.people-pin-input.people-pin-entry`: the `•` run (or `Tap to enter`)
        // on the left, the `Edit`/`Open keypad` caption right-aligned.
        let bk = format!("{fields}>{}>{}", seg("label", &["people-field"], None, i), seg("button", &["people-text-input", "people-pin-input", "people-pin-entry"], None, 0));
        p.boxy([x2, iy, w2, FIELD_H], &style(tok.panel.as_str(), "", 1.0, tok.line.as_str(), FIELD_R, "rgba(255, 255, 255, 0.035) 0px 1px 0px 0px inset", tok.fg.as_str(), font("DM Mono", 17.0, "850", 0.15 * 17.0)), &bk);
        let (value, action) = form.entry(f);
        let vst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("DM Mono", 17.0, "850", 0.15 * 17.0));
        let vw = super::control_disp_util::run_width(p, &value, &vst).min(w2 - 28.0 - 90.0);
        p.run([x2 + 14.0, iy + (FIELD_H - lh_explicit(17.0, 1.2)) / 2.0, vw.max(1.0), lh_explicit(17.0, 1.2)], &value, &vst, &format!("{bk}>{}~t0", seg("span", &["people-pin-entry-value"], None, 0)));
        // `.people-pin-entry-action{color:var(--accent);font-size:13px;font-weight:850}` (`:4`).
        let ast = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.accent.as_str(), font("Libre Franklin", 13.0, "750", 0.0));
        let aw = super::control_disp_util::run_width(p, action, &ast);
        let lh = lh_normal(p.rp, "Libre Franklin", 850, 13.0, 0.0);
        p.run([x2 + w2 - 14.0 - aw, iy + (FIELD_H - lh) / 2.0, aw.max(1.0), lh], action, &ast, &format!("{bk}>{}~t0", seg("span", &["people-pin-entry-action"], None, 1)));
        p.hit([x2, iy, w2, FIELD_H], if i == 0 { "pp:edit:pin" } else { "pp:edit:confirm" });
        fy += field_off;
    }
    let ar = format!("{key}>{}", seg("div", &["ctrlrow", "compact"], None, 3));
    let label = if configured { "Change inbox PIN" } else { "Set inbox PIN" };
    let (bw, cw) = (pill_w(p, label, 15.0, 800), pill_w(p, "Cancel", 15.0, 800));
    let sy = y + actions_off;
    pill(p, &ar, 0, "pp:pin-save", label, &["on"], x2, sy, bw, 48.0);
    pill(p, &ar, 1, "pp:cancel", "Cancel", &[], x2 + bw + 12.0, sy, cw, 48.0);
    y + h
}

/// The fixed inbox-PIN keypad (`#people-inbox-pin-keypad.show`): the full-viewport scrim, the centred
/// panel, the `•` display, the notice line, the 1-9/Clear/0/⌫ grid and `Cancel`/`OK`.
///
/// 1.5.26 paints it OVER everything at `z-index:10050`, outside the console panel, so this is called
/// after the console's clips pop (`scene_build/control.rs`, beside the calendar popup).
pub(crate) fn keypad(p: &mut Painter, view: &KeypadView<'_>, vw: f64, vh: f64) -> f64 {
    let tok = p.t.clone();
    let pad = (0.03 * vw).clamp(12.0, 28.0);
    let inner = (0.03 * vw).clamp(16.0, 24.0);
    let w = 390.0f64.min(vw - 2.0 * pad);
    let title_lh = lh_explicit(21.0, 1.2);
    let detail_lh = lh_explicit(14.0, 1.38);
    let dlines = wrap_text(p, view.detail, "Libre Franklin", 400, 14.0, w - 2.0 - 2.0 * inner).len().max(1) as f64;
    let notice_lh = 13.0 * 1.35;
    let display_h = 64.0;
    let key_h = 58.0;
    let grid_h = 4.0 * key_h + 3.0 * 9.0;
    let h = 2.0 + 2.0 * inner + title_lh + (12.0 - 5.0) + detail_lh * dlines + 12.0 + display_h + 12.0 + notice_lh + 12.0 + grid_h + 12.0 + 52.0;
    let px = ((vw - w) / 2.0 * 64.0).round() / 64.0;
    let py = ((vh - h) / 2.0 * 64.0).round() / 64.0;
    // `#people-inbox-pin-keypad` is appended to `body` (`peopleInboxPINKeypadRoot`), so its owner key
    // hangs off the root the console paints under, not off the console panel.
    let (html, body) = super::control_painter::roots();
    let root = format!("{html}>{body}>{}", seg("div", &["people-pin-keypad", "show"], Some("people-inbox-pin-keypad"), 0));
    p.boxy([0.0, 0.0, vw, vh], &style("rgba(0, 0, 0, 0.64)", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0)), &root);
    let panel = format!("{root}>{}", seg("section", &["people-pin-keypad-panel"], None, 0));
    p.boxy([px, py, w, h], &style("rgba(255, 255, 255, 0.045)", "", 1.0, tok.line.as_str(), 18.0, "rgba(0, 0, 0, 0.42) 0px 20px 50px 0px", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0)), &panel);
    let ix = px + 1.0 + inner;
    let iw = w - 2.0 - 2.0 * inner;
    let mut y = py + 1.0 + inner;
    run_at(p, ix, y, iw, view.title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 21.0, "900", 0.0)), &format!("{}~t0", seg("div", &["people-pin-keypad-title"], None, 0)));
    y += title_lh + 7.0;
    let dst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 14.0, "400", 0.0));
    let dkey = format!("{panel}>{}", seg("div", &["people-pin-keypad-detail"], None, 0));
    for line in wrap_text(p, view.detail, "Libre Franklin", 400, 14.0, iw) {
        run_at(p, ix, y, iw, &line, &dst, &format!("{dkey}~t0"));
        y += detail_lh;
    }
    y += 12.0;
    // `.people-pin-keypad-display`: `min-height:64`, centred mono 30/900 `.2em`; empty is `—`.
    let disp_key = format!("{panel}>{}", seg("div", &["people-pin-keypad-display"], None, 1));
    p.boxy([ix, y, iw, display_h], &style(tok.panel.as_str(), "", 1.0, tok.line.as_str(), 14.0, "", tok.fg.as_str(), font("DM Mono", 30.0, "900", 0.2 * 30.0)), &disp_key);
    let n = view.value.chars().count();
    let text = if n == 0 { "\u{2014}".to_string() } else { "\u{2022}".repeat(n) };
    let dlh = lh_normal(p.rp, "DM Mono", 900, 30.0, 0.2 * 30.0);
    p.centred(ix + 1.0, iw - 2.0, y + (display_h - dlh) / 2.0, &text, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("DM Mono", 30.0, "900", 0.2 * 30.0)), &format!("{disp_key}~t0"), dlh);
    y += display_h + 12.0;
    // `.people-pin-keypad-notice`: `min-height:1.25em`, warn colour, centred.
    let nkey = format!("{panel}>{}", seg("div", &["people-pin-keypad-notice"], None, 2));
    if !view.notice.is_empty() {
        // `.people-pin-keypad-notice{color:var(--warn)}` (`:13`) — `--warn` is declared NOWHERE in
        // the frozen bundle (`base.css` has no such custom property), so the declaration is invalid
        // at computed-value time and the line inherits the panel's `--fg`, exactly like
        // `.people-impact`'s dead `var(--muted)` grab.
        p.centred(ix, iw, y, view.notice, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "750", 0.0)), &format!("{nkey}~t0"), notice_lh);
    }
    y += notice_lh + 12.0;
    let grid = format!("{panel}>{}", seg("div", &["people-pin-keypad-grid"], None, 3));
    let kw = (iw - 2.0 * 9.0) / 3.0;
    let labels = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "Clear", "0", "\u{232b}"];
    for (i, label) in labels.iter().enumerate() {
        let (r, c) = (i / 3, i % 3);
        let bx = ix + c as f64 * (kw + 9.0);
        let by = y + r as f64 * (key_h + 9.0);
        let small = label.len() > 1;
        let cls: &[&str] = if small { &["cbtn", "people-pin-keypad-key", "people-pin-keypad-small"] } else { &["cbtn", "people-pin-keypad-key"] };
        let bk = format!("{grid}>{}", seg("button", cls, None, i));
        let px2 = if small { 15.0 } else { 22.0 };
        let st = style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", px2, "850", 0.0));
        p.boxy([bx, by, kw, key_h], &st, &bk);
        let lh = lh_normal(p.rp, "Libre Franklin", 850, px2, 0.0);
        p.centred(bx + 1.0, kw - 2.0, by + (key_h - lh) / 2.0, label, &st, &format!("{bk}~t0"), lh);
        let tag = match *label {
            "Clear" => "pp:clear".to_string(),
            "\u{232b}" => "pp:erase".to_string(),
            d => format!("pp:d:{d}"),
        };
        p.hit([bx, by, kw, key_h], &tag);
    }
    y += grid_h + 12.0;
    let acts = format!("{panel}>{}", seg("div", &["people-pin-keypad-actions"], None, 4));
    let aw = (iw - 9.0) / 2.0;
    for (i, (label, tag, extra)) in [("Cancel", "pp:close", &[][..]), ("OK", "pp:ok", &["on"][..])].into_iter().enumerate() {
        let bx = ix + i as f64 * (aw + 9.0);
        let cls: &[&str] = if i == 1 { &["cbtn", "on"] } else { &["cbtn"] };
        let bk = format!("{acts}>{}", seg("button", cls, None, i));
        let (bg, bc) = if i == 1 { ("rgba(143, 196, 166, 0.18)", "rgba(143, 196, 166, 0.68)") } else { (tok.fill_quiet.as_str(), tok.line_soft.as_str()) };
        let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0));
        p.boxy([bx, y, aw, 52.0], &st, &bk);
        let lh = lh_normal(p.rp, "Libre Franklin", 800, 15.0, 0.0);
        p.centred(bx + 1.0, aw - 2.0, y + (52.0 - lh) / 2.0, label, &st, &format!("{bk}~t0"), lh);
        p.hit([bx, y, aw, 52.0], tag);
        let _ = extra;
    }
    h
}
