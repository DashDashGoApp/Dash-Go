//! The Messages page's `caction` OPTION button (`button.cbtn.actionbtn[.on][.<extra>]`) and its
//! owner-key helper -- split out of `control_content_ui.rs` for the 400-line guard.
use super::control::{font, style, Painter};
use super::control_content_ui::gh;
use super::keys::seg;
use super::control_content_ui::classed_at;


/// One `caction` option button: `button.cbtn.actionbtn[.on][.<extra>]` — the picker grids' own
/// class list (`weightoption` for a weight preset; none for a duration preset).
#[allow(clippy::too_many_arguments)]
pub(crate) fn opt_button(p: &mut Painter, parent: &str, idx: usize, label: &str, on: bool, extra: &str, tag: &str, r: [f64; 4]) {
    let tok = p.t.clone();
    // An option button wraps its label in `span.bt{font-size:16px;line-height:1.15}`
    // (`layout.css:189`); the run sits at `border + padding-top + half-leading` = 12 px from the
    // button's top and at `padding-left` 12 + 1 (measured on `controltemp`: button 691 → bt 703,
    // x 376 → 389; `.msgweight-grid .actionbtn{padding:7px 9px}`, `message-scroll-feed.css:235`).
    // `caction()` builds `button.cbtn.actionbtn[.on][.<extra>]` (`control-content-osk.js:23,40-41`),
    // so `actionbtn` precedes the state class in the owner key.
    let mut cls = vec!["cbtn", "actionbtn"];
    if on { cls.push("on"); }
    if !extra.is_empty() { cls.push(extra); }
    classed_at(p, parent, idx, label, &cls, on, false, tag, r, 16.0, false);
    if let Some(key) = run_key(parent, idx, &cls) {
        let m = p.rp.measure_cached(label, "Libre Franklin", 400, 16.0, 0.0);
        let b_gh = gh(p, "Hxg", "Libre Franklin", 400, 16.0, 0.0);
        p.run([r[0] + 13.0, r[1] + 12.0, m.width as f64 + 1.0, b_gh],
            label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "400", 0.0)),
            &format!("{key}>span.bt[0]~t0"));
    }
}

/// The owner key of a button segment (`classed` builds the identical string).
pub(crate) fn run_key(parent: &str, idx: usize, cls: &[&str]) -> Option<String> {
    Some(format!("{parent}>{}", seg("button", cls, None, idx)))
}
