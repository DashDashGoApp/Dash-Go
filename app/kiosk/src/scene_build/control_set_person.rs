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

use super::control::{font, lh_explicit, lh_normal, style, Painter};
use super::control_set_ui::run_at;
use super::control_overview::wrap_text;
use super::keys::seg;
use crate::kiosk::apps::control_pages::control_people_acts::KeypadView;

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
