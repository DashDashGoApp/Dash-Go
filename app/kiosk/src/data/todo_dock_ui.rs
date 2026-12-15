//! T5-dock — the dashboard Lists dock's INTERACTION state, split out of `data::load` because it
//! is UI state (the live loop owns it), not a fetched document.
//!
//! 1.5.26 keeps it in `DASH_LIST_DOCK` (`lists-dock.js:4-20`): `expanded` (a tap on the ticker or
//! on the `View items`/`Collapse` toggle) and `slot` (the list the body shows, chosen by the tab
//! row). The summary itself stays the property of the SSE-fed document (`TodoDock`); this struct is
//! the overlay the scene builder reads. The enriched document (see [`annotate`]) is what
//! `scene_build::listsdock` consumes, so a state change moves the section fingerprint and the
//! frame loop takes its full-rebuild path — the grid row really re-lays out (calendar and sidebar
//! shrink by `--listsdock-expanded-h`), exactly as `#app.lists-dock-expanded` does in the CSS.
//!
//! Pure rules only (no clocks, no HTTP): [`annotate`] mirrors `dashboardListsDockRender`'s inputs,
//! [`active_slot`] mirrors `dashboardListsDockReconcileActiveSlot` + `dashboardListsDockSetSlot`
//! (`lists-dock.js:112-124, 230-238`).
use serde_json::{Value, json};

/// `DASH_LIST_DOCK.expanded` + `.slot` — the two pieces of interaction state the painter needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DockUi {
    /// `#app.lists-dock-expanded` (`lists-dock.css:14-15`): the row grows to
    /// `--listsdock-expanded-h` and `#listsdock-body` paints.
    pub expanded: bool,
    /// The selected tab's slot key (`todo`/`grocery`/…). Empty = not chosen yet, which
    /// `dashboardListsDockReconcileActiveSlot` resolves from the summary.
    pub slot: String,
}

impl DockUi {
    /// `dashboardListsDockSetExpanded`: a no-op flag written from the ticker/toggle tap.
    pub fn set_expanded(&mut self, expanded: bool) { self.expanded = expanded; }

    /// `dashboardListsDockSetSlot` (`lists-dock.js:230-238`): only an EXISTING slot switches, and
    /// a switch clears the pending task error (the native port has none) — the caller repaints.
    pub fn set_slot(&mut self, summary: &Value, slot: &str) -> bool {
        if self.slot == slot {
            return false;
        }
        if !summary_slots(summary).iter().any(|s| s.get("slot").and_then(Value::as_str) == Some(slot)) {
            return false;
        }
        self.slot = slot.to_string();
        true
    }

    /// The summary with the interaction overlay folded in (`annotate`), keeping the DOCUMENT
    /// untouched so an SSE refetch never fights the UI state.
    pub fn apply(&self, summary: &Value) -> Value { annotate(summary, self) }
}

/// `dashboardListsDockSummarySlots` (`lists-dock.js:37-40`): `summary.slots` filtered to items
/// carrying a truthy `slot` and `listId`.
pub fn summary_slots(summary: &Value) -> Vec<Value> {
    summary
        .get("slots")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|s| truthy(s.get("slot")) && truthy(s.get("listId")))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}

/// `Number(x)` of an optional JSON value (`NaN` for garbage, like every other ported `js_num`).
fn num(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        Some(Value::Bool(b)) => if *b { 1.0 } else { 0.0 },
        Some(Value::Null) | None => 0.0,
        Some(_) => f64::NAN,
    }
}

/// `dashboardListsDockReconcileActiveSlot` (`lists-dock.js:112-124`), evaluated against the
/// CURRENT selection: keep the chosen slot while it still exists AND (it has open items OR no
/// slot has any); otherwise fall to the first slot with `openCount > 0`, else the first slot.
/// Returns `(slot, listId)` — empty strings when there is no slot at all.
pub fn active_slot(summary: &Value, want: &str) -> (String, String) {
    let slots = summary_slots(summary);
    if slots.is_empty() {
        return (String::new(), String::new());
    }
    let any_open = slots.iter().any(|s| num(s.get("openCount")) > 0.0);
    let chosen = slots
        .iter()
        .find(|s| s.get("slot").and_then(Value::as_str) == Some(want))
        .filter(|s| num(s.get("openCount")) > 0.0 || !any_open)
        .or_else(|| slots.iter().find(|s| num(s.get("openCount")) > 0.0))
        .or_else(|| slots.first());
    match chosen {
        Some(s) => (
            s.get("slot").and_then(Value::as_str).unwrap_or("").to_string(),
            s.get("listId").and_then(Value::as_str).unwrap_or("").to_string(),
        ),
        None => (String::new(), String::new()),
    }
}

/// Fold `DockUi` into a *clone* of the summary document as the painter's private keys
/// (`expanded`, `activeSlot`). Both are ignored by [`super::super::layout::lists_ticker`], so the
/// ticker/count text cannot change; the section fingerprint hashes the whole document, which is
/// exactly the invalidation the grid-row change needs.
pub fn annotate(summary: &Value, ui: &DockUi) -> Value {
    let (slot, list_id) = active_slot(summary, &ui.slot);
    let mut out = summary.clone();
    if let Some(o) = out.as_object_mut() {
        o.insert("expanded".into(), json!(ui.expanded));
        o.insert("activeSlot".into(), json!(slot));
        o.insert("activeListId".into(), json!(list_id));
    }
    out
}
