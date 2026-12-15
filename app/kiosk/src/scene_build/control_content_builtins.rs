//! F22i/F22l — Messages section 6, `Default messages` (`renderCtrlBuiltins`,
//! `control-content-osk.js:202-260`).
//!
//! The card is a `ctrlStateCard("info", …)` ("248 built-in · N hidden…"), the two-action
//! `div.ctrlrow.compact.msgactiongrid` (`Restore all` / `Hide all`), then
//! `details.builtinlistdrawer` with its self-renaming `<summary>` and the `.builtinlist` rows — one
//! `div.comprow.builtinrow` per `defaultBuiltins()` entry (text, the `.cm` meta line, an
//! `Added`/`Removed` toggle).
//!
//! The 248 entries are the generated catalog (`data/default_builtins.rs`,
//! `tools/gen_default_builtins.mjs`), so the card no longer has to fall back to its empty state.
//!
//! 1.5.26 QUIRK kept: a CLOSED `<details>` still has its content in WebKit's display list — the 248
//! `.builtinrow`s are laid out at y > the card's bottom (clipped but captured) and do NOT extend the
//! card (measured: card 840+287 = 1127 = drawer bottom 1098 + 29).
use serde_json::Value;

use super::control::Painter;
use super::control_content::{loading, row_add, ContentModel};
use super::control_content_ui as ui;
use super::keys::seg;

