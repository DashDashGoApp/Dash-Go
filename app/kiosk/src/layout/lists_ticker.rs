//! `lists_ticker` — T3(C8b) port of the Lists-dock ticker decision (app/ui/js/lists-dock.js
//! :264-303: `dashboardListsDockTickerItems` / `dashboardListsDockBuildTicker` /
//! `dashboardListsDockMeasureTicker`, plus :22 `DASH_LIST_DOCK_TICKER_MAX_ITEMS`, :37-40
//! `dashboardListsDockSummarySlots`, :53-57 `dashboardListsDockText`).
//!
//! D31 (owner): Microsoft To Do is Do Not Port. This module is a pure function of the summary
//! *slots* (`DASH_LIST_DOCK.summary.slots`) — the same shape any provider could feed. No
//! To Do fetching/sync lives here. In 1.5.26 the slot shape is produced only by the Microsoft
//! summary fetch (`dashboardListsDockLoadSummary`), which is NOT ported; the native side supplies
//! slots from whatever source it chooses.
//!
//! Replay gate: `fixtures/layout/lists_ticker.json` (recorder `record_lists_ticker.mjs`; the
//! measure inputs are the DOM seams `copy.scrollWidth` / `viewport.clientWidth`, recorded as
//! inputs, never read live). Non-finite seam inputs arrive as the JSON-safe string markers
//! "NaN"/"Infinity" — ToNumber-identical to the real values, so `js_number` maps them exactly.
use super::js_string::js_string as js_to_string;
use super::radar::js_num_string;
use super::tier::js_number;
use serde_json::{Value, json};

pub const DASH_LIST_DOCK_TICKER_MAX_ITEMS: usize = 12; // lists-dock.js:22

pub(crate) fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0), // NaN is true in JS
        Value::String(s) => !s.is_empty(),
        _ => true, // arrays/objects are always truthy
    }
}

/// JS `\s` (WhiteSpace + LineTerminator).
fn is_js_ws(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r' | ' ' | '\u{00A0}' | '\u{1680}'
        | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}

pub(crate) fn js_trim(s: &str) -> String {
    let t = s.trim_start_matches(is_js_ws);
    t.trim_end_matches(is_js_ws).to_string()
}

/// `dashboardListsDockText` (:53-57): `String(value||"").replace(/\s+/g," ").trim()||"Untitled item"`,
/// then a 96-UNIT truncation: >96 UTF-16 code units -> first 95 + "…" (JS length/slice are UTF-16).
pub fn ticker_text(value: &Value) -> String {
    let raw = if js_truthy(value) { js_to_string(value) } else { String::new() };
    let mut out = String::new();
    let mut in_ws = false;
    for c in raw.chars() {
        if is_js_ws(c) {
            in_ws = true;
        } else {
            if in_ws && !out.is_empty() {
                out.push(' ');
            }
            in_ws = false;
            out.push(c);
        }
    }
    // leading whitespace would have set in_ws before any char was pushed: trim_start covers it
    let collapsed = js_trim(&out);
    let out = if collapsed.is_empty() { "Untitled item".to_string() } else { collapsed };
    let units: Vec<u16> = out.encode_utf16().collect();
    if units.len() > 96 {
        String::from_utf16(&units[..95]).unwrap_or_else(|_| out.clone()) + "…"
    } else {
        out
    }
}

/// `dashboardListsDockSummarySlots` (:37-40): the `summary.slots` array filtered to items that
/// are truthy and carry truthy `slot` AND `listId` keys (a non-object item has neither key).
pub fn summary_slots(summary: &Value) -> Vec<Value> {
    let Some(slots) = summary.get("slots").and_then(Value::as_array) else { return Vec::new() };
    slots
        .iter()
        .filter(|item| {
            js_truthy(item)
                && item.get("slot").is_some_and(js_truthy)
                && item.get("listId").is_some_and(js_truthy)
        })
        .cloned()
        .collect()
}

