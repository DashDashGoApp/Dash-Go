//! The Messages page's one-row LIST PANEL frame and its height rule — split out of
//! `control_content_ui.rs` for the 400-line guard (a verbatim move; every citation lives there).
use super::control::{font, style, Painter};
use super::keys::seg;

/// A one-row list panel: its 8 px padding + 1 px border, then the rows (8 px apart).
pub(crate) fn list_panel(p: &mut Painter, parent: &str, idx: usize, cls: &str, x: f64, w: f64, y: f64, h: f64) -> String {
    let tok = p.t.clone();
    // `#complist` / `#ctrlcomp` carry an ID; every other list in the three messages stylesheets is
    // a CLASS (`.templist`, `.schedlist`, `.builtinlist`, `.feeditemlist`, `.specialdatelist`).
    let key = if cls == "complist" {
        format!("{parent}>{}", seg("div", &[], Some("complist"), idx))
    } else {
        format!("{parent}>{}", seg("div", &[cls], None, idx))
    };
    p.boxy([x, y, w, h], &style("rgba(0, 0, 0, 0.08)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &key);
    key
}


/// `.templist`/`.schedlist` panel height: 2 borders + 16 padding + `n` 66 px rows, 8 px apart,
/// plus the empty list's 39 px `ctrlstate` row.
pub(crate) fn list_h(n: usize) -> f64 {
    let rows = n.max(1) as f64;
    2.0 + 16.0 + rows * 66.0 + (rows - 1.0) * 8.0 + if n == 0 { 39.0 } else { 0.0 }
}
