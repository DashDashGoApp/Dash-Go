//! `.ev.birthday` / `.spanbar.birthday` — the calendar chip class 1.5.26 paints for a synthetic
//! birthday event (`calendar.css:107,133`), which the committed capture never carries (its payload
//! has no birthday entry), so the S2 style table has no `div.ev.birthday` row: the base style is
//! the plain `.ev` / `.spanbar` signature plus the two declarations the class adds.
//!
//! Frozen CSS:
//! * `.ev.birthday{background:rgba(217,192,116,0.14);border-left-color:var(--today);}`
//!   (`calendar.css:107`)
//! * `.spanbar.birthday{background:rgba(217,192,116,0.16);border-left-color:var(--today);}`
//!   (`calendar.css:133`)
//! * Light readability themes (`paper`/`softmorning`/`daylight`, `calendar.css:176-181`):
//!   `background:rgba(166,106,18,0.125); color:#493613;`
//!
//! The class's `border-left-color` is DEAD in practice: the chip sets
//! `style.borderLeftColor = ev.cal.color || "var(--accent)"` inline (`calendar-grid-rows.js:62,108`),
//! and an inline declaration beats the class rule — the caller's per-event override runs after
//! this and wins, exactly as in the browser. `--today` here is only the fallback for a chip whose
//! colour resolves to a `var(...)`.

use crate::visual::styles::{PaintStyle, StyleTable};

/// The `.birthday` declarations for a light readability theme (`calendar.css:176-181`).
fn light_theme(theme: &str) -> bool {
    crate::visual::theme_ink::light_theme(theme)
}

/// `Some` style for a `.birthday` chip/spanbar; the exact table row when the capture has one,
/// else the base `.ev`/`.spanbar` style with the class's own overrides applied.
pub fn chip_style(table: &StyleTable, owner: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    let birthday = classes.contains(&"birthday");
    let span = classes.contains(&"spanbar");
    if !birthday {
        return super::keys::style(table, owner, tag, classes, missing).map(|s| s.clone());
    }
    let base_classes: Vec<&str> = classes.iter().copied().filter(|c| *c != "birthday").collect();
    let mut scratch: Vec<String> = Vec::new();
    let hit = super::keys::style(table, owner, tag, classes, &mut scratch)
        .or_else(|| super::keys::style(table, "", tag, &base_classes, &mut scratch));
    let Some(s0) = hit else {
        // Even the base chip class is unknown: that IS a missing table row, reported once.
        if !missing.iter().any(|m| m == owner) {
            missing.push(owner.to_string());
        }
        return None;
    };
    let mut s = s0.clone();
    if light_theme(&table.theme) {
        s.background_color = "rgba(166, 106, 18, 0.125)".into();
        s.color = "#493613".into();
    } else {
        s.background_color = if span { "rgba(217, 192, 116, 0.16)".into() } else { "rgba(217, 192, 116, 0.14)".into() };
    }
    if let Some(today) = table.vars.get("--today") {
        s.border_color[3] = today.clone();
    }
    Some(s)
}
