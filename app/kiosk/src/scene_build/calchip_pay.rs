//! `.ev.pay` / `.spanbar.pay` — the calendar chip 1.5.26 paints for a "payday" event
//! (`calendar.css:105,132` at v1.5.26):
//!
//! ```css
//! .ev.pay{background:rgba(154,143,176,0.16);border-left-color:var(--pay);color:#d7c9eb}
//! .spanbar.pay{background:rgba(154,143,176,0.2);border-left-color:var(--pay);color:#d7c9eb}
//! html[data-theme="paper"] .ev.pay, … softmorning, daylight …{background:rgba(147,102,20,0.165);
//!   color:#4d3510;border-left-color:var(--pay)}
//! ```
//!
//! The class is chosen by TITLE (`CONFIG.payMatch = /pay\s?day/i`, `calendar-grid-rows.js:46`), so a
//! managed-schedule payday is an ordinary `.ev.pay` chip. Its `border-left-color` is DEAD in
//! practice: the chip sets `style.borderLeftColor = ev.cal.color || "var(--accent)"` inline
//! (`:108`) and the inline declaration wins — that is the owner's "the payday event is missing its
//! color": the calendar colour never reached the payload row, AND the committed S2 table has no
//! `div.ev.pay` row, so the class-signature fallback missed and no chip box was painted at all.
//!
//! Like `calbirthday`, the variant is the base `.ev`/`.spanbar` row plus the class's declarations.
use crate::visual::styles::{PaintStyle, StyleTable};

fn lite(theme: &str) -> bool {
    // F25-6: the one shared predicate (never a second copy of the three-slug list).
    crate::visual::theme_ink::light_theme(theme)
}

fn is_pay(classes: &[&str]) -> bool {
    classes.contains(&"pay")
}

/// `Some` style for a `.pay` chip/spanbar (or a plain one: the other variants' rules are the
/// caller's `calbirthday::chip_style`), built from the base `.ev`/`.spanbar` signature row.
pub fn chip_style(table: &StyleTable, owner: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    if !is_pay(classes) {
        return super::calbirthday::chip_style(table, owner, tag, classes, missing);
    }
    let span = classes.contains(&"spanbar");
    let base: Vec<&str> = classes.iter().copied().filter(|c| *c != "pay").collect();
    let mut scratch: Vec<String> = Vec::new();
    let hit = super::keys::style(table, owner, tag, classes, &mut scratch)
        .or_else(|| super::keys::style(table, "", tag, &base, &mut scratch));
    let Some(s0) = hit else {
        // Even the base chip class is unknown: that IS a missing table row, reported once.
        if !missing.iter().any(|m| m == owner) {
            missing.push(owner.to_string());
        }
        return None;
    };
    let mut s = s0.clone();
    s.background_color = if lite(&table.theme) {
        "rgba(147, 102, 20, 0.165)".into()
    } else if span {
        "rgba(154, 143, 176, 0.2)".into()
    } else {
        "rgba(154, 143, 176, 0.16)".into()
    };
    s.color = if lite(&table.theme) { "#4d3510".into() } else { "#d7c9eb".into() };
    // `border-left-color:var(--pay)` — the chip's inline `ev.cal.color` (the caller's `blc`)
    // overrides it exactly as in the browser.
    if let Some(pay) = table.vars.get("--pay") {
        s.border_color[3] = pay.clone();
    }
    Some(s)
}

/// The chip's child text: `.etitle` carries no colour of its own, so it INHERITS the chip's
/// (`calendar.css:105,132`) — the S2 table's `.etitle` row holds the base chip's inherited value,
/// which a `.pay` chip must replace with the variant's colour.
pub fn title_style(st: Option<PaintStyle>, chip: &Option<PaintStyle>, classes: &[&str]) -> Option<PaintStyle> {
    let mut s = st?;
    if let Some(c) = chip.as_ref().filter(|_| is_pay(classes)) {
        s.color = c.color.clone();
    }
    Some(s)
}
