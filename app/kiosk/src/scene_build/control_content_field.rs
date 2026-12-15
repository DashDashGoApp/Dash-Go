//! FX67-1 — the Messages page's `msgField` painter (`control-content-osk.js:48-54`), split out of
//! `control_content_ui` for the 400-line guard when the field learned to paint the live keyboard's
//! value, caret and `.oskfocus` outline.
use super::control::{font, style, Painter};
use super::control_content_ui::gh;
use super::control_overview::wrap_text;
use super::keys::seg;

/// One `msgField`: the uppercase label, the input box (its value or placeholder) and an optional
/// detail line. Returns its bottom.
///
/// FX67-1: `osk` is the live keyboard's view when THIS field is the one it is editing
/// (`showOSKFor(input)` adds `.oskfocus`, `shared-osk.js:186-188`): the box takes the accent border
/// plus the 2 px accent outline at 3 px offset (`#ctrl .oskfield.oskfocus`, `consistency.css:69-73`)
/// and paints the live value with its caret instead of `::placeholder`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn field(p: &mut Painter, parent: &str, idx: usize, label: &str, f: &crate::kiosk::textfield::TextField, detail: Option<&str>, tag: &str, osk: Option<&super::control_set::OskField>, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("label", &["msgfield"], None, idx));
    let mut st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 12.0, "750", 0.0));
    st.font.text_transform = "uppercase".into();
    let lk = format!("{key}>{}", seg("div", &["msgfield-label"], None, 0));
    // `.msgfield{display:flex;flex-direction:column;gap:5px}` (`message-forms.css:10-16`): the
    // 12 px label line, 5 px, then the input. The input is 52 px (`#ctrl input`'s Control height;
    // measured on `controltemp`: label 548, input 568 h=52).
    let l_gh = gh(p, "Hxg", "Libre Franklin", 850, 12.0, 0.0);
    p.run([x, y, w, l_gh], label, &st, &format!("{lk}~t0"));
    let iy = y + 20.0;
    let ik = format!("{key}>{}", seg("input", &["oskfield"], None, 0));
    let foc = osk.filter(|o| o.tag == tag);
    // `#ctrl .oskfield{background:var(--panel);border:1px solid var(--line)}` (`consistency.css:50-64`).
    let bc = super::control_set_ui::field_border(&tok, foc.is_some());
    p.boxy([x, iy, w, 52.0], &style(tok.panel.as_str(), "", 1.0, bc, 9.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &ik);
    let (shown, col, caret) = match foc {
        Some(o) => {
            if o.text.is_empty() { (f.placeholder.to_string(), tok.dimmer.as_str(), Some(o.caret)) } else { (o.text.clone(), tok.fg.as_str(), Some(o.caret)) }
        }
        None => {
            let (shown, inked) = f.placeholder_or_value();
            let col = if inked { tok.dimmer.as_str() } else { tok.fg.as_str() };
            (shown.to_string(), col, None)
        }
    };
    if !shown.is_empty() {
        p.run([x + 11.0, iy + 12.0, w - 22.0, 20.0], &shown, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", col, font("Libre Franklin", 17.0, "400", 0.0)), &format!("{ik}~t0"));
    }
    if let Some(n) = caret {
        // `caret-color:var(--fg)` (`consistency.css:61`): a 2 px bar at the caret's shaped advance.
        let prefix: String = shown.chars().take(n).collect();
        let m = p.rp.measure_cached(&prefix, "Libre Franklin", 400, 17.0, 0.0);
        let cx = x + 11.0 + m.caret.last().copied().unwrap_or(0.0) as f64;
        p.boxy([cx, iy + 12.0, 2.0, 20.0], &style(tok.fg.as_str(), "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{ik}~caret"));
        // `outline:2px solid var(--accent);outline-offset:3px` (`consistency.css:72`).
        outline_accent(p, &ik, [x, iy, w, 52.0], bc);
    }
    p.hit([x, iy, w, 52.0], tag);
    let mut bottom = iy + 52.0;
    if let Some(d) = detail {
        let dk = format!("{key}>{}", seg("div", &["msgfield-detail"], None, 2));
        let mut ly = bottom + 5.0;
        let d_gh = gh(p, "Hxg", "Libre Franklin", 400, 12.0, 0.0);
        for line in wrap_text(p, d, "Libre Franklin", 400, 12.0, w) {
            p.run([x, ly, w, d_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &format!("{dk}~t0"));
            ly += 15.0;
        }
        bottom = ly;
    }
    bottom
}

/// The `.oskfocus` outline: four 2 px accent bars 3 px outside the field's border box (a CSS
/// `outline` paints no `::before`, so the bars carry the field's own owner key prefix).
fn outline_accent(p: &mut Painter, ik: &str, r: [f64; 4], col: &str) {
    let st = style(col, "", 0.0, col, 0.0, "", col, font("Libre Franklin", 13.0, "400", 0.0));
    let (x, y, w, h) = (r[0] - 6.0, r[1] - 6.0, r[2] + 12.0, r[3] + 12.0);
    for (i, b) in [[x, y, w, 2.0], [x, y + h - 2.0, w, 2.0], [x, y, 2.0, h], [x + w - 2.0, y, 2.0, h]].into_iter().enumerate() {
        p.boxy(b, &st, &format!("{ik}~outline{i}"));
    }
}
