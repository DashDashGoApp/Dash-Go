//! F22f — the System page's bounded OUTPUT CONSOLE (`ctrlShowOutputConsole`, `control-core.js:92-100`),
//! split out of `control_sys_ui.rs` for the 400-line guard.
//!
//! The wrap is the card BODY's own child (`#ctrl .ctrlsecbody.hasoutputconsole` — the class the JS
//! adds to `wrap.parentElement`), full body width, `margin:14px 0 4px`, radius 14
//! (`console-shell-tabs.css:3-13`); head `min-height:48` + `padding:8px 10px 8px 14px` + the 48 px
//! close pill + `border-bottom:1px` = 65 px (`:19-43`); the `pre` pads `13px 14px 15px`, is
//! `max-height:min(34vh,320px)` and scrolls (`:44-63`). MEASURED on `controlsyslog`: wrap
//! `[292,879.38,1336,221]`, head 65, title glyph at head+24, close pill 73x48 at 1544, pre 154
//! (13 + 7*18 + 15) with the glyphs at x=307.
//!
//! RAM bound: the caller keeps at most `system_api::LOG_CAP` bytes; this painter draws the first
//! `system_api::LOG_PAINT_MAX` lines inside the capped box (a longer log scrolls, exactly like the
//! reference's `overflow-y:auto`).
use super::control::{font, lh_explicit, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;
use super::control_sys_ui::{gh, hinted};

/// The bounded output console (`ctrlShowOutputConsole`, `control-core.js:92-100`) painted OPEN.
///
/// `parent` is the card BODY's key (the JS adds `hasoutputconsole` to `wrap.parentElement`), so the
/// wrap is that body's own child at index `idx` (`div#ctrlupdatelogwrap[1]`). The pre pads
/// `13px 14px 15px`, is `max-height:min(34vh,320px)` and scrolls (`console-shell-tabs.css:44-63`).
///
/// RAM bound: the caller keeps at most `system_api::LOG_CAP` bytes; this painter draws the first
/// `system_api::LOG_PAINT_MAX` lines inside the capped box (a longer log scrolls, exactly like the
/// reference's `overflow-y:auto`).
///
/// The WRAP's fill is `--ctrl-fill` on `--ctrl-line-soft`: `theme-weather.css:67-74`
/// (`#ctrl .ctrloutputconsole{background:var(--ctrl-fill);border-color:var(--ctrl-line-soft)}`) is
/// the LAST word in the bundle, so the gradient that `console-shell-tabs.css:3-13` declares is reset
/// by its `background` shorthand, and the flat `rgba(0,0,0,.30)` at `:69-72` only ever applied to
/// `body.ctrl-lite` (a tier D52 deleted). Witnessed by `controlsyslog_1920x1080_base`
/// (`div.ctrloutputconsole#ctrlupdatelogwrap`: `bg rgba(255,255,255,0.024)`, no `bgi`). The head, the
/// pill and the `pre` are unaffected.
#[allow(clippy::too_many_arguments)]
pub(crate) fn console(p: &mut Painter, parent: &str, id: &str, idx: usize, title: &str, text: &str, x: f64, w: f64, y: f64, vh: f64) -> f64 {
    let tok = p.t.clone();
    let wrap_key = format!("{parent}>{}", seg("div", &["ctrloutputconsole"], Some(&format!("{id}wrap")), idx));
    let mono_lh = lh_explicit(13.0, 1.45);
    let avail = w - 30.0;
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines().take(crate::data::system_api::LOG_PAINT_MAX) {
        for l in wrap_text(p, raw, "DM Mono", 500, 13.0, avail) {
            lines.push(l);
        }
    }
    // A trailing newline paints ONE MORE (empty) line under `white-space:pre-wrap`
    // (`console-shell-tabs.css:61`): the captured pre is 154 px = 13 + 7*18 + 15.
    if text.ends_with('\n') && lines.len() < crate::data::system_api::LOG_PAINT_MAX {
        lines.push(String::new());
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let pre_h = (13.0 + lines.len() as f64 * mono_lh + 15.0).min((vh * 0.34).min(320.0));
    let h = 1.0 + 65.0 + pre_h + 1.0;
    p.boxy([x, y, w, h], &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "750", 0.0)), &wrap_key);
    let head = format!("{wrap_key}>{}", seg("div", &["ctrloutputhead"], None, 0));
    // MEASURED: the head box is 65 px (48 min-height + 16 padding + its 1 px border-bottom).
    // `.ctrloutputhead{…border-bottom:1px solid var(--ctrl-line-soft)}` — the capture's
    // `bw [0,0,1,0]` / `bc bottom rgb(48,50,57)`.
    let mut hst = style("rgba(255, 255, 255, 0.05)", "", 1.0, tok.line_soft.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "750", 0.0));
    hst.border_width = [0.0, 0.0, 1.0, 0.0];
    hst.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
    p.boxy([x + 1.0, y + 1.0, w - 2.0, 65.0], &hst, &head);
    let tk = format!("{head}>{}", seg("div", &["ctrloutputtitle"], None, 0));
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "750", 0.0));
    tst.font.text_transform = "uppercase".into();
    let tgh = gh(p, 13.0, 850);
    // The title is centred on the head's 48 px content row (glyph at head+24, `controlsyslog`).
    p.run([x + 15.0, y + 1.0 + 8.0 + (48.0 - tgh) / 2.0, w - 140.0, tgh], title, &tst, &format!("{tk}~t0"));
    // The close pill is a plain `cbtn` whose label is a text node: `padding:7px 12px`, `min-height:48`.
    let lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0));
    let label = "\u{00d7} Close";
    let tw = hinted(p, label, "Libre Franklin", 400, 14.0, 0.0);
    // WebKit rounds the pill's border box to the layout unit: 47.0 + 26 -> 73.00 px.
    let cw = (tw + 26.0).ceil();
    // The head's own 10 px right padding sits inside its border box (`padding:8px 10px 8px 14px`,
    // `console-shell-tabs.css:19-43`): the pill's right edge is `wrap.right - 1 - 10`, which the
    // capture confirms — `[1544, 888.375, 73, 48]` in a `[292,879.375,1336,221]` wrap. The 11 here
    // put the pill one whole pixel right of WebKit.
    let cp = [x + w - 1.0 - 10.0 - cw, y + 9.0, cw, 48.0];
    let ck = format!("{head}>{}", seg("button", &["cbtn", "ctrloutputclose"], None, 0));
    p.boxy(cp, &style("rgba(255, 255, 255, 0.07)", "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &ck);
    let lgh = gh(p, 14.0, 400);
    p.centred(cp[0], cp[2], cp[1] + (cp[3] - lgh) / 2.0, label, &lst, &format!("{ck}~t0"), lgh);
    p.hit(cp, "sys:log-close");
    let pk = format!("{wrap_key}>{}", seg("pre", &[], Some(id), 0));
    p.boxy([x + 1.0, y + 66.0, w - 2.0, pre_h], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("DM Mono", 13.0, "500", 0.0)), &pk);
    let mut ly = y + 66.0 + 13.0;
    let bottom = y + 66.0 + pre_h;
    for line in &lines {
        if ly + mono_lh > bottom {
            break;
        }
        p.run([x + 15.0, ly, w - 30.0, mono_lh], line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("DM Mono", 13.0, "500", 0.0)), &format!("{pk}~t0"));
        ly += mono_lh;
    }
    y + h + 4.0
}
