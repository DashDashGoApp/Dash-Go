//! FX8d — the day-state class sets whose PAINT depends on the DATE (today / sat / sun).
//!
//! `renderCalendar` builds each cell's class list from the day's own facts
//! (`app/ui/js/calendar-grid-rows.js:70-73`):
//!
//! ```js
//! const cell=el("div","daycell"+ (sameDay(day,today)?" today":"") + (dow===6?" sat":dow===0?" sun":"")
//!                       + (day.getMonth()!==today.getMonth()?" other":""));
//! ```
//!
//! so `daycell.sat.today` / `daycell.sun.today` are ordinary — every Saturday is some year. The S2
//! style table is a CAPTURE taken on ONE pinned day (`pinDay` in `fixtures/visual/styles_*.json`),
//! so it holds only the combinations that day produced: `daycell`, `.other`, `.other.sat`,
//! `.other.sun`, `.sat`, `.sun`, `.today` — never `sat.today` / `sun.today`. A weekend TODAY
//! therefore resolved to no style at all and the cell box was SKIPPED (`keys::style` records a
//! miss), while its day number fell through to an arbitrary `span.d~<hash>` variant.
//!
//! Resolution, same two steps as `scene_build::weather_pills` (exact first, else the captured
//! same-family base + the rules that differ):
//!   1. the exact owner key / class signature / week-row representative — the captured cells stay
//!      byte-identical;
//!   2. else the captured cell of the same DAY STATE (`.sat` / `.sun`) — which already carries the
//!      positional `.daycell:last-child{border-right:none}` outcome — plus the `.daycell.today`
//!      declarations `background`, `box-shadow`, `border-radius` (`calendar.css:75-81`, the ONLY
//!      three the rule adds). `.daycell.sat/.sun` add nothing to the cell box at all: they only
//!      recolour the descendant `.dnum` (`:91-92`), which is why the union is exactly what the
//!      browser computes for the pair.
//!
//! The day number (`.dnum .d`) follows the same split: `.daycell.today .dnum .d` (`:87-90`) sets
//! ink `#0a0a0d` on a `var(--today)` pill with radius 5 / padding `0 7px`, at specificity (0,3,0)
//! — it beats the `.daycell.sat/.sun .dnum` ink (`:91-92`), which is inherited by `.d` anyway. So
//! the captured pill entry IS the cascade result for `sat.today`/`sun.today`.
//!
//! The agenda row is the mirror image: `.agday.{sat,sun,today}` declare NOTHING on the block
//! (`sidebar-weather-messages.css:17` `padding`/`border-bottom` are the whole block box) — `:19-20`
//! only recolour `.lbl`. So a weekend TODAY agenda block is the captured `.agday` box; its label
//! keeps the WEEKEND ink, because `.agday.today .lbl` (`:19`) and `.agday.sat .lbl` (`:20`) have
//! equal specificity and `:20` comes later.
use crate::visual::styles::{PaintStyle, StyleTable};

/// Report `owner` once, the way `keys::style` does for a genuine miss.
fn miss(missing: &mut Vec<String>, owner: &str) {
    if !missing.iter().any(|m| m == owner) {
        missing.push(owner.to_string());
    }
}

/// The weekend token a cell carries (`calendar-grid-rows.js:72`; `cal_plan.rs` appends the same).
fn weekend(classes: &[&str]) -> Option<&'static str> {
    if classes.contains(&"sat") {
        Some("sat")
    } else if classes.contains(&"sun") {
        Some("sun")
    } else {
        None
    }
}

/// `owner` with `.{token}` removed from the `seg` segment — `div.daycell.sat.today[6]` becomes
/// `div.daycell.sat[6]` — every other segment and the sibling index kept verbatim. That is the
/// FAMILY key the captured table does hold; `None` when the segment/token is absent.
fn without(owner: &str, seg: &str, token: &str) -> Option<String> {
    let i = owner.rfind(seg)?;
    let end = owner[i..].find('>').map_or(owner.len(), |k| i + k);
    let pat = format!(".{token}");
    let s = &owner[i..end];
    if !s.contains(&pat) {
        return None;
    }
    Some(format!("{}{}{}", &owner[..i], s.replace(&pat, ""), &owner[end..]))
}

/// The captured entry of an exact class set (signature lookup; `~hash` variants in stable order).
fn sig<'a>(t: &'a StyleTable, tag: &str, classes: &[&str]) -> Option<&'a PaintStyle> {
    let mut scratch: Vec<String> = Vec::new();
    super::keys::style(t, "", tag, classes, &mut scratch)
}

/// The EXACT capture for `owner`: its own key, else the week-row representative (which is itself an
/// exact table hit). Unlike `style_rep` the class-signature fallback is NOT tried here — its pick
/// is arbitrary among `~hash` variants, and the day-state derivation below is the honest answer
/// for a today cell.
fn exact<'a>(t: &'a StyleTable, owner: &str) -> Option<&'a PaintStyle> {
    if let Ok(s) = t.for_owner(owner) {
        return Some(s);
    }
    if owner.contains("div.weekrow")
        && let Some(k) = super::rowkeys::representative(t, owner)
            && let Ok(s) = t.for_owner(&k) {
                return Some(s);
            }
    None
}