fn style_drawer(tok: &super::control_shell_tokens::ShellTokens) -> crate::visual::styles::PaintStyle {
    super::control::style("rgba(255, 255, 255, 0.025)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 14.0, "700", 0.0))
}

fn style_text(tok: &super::control_shell_tokens::ShellTokens, col: &str) -> crate::visual::styles::PaintStyle {
    super::control::style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", col, super::control::font("Libre Franklin", 13.0, "400", 0.0))
}

pub(crate) fn card(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    if !m.has(5) {
        return loading(p, m, 5, hk, "Default messages", bx, bw, top);
    }
    let mut y = top;
    let built = m.builtins;
    let hidden = if m.cleared { built.len() } else { built.iter().filter(|d| is_removed(m, d)).count() };
    let card = format!("{} built-in · {} hidden. Built-ins are set-and-forget; open the list only when you need to hide or restore individual defaults.", built.len(), hidden);
    // The state card is followed immediately by the action grid (measured on `controlbuiltins`:
    // card 938+56 = 994 = the grid's top).
    y += ui::state_card(p, hk, 0, "info", "Default messages", &card, bx, bw, y) - y;
    let act = [(String::from("msg:restore-all|Restore all"), true, false), (String::from("msg:hide-all|Hide all"), false, true)];
    y += ui::action_grid(p, hk, 1, false, &act, bx, bw, y) - y + 8.0;
    // `details.builtinlistdrawer` (`:231-238`): a summary that renames itself + the list.
    let dk = format!("{hk}>{}", seg("details", &["builtinlistdrawer"], None, 0));
    let label = if m.drawer { "Hide default message list" } else { "Show default message list" };
    // FX67-2: an OPEN drawer grows to hold the whole list. 1.5.26 has no inner scroller —
    // `#ctrlbuiltins .builtinlist{max-height:none;overflow:visible}` (`message-forms.css:147`) and
    // `.builtinlist-scroll{margin:0 10px 10px}` (`panel-polish.css:39-43`) — so the drawer (and the
    // card, and the page's scrollHeight) take every row. Measured on the `controlbuiltinsopen`
    // capture: 248 rows of 66 px on a 74 px pitch take the drawer from 48 px to 18 420 px, i.e.
    // `last row bottom + 8 (list padding) + 1 (list border) + 10 (list margin-bottom) + 1` — the
    // frame's own box is +20 over the last row's bottom.
    let lk = format!("{dk}>{}", seg("div", &["builtinlist", "builtinlist-scroll"], None, 0));
    let lw = bw - 38.0;
    // The rows begin 8 px below the drawer's 48 px summary row.
    let yc = y + 48.0;
    let last = if !m.drawer || built.is_empty() { yc + 8.0 } else {
        let mut ly = yc + 8.0;
        for d in built.iter() {
            let removed = m.cleared || is_removed(m, d);
            let cls = if removed { "builtinrow removed" } else { "builtinrow" };
            ly += ui::row_h(p, cls, text_of(d), &meta(d), 1, lw) + 8.0;
        }
        ly - 8.0
    };
    let dh = if m.drawer { (last + 20.0) - y } else { 48.0 };
    p.boxy([bx, y, bw, dh], &style_drawer(&tok), &dk);
    let sk = format!("{dk}>summary[0]");
    // `#ctrlbuiltins .builtinlistdrawer > summary` (`panel-polish.css:31-38`): 10 px padding,
    // inherited 18 px text at 850, centred in the 48 px row → the ink's top is 13.5 px down.
    let mut st = style_text(&tok, tok.fg.as_str());
    st.font = super::control::font("Libre Franklin", 18.0, "850", 0.0);
    let sg = 28.0;
    // `padding:10px 12px` + the 1 px border → the ink starts at +13 (`panel-polish.css:35`).
    p.run([bx + 13.0, y + 10.0, bw - 26.0, sg], label, &st, &format!("{sk}~t0"));
    p.hit([bx, y, bw, 48.0], "msg:drawer");
    y += 48.0;
    // FX108: a CLOSED drawer lays NO rows — the capture's 248 `.builtinrow`s are layout-only
    // (the 1.5.26 quirk documented at the top of this file); FX26d's rule applies: what cannot
    // show contributes nothing. The OPEN case is FX67-2's: the drawer grows to hold every row.
    if m.drawer {
        if built.is_empty() {
            y = row_add(y, ui::state_card(p, &dk, 0, "empty", "No built-in defaults found", "The dashboard default-message list did not load.", bx, bw, y) - y);
            return y - top;
        }
        let mut ly = y + 8.0;
        for (i, d) in built.iter().enumerate() {
            let text = text_of(d);
            let removed = m.cleared || is_removed(m, d);
            let (tag, lbl) = (format!("msg:toggle:{i}"), if removed { "Removed" } else { "Added" });
            let cls = if removed { "builtinrow removed" } else { "builtinrow" };
            // `#ctrlbuiltins .builtinlist-scroll{margin:0 10px 10px}` (`panel-polish.css:39-43`): the list
            // is inset 10 px each side of the card body, then the row's own 9 px padding.
            ly = ui::row(p, &lk, i, cls, "", text, &meta(d), Some((&tag, lbl)), None, (if removed { "removedtoggle" } else { "addedtoggle" }, !removed), bx + 19.0, bw - 38.0, ly) + 8.0;
        }
    }
    // The card's body bottom: a CLOSED drawer is its 48 px summary (the FX67 pixel rule — the closed
    // drawer and the first screenful stay byte-identical); an OPEN one is the whole list, so the
    // page's scroll extent reaches the last row.
    if m.drawer { (last + 20.0) - top } else { yc - top }
}

/// `d.text||""` (`control-content-osk.js:239`).
fn text_of(d: &Value) -> &str {
    d.get("text").and_then(Value::as_str).unwrap_or("")
}

/// `defaultIsRemoved(d, removed)` — the key is `normMsgText(d.text)` (`control-content-osk.js:107`).
fn is_removed(m: &ContentModel, d: &Value) -> bool {
    let key = d.get("text").and_then(Value::as_str).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    m.removed.contains(&key)
}

/// The row's `.cm` line (`control-content-osk.js:240-242`): `on <date>` · `when.join("/")` · the
/// holiday tone's label · `holidayLayers.join("/")` · the weight label (1 is omitted).
fn meta(d: &Value) -> String {
    let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let holiday = if d.get("holiday").and_then(Value::as_bool).unwrap_or(false) {
        match s("holidayTone").as_str() {
            "direct" => "holiday greeting",
            "solemn" => "holiday observance",
            _ => "holiday message",
        }
    } else {
        ""
    };
    let layers = d.get("holidayLayers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("/")).unwrap_or_default();
    let when = d.get("when").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("/")).unwrap_or_default();
    let weight = d.get("weight").and_then(Value::as_i64).unwrap_or(1);
    let wl = if weight != 1 { crate::kiosk::apps::control_content_form::weight_label(weight) } else { String::new() };
    let date = if s("date").is_empty() { String::new() } else { format!("on {}", s("date")) };
    [date, when, holiday.to_string(), layers, wl].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}
