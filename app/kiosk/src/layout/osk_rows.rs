//! `osk_rows` — the on-screen-keyboard row-content decision (app/ui/js/shared-osk.js
//! :107-178 `oskRowsForMode`/`refreshOSKKeys`, :186-203 `showOSKFor` state entry,
//! :61-66 `oskSubmitLabel`) replayed as pure content: which rows, key labels, key classes
//! (wide/space/osksubmit/on) and hint string a given (mode, layer, shift, caps, submit
//! label) state renders. Key *actions* are content-determined: a key is hide/submit/backspace
//! iff its label is (main-grid ⌫/hide/submit) or it sits in the actions row — the click
//! handlers carry no further decision (K0 audit §2; taps replayed there).
//! Gate: tests/layout_osk_rows.rs against fixtures/layout/osk_rows.json (729 cases; the
//! recorder cross-checked the text/date layouts against the K0 matrix corpus).

use serde_json::{json, Value};

pub const LETTER_ROWS: [&[&str]; 4] = [
    &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
    &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
    &["a", "s", "d", "f", "g", "h", "j", "k", "l", "'"],
    &["z", "x", "c", "v", "b", "n", "m", ",", ".", ":"],
];
pub const SYMBOL_ROWS: [&[&str]; 3] = [
    &["!", "@", "#", "$", "%", "&", "*", "(", ")", "/"],
    &["-", "_", "=", "+", "\\", "?", ";", ":", "'", "\""],
    &[",", ".", "<", ">", "[", "]", "{", "}", "|", "`"],
];
const NUM_A: [&str; 3] = ["1", "2", "3"];
const NUM_B: [&str; 3] = ["4", "5", "6"];
const NUM_C: [&str; 3] = ["7", "8", "9"];
const NUM_D: [&str; 4] = ["⌫", "0", "hide", "submit"];
const NUM_ROWS: &[&[&str]] = &[&NUM_A, &NUM_B, &NUM_C, &NUM_D];

/// `_oskMode()` (:8): the dataset value, "" / absent falls back to "text".
pub fn osk_mode(raw_mode: &str) -> &str {
    if raw_mode.is_empty() { "text" } else { raw_mode }
}

/// The numeric-pad modes (`oskRowsForMode`, :120). 1.5.26 lists `date|mmdd|time|numbers`, so the
/// real-world `"number"` (five call sites) rendered the full TEXT keyboard and an unrecognised
/// mode silently did the same. Q38/Q43 (owner D51, DELIBERATE DELTA) close both: `"number"` and
/// `"numbers"` are the same pad, and an unknown mode is still the text keyboard but is reported
/// once (see `kiosk::textfield::Mode::from_dataset`, the native entry point).
pub fn is_numeric_mode(mode: &str) -> bool {
    matches!(mode, "date" | "mmdd" | "time" | "numbers" | "number")
}

/// `showOSKFor` (:190-199) state entry: numeric modes force the numbers layer with shift/
/// caps off; everything else starts letters + one-shot shift, caps off.
pub fn show_osk_for_state(mode: &str) -> (&'static str, bool, bool) {
    if is_numeric_mode(mode) { ("numbers", false, false) } else { ("letters", true, false) }
}

/// Q38 (owner D51): one log line per PROCESS for an `oskMode` nobody recognises. The kiosk rebuilds
/// a keyboard on every keystroke, so an unconditional warning would flood the log; the flag also
/// lets a gate assert the report happened exactly once.
static UNKNOWN_MODE_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Report an unknown `oskMode` (once per process). `kiosk::textfield::Mode::from_dataset` — the
/// native entry point — calls this before falling back to the text keyboard.
pub fn warn_unknown_mode(raw: &str) {
    if !UNKNOWN_MODE_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        eprintln!("osk: unknown oskMode {raw:?} — showing the text keyboard (known: text, date, mmdd, time, number, numbers)");
    }
}

/// Has the unknown-mode report been emitted in this process? (Q38's gate.)
pub fn unknown_mode_warned() -> bool {
    UNKNOWN_MODE_WARNED.load(std::sync::atomic::Ordering::Relaxed)
}

/// JS `/^[a-z]$/.test(ch)` (single ASCII lowercase) — the upper-casing predicate (:137,:145).
fn lower_letter(ch: &str) -> bool {
    ch.len() == 1 && ch.as_bytes()[0].is_ascii_lowercase()
}

fn display(ch: &str, layer: &str, shift: bool, caps: bool, submit_label: &str) -> String {
    if ch == "submit" {
        return submit_label.to_string();
    }
    if layer == "letters" && lower_letter(ch) && (shift || caps) {
        return ch.to_uppercase();
    }
    ch.to_string()
}