/// The captured `.daycell.today … span.d[0]` pill: the ONE `.d` whose computed background is not
/// transparent (`calendar.css:87-90` gives it `var(--today)`). Every other `.d` inherits a
/// transparent background, so matching on the owner path is a lookup, not a guess. Deterministic
/// (sorted keys); a capture with several would be ambiguous (`tests/style_signature_gaps.rs` pins
/// the count).
fn pill<'a>(t: &'a StyleTable) -> Option<&'a PaintStyle> {
    let mut keys: Vec<&String> = t
        .elements
        .keys()
        .filter(|k| k.contains("div.daycell.today") && k.ends_with(">span.d[0]"))
        .collect();
    keys.sort();
    keys.first().map(|k| &t.elements[*k])
}

/// The paint style of one `div.daycell`: exact/representative first, else `today` x `sat|sun`.
pub(crate) fn cell_style(t: &StyleTable, owner: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    if let Some(s) = exact(t, owner) {
        return Some(s.clone());
    }
    // Only `today` x `sat|sun` is absent from the capture, and only `today` adds box declarations.
    if !classes.contains(&"today") || weekend(classes).is_none() {
        return super::keys::style(t, owner, "div", classes, missing).cloned();
    }
    let base_cls: Vec<&str> = classes.iter().copied().filter(|c| *c != "today").collect();
    let (Some(base), Some(wash)) = (sig(t, "div", &base_cls), sig(t, "div", &["daycell", "today"])) else {
        miss(missing, owner);
        return None;
    };
    let mut s = base.clone();
    s.background_color = wash.background_color.clone();
    s.box_shadow = wash.box_shadow.clone();
    s.border_radius = wash.border_radius;
    s.classes = classes.iter().map(|c| (*c).to_string()).collect();
    s.sig = String::new();
    Some(s)
}

/// The paint style of one `span.d` (the day number) inside a cell with `cell_classes`.
pub(crate) fn daynum_style(t: &StyleTable, owner: &str, cell_classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    if let Some(s) = exact(t, owner) {
        return Some(s.clone());
    }
    if !cell_classes.contains(&"today") {
        // Not a day-state question: the old class-signature fallback runs unchanged.
        let mut scratch: Vec<String> = Vec::new();
        return super::keys::style(t, owner, "span", &["d"], &mut scratch).cloned();
    }
    // The same-family cell's `.d` (its `.sat`/`.sun` ink) is the honest base; the pill is the
    // `.daycell.today .dnum .d` delta and, per the cascade, replaces ink + background wholesale.
    let mut scratch: Vec<String> = Vec::new();
    let alt = without(owner, "div.daycell", "today");
    let base = alt.and_then(|a| super::rowkeys::style_rep(t, &a, "span", &["d"], &mut scratch).cloned());
    let Some(mut s) = pill(t).cloned().or(base) else {
        miss(missing, owner);
        return None;
    };
    s.classes = vec!["d".to_string()];
    s.sig = String::new();
    Some(s)
}

/// The paint style of one `div.agday` block (`agday <state tokens>`).
pub(crate) fn agday_style(t: &StyleTable, owner: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    if let Some(s) = exact(t, owner) {
        return Some(s.clone());
    }
    if !classes.contains(&"today") {
        return super::keys::style(t, owner, "div", classes, missing).cloned();
    }
    let base_cls: Vec<&str> = classes.iter().copied().filter(|c| *c != "today").collect();
    let Some(base) = sig(t, "div", &base_cls) else {
        miss(missing, owner);
        return None;
    };
    let mut s = base.clone();
    s.classes = classes.iter().map(|c| (*c).to_string()).collect();
    s.sig = String::new();
    Some(s)
}

/// The paint style of one `div.lbl` inside a block whose classes are `block_classes`.
pub(crate) fn ag_lbl_style(t: &StyleTable, owner: &str, block_classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    if let Ok(s) = t.for_owner(owner) {
        return Some(s.clone());
    }
    // A weekend TODAY block is not captured, so neither is its label — and the `div.lbl`
    // SIGNATURE is four `~hash` variants (dim / sat / sun / today), so a signature lookup would
    // pick arbitrarily. The captured `.agday.sat|.sun` block carries the very ink the cascade
    // gives the pair (`.agday.sat .lbl` at `:20` is later than `.agday.today .lbl` at `:19`).
    let state = block_classes.iter().copied().find(|c| *c == "sat" || *c == "sun");
    if let Some(state) = state.filter(|_| block_classes.contains(&"today")) {
        let pat = format!(">div.agday.{state}[");
        let mut keys: Vec<&String> = t.elements.keys().filter(|k| k.contains(&pat) && k.ends_with(">div.lbl[0]")).collect();
        keys.sort();
        if let Some(s) = keys.first().map(|k| &t.elements[*k]) {
            return Some(s.clone());
        }
    }
    super::keys::style(t, owner, "div", &["lbl"], missing).cloned()
}

#[cfg(test)]
mod tests {
    use super::without;

    #[test]
    fn family_key_drops_only_the_token() {
        let k = "r>div.weekrow#currentweek[2]>div.daycell.sat.today[6]>div.dnum[0]>span.dwrap[0]>span.d[0]";
        assert_eq!(
            without(k, "div.daycell", "today").unwrap(),
            "r>div.weekrow#currentweek[2]>div.daycell.sat[6]>div.dnum[0]>span.dwrap[0]>span.d[0]"
        );
        assert_eq!(without("r>div.agday.sun.today[0]>div.lbl[0]", "div.agday", "today").unwrap(), "r>div.agday.sun[0]>div.lbl[0]");
        assert!(without("r>div.daycell.sat[0]", "div.daycell", "today").is_none());
    }
}
