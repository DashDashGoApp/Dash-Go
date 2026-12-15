//! FX8d — `.ev.holiday` / `.spanbar.holiday`: the calendar chip 1.5.26 paints for a calendar
//! tagged `holiday`, a class the committed capture never carries (its synthetic payload has no
//! holiday-tagged calendar), so the S2 table has no `div.ev.holiday` row.
//!
//! `classify()` (`app/ui/js/calendar-span-helpers.js:10-15`) picks the chip CLASS from the
//! calendar tag and the title, never from the calendar COLOUR:
//!
//! ```js
//! if(ev.cal.tag==="holiday") return "holiday";   // :11  (a tag, so the class IS value-dependent)
//! if(ev.cal.tag==="birthday") return "birthday";
//! if(CONFIG.payMatch.test(ev.title||"")) return "pay";
//! ```
//!
//! The calendar's own colour is NOT a class: `e.style.borderLeftColor=isGroup?rowData.color:
//! ev.cal.color||"var(--accent)"` (`calendar-grid-rows.js:108`) is an INLINE declaration, which
//! beats every class rule — the caller already applies it (`calendar.rs` reads the plan's `blc`).
//! That is why a chip whose calendar colour the capture never saw still paints with its own
//! colour, and why the `border-left-color` in the class rules below is dead in practice.
//!
//! Frozen CSS:
//! * `.ev.holiday{background:rgba(139,180,212,0.13);border-left-color:var(--sat);}` (`:106`)
//! * `.spanbar.holiday{background:rgba(139,180,212,0.18);border-left-color:var(--sat);}` (`:131`)
//! * light readability themes (`:173-175`, `.ev.holiday` ONLY — the span bar has no light rule):
//!   `background:rgba(23,111,143,0.115);`
//!
//! A `.holiday` chip also never carries `.birthday`/`.pay` (`classify` returns one token), so this
//! module only owns the tag class and delegates everything else down the existing chain.
use crate::visual::styles::{PaintStyle, StyleTable};

fn lite(theme: &str) -> bool {
    crate::visual::theme_ink::light_theme(theme)
}

/// `Some` style for a `.holiday` chip/spanbar: the exact row when a capture holds one, else the
/// base `.ev`/`.spanbar` style with the class's own `background` applied.
pub fn chip_style(table: &StyleTable, owner: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    if !classes.contains(&"holiday") {
        return super::calchip_pay::chip_style(table, owner, tag, classes, missing);
    }
    let span = classes.contains(&"spanbar");
    let base: Vec<&str> = classes.iter().copied().filter(|c| *c != "holiday").collect();
    let mut scratch: Vec<String> = Vec::new();
    let hit = super::keys::style(table, owner, tag, classes, &mut scratch)
        .or_else(|| super::keys::style(table, "", tag, &base, &mut scratch));
    let Some(s0) = hit else {
        if !missing.iter().any(|m| m == owner) {
            missing.push(owner.to_string());
        }
        return None;
    };
    let mut s = s0.clone();
    s.classes = classes.iter().map(|c| (*c).to_string()).collect();
    s.sig = String::new();
    s.background_color = if lite(&table.theme) && !span {
        "rgba(23, 111, 143, 0.115)".into()
    } else if span {
        "rgba(139, 180, 212, 0.18)".into()
    } else {
        "rgba(139, 180, 212, 0.13)".into()
    };
    Some(s)
}