fn key(label: String, cls: &str) -> Vec<Value> {
    let c = if cls.is_empty() { "oskkey".to_string() } else { format!("oskkey {cls}") };
    vec![json!(label), json!(c)]
}

/// D25-F1: the row tree of a LIVE keyboard, which differs from [`osk_tree`] in exactly one way —
/// a multi-line TEXT field (the maintenance note, the routine steps) gets a dedicated `↵` key in
/// its actions row, because 1.5.26 had no way to enter a newline at all (K0 §7 Q7). The frozen
/// `osk_tree` and its 729 recorded cases are untouched: this is the native keyboard's fixed
/// behaviour, not a re-recording of the web one. Numeric pads never take the key (a newline in a
/// digit formatter is meaningless).
pub fn osk_tree_live(mode_raw: &str, layer: &str, shift: bool, caps: bool, submit_raw: &str, multiline: bool) -> Value {
    let mut tree = osk_tree(mode_raw, layer, shift, caps, submit_raw);
    if !multiline || is_numeric_mode(osk_mode(mode_raw)) {
        return tree;
    }
    let Some(rows) = tree.get_mut("rows").and_then(Value::as_array_mut) else { return tree };
    let Some(actions) = rows.last_mut().and_then(|r| r.get_mut("k")).and_then(Value::as_array_mut) else { return tree };
    // `refreshOSKKeys` appends the submit key last (:175); the newline key sits just before it, so
    // the submit key keeps the right-hand edge a thumb expects.
    if let Some(last) = actions.len().checked_sub(1) {
        actions.insert(last, Value::from(key("\u{21b5}".into(), "wide")));
    }
    tree
}

/// `oskSubmitLabel` (:66): truthy dataset label, else "Enter" (oskSetSubmit already applied
/// its String(label||"Enter").trim()||"Enter" rule — the recorder passes labels through it).
pub fn osk_submit_label(raw: &str) -> &str {
    if raw.is_empty() { "Enter" } else { raw }
}

/// `refreshOSKKeys` (:128-178): the serialized keyboard tree for one state.
pub fn osk_tree(mode_raw: &str, layer: &str, shift: bool, caps: bool, submit_label_raw: &str) -> Value {
    let mode = osk_mode(mode_raw);
    let submit = osk_submit_label(submit_label_raw);
    let numeric = is_numeric_mode(mode);
    let rows_it: &[&[&str]] = if numeric {
        NUM_ROWS
    } else if layer == "symbols" {
        &SYMBOL_ROWS
    } else {
        &LETTER_ROWS
    };
    let mut rows: Vec<Value> = Vec::new();
    for r in rows_it {
        // QUIRK (C8a, recorded): 1.5.26's numrow-class condition is date|mmdd|time only, so mode
        // "numbers" rendered the same pad WITHOUT the `.osknumrow` max-width:420px centring
        // (`theme-weather.css:57`). Q43 (owner D51, DELIBERATE DELTA): every numeric pad is the
        // centred 420 px one.
        let cls = if numeric { "oskrow osknumrow" } else { "oskrow" };
        let keys: Vec<Vec<Value>> = r
            .iter()
            .map(|ch| {
                let control = matches!(*ch, "⌫" | "hide" | "submit");
                let kcls = if control { if *ch == "submit" { "wide osksubmit" } else { "wide" } } else { "" };
                key(display(ch, layer, shift, caps, submit), kcls)
            })
            .collect();
        rows.push(json!({ "c": cls, "k": keys }));
    }
    let hint = if numeric {
        Some(match mode {
            "time" => "Numbers only — colon is inserted automatically.",
            // Q38: the two numeric spellings share one pad, so they share its hint.
            "date" | "mmdd" => "Numbers only — dashes are inserted automatically.",
            _ => "Numbers only.",
        })
    } else {
        // actions row (:160-177); classList.add("on") appends the token after "wide"
        let keys = vec![
            key((if layer == "symbols" { "ABC" } else { "?123" }).into(), "wide"),
            key((if caps { "CAPS" } else { "SHIFT" }).into(), if shift || caps { "wide on" } else { "wide" }),
            key("space".into(), "space"),
            key("⌫".into(), "wide"),
            key("hide".into(), "wide"),
            key(submit.into(), "wide osksubmit"),
        ];
        rows.push(json!({ "c": "oskrow osk-actions", "k": keys }));
        None
    };
    json!({ "rows": rows, "hint": hint.map(Value::from).unwrap_or(Value::Null) })
}