/// `dashboardListsDockTickerItems` (:264-274): per slot, per task in `slot.items` (non-arrays
/// contribute nothing), keep truthy tasks whose `status` is not exactly the string "completed",
/// pushing `{title: text(slot.title), task: text(task.title)}`; the MAX_ITEMS check runs AFTER
/// every inner-loop iteration (even for filtered tasks), so the cut is exactly at 12.
pub fn ticker_items(summary: &Value) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    for slot in summary_slots(summary) {
        let tasks: Vec<Value> = slot.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        for task in tasks {
            if js_truthy(&task) && task.get("status").map(|s| s != &json!("completed")).unwrap_or(true) {
                items.push(json!({
                    "title": ticker_text(slot.get("title").unwrap_or(&Value::Null)),
                    "task": ticker_text(task.get("title").unwrap_or(&Value::Null)),
                }));
            }
            if items.len() >= DASH_LIST_DOCK_TICKER_MAX_ITEMS {
                return items;
            }
        }
    }
    items
}

/// `dashboardListsDockBuildTicker` (:275-295) content: the joined copy text, the aria-label
/// (first 4 items, "; " join, "Open items" fallback), and the fixed DOM chrome the native renderer
/// must mirror (button/listsdock-ticker, viewport, track, TWO aria-hidden copies).
pub fn build_ticker(items: &[Value]) -> Value {
    let text = items
        .iter()
        .map(|i| format!("{} · {}", i["title"].as_str().unwrap_or(""), i["task"].as_str().unwrap_or("")))
        .collect::<Vec<_>>()
        .join("  \u{2022}  ");
    let accessible = items
        .iter()
        .take(4)
        .map(|i| format!("{}: {}", i["title"].as_str().unwrap_or(""), i["task"].as_str().unwrap_or("")))
        .collect::<Vec<_>>()
        .join("; ");
    json!({
        "items": items,
        "text": text,
        "aria": format!("Open Lists items: {}", if accessible.is_empty() { "Open items" } else { &accessible }),
        "cls": "listsdock-ticker",
        "tag": "BUTTON:button",
        "copies": [text.clone(), text],
        "copyCls": ["listsdock-ticker-copy", "listsdock-ticker-copy"],
        "hidden": ["true", "true"],
    })
}

/// items+build in one call (the content replay entry).
pub fn ticker_render(summary: &Value) -> Value {
    build_ticker(&ticker_items(summary))
}

fn js_ceil(x: f64) -> f64 {
    x.ceil()
}
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b } // Math.min
}
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b } // Math.max
}

/// `dashboardListsDockMeasureTicker` (:296-303) as a transition over the recorded DOM seams.
/// `stale_moving`/`stale_seconds` model the ticker element's pre-state (the harness starts the
/// ticker with is-moving + a "41s" stamp, or fresh; the port replays the exact transition):
/// - invisible or a missing node: return BEFORE the class clear — stale stamp kept wholesale;
/// - else remove is-moving; reduced-motion: return with stale seconds kept (property untouched);
/// - needed = ceil(scrollWidth)+48; needed <= clientWidth: off, stale seconds kept;
/// - else seconds = max(28, min(90, ceil(needed/26))) stamped as `${s}s` (NaN -> "NaNs", a
///   recorded quirk: garbage measures still "move").
pub fn measure_ticker(stale_moving: bool, stale_seconds: Option<&str>, visible: &Value, reduced: bool, present: bool, scroll_width: &Value, client_width: &Value) -> Value {
    if !js_truthy(visible) || !present {
        return json!({ "moving": stale_moving, "seconds": stale_seconds.map(Value::from).unwrap_or(Value::Null) });
    }
    // ticker.classList.remove("is-moving") — happens for every reachable path from here
    if reduced {
        return json!({ "moving": false, "seconds": stale_seconds.map(Value::from).unwrap_or(Value::Null) });
    }
    let needed = js_ceil(js_number(scroll_width)) + 48.0;
    let cw = js_number(client_width);
    if needed <= cw {
        // JS `if (needed <= viewport.clientWidth) return;` — NaN comparisons are false, so
        // garbage widths fall through to the moving branch (recorded quirk)
        return json!({ "moving": false, "seconds": stale_seconds.map(Value::from).unwrap_or(Value::Null) });
    }
    let seconds = js_max(28.0, js_min(90.0, js_ceil(needed / 26.0)));
    json!({ "moving": true, "seconds": format!("{}s", js_num_string(seconds)) })
}
