//! F22n — the Household Schedules rule EDITOR's model: `hscEditRule` / `hscNewPayday` /
//! `hscNewPickup` / `hscAdjustmentEditor` / `hscMonthDays` (`control-household-schedules.js:52-110`).
//!
//! The JS edits a DEEP CLONE of the rule object (`hscClone(source)`, `:86`) and mutates its
//! properties in place as the user taps, so the object it finally posts is the server's own object
//! with only the touched fields changed. [`Draft`] keeps that same `serde_json` object and mutates
//! the SAME keys, so a pickup edit can never drop a field the port does not model.
//!
//! Validation is `hscEditRule`'s Save handler (`:102-105`), in its own order and with its own
//! strings: name, then (payday `every-weeks`) the `YYYY-MM-DD` test, then (payday
//! `monthly-dates`) at least one date.
use serde_json::{Map, Value};

use super::hsc::Schedules;

/// One rule being edited. `pickup` is the editor's `type` argument.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub pickup: bool,
    pub rule: Value,
    /// `hscDate()` at the moment the draft was built (`set_kind`'s `rule.start || hscDate()`).
    pub today: String,
}

/// `hscDate()` (`:5`): the local `YYYY-MM-DD` the caller supplies (the port has no `Date` here).
pub fn new_payday(doc: &Schedules, today: &str) -> Draft {
    let used: Vec<String> = doc.paydays.iter().map(|r| r.id.clone()).collect();
    let mut n = 1usize;
    let mut id = "payday".to_string();
    while used.iter().any(|u| u == &id) {
        n += 1;
        id = format!("payday-{n}");
    }
    let label = if n == 1 { "Payday".to_string() } else { format!("Payday {n}") };
    Draft {
        pickup: false,
        today: today.to_string(),
        rule: serde_json::json!({
            "id": id, "label": label, "enabled": true, "kind": "every-weeks",
            "start": today, "everyWeeks": 2, "days": [], "nth": 0, "weekday": "",
            "adjustment": {"mode": "none", "weekends": true, "holidayLayers": []}
        }),
    }
}

/// `hscNewPickup(id)` (`:54`).
pub fn new_pickup(id: &str) -> Draft {
    let label = if id == "trash" { "Trash pickup" } else { "Recycling pickup" };
    Draft {
        pickup: true,
        today: String::new(),
        rule: serde_json::json!({
            "id": id, "label": label, "enabled": true, "weekday": "monday",
            "everyWeeks": if id == "trash" { 1 } else { 2 }, "start": "",
            "adjustment": {"mode": "none", "days": 1, "weekends": false, "holidayLayers": []}
        }),
    }
}

/// `hscClone(source)` — an existing rule opened by its card's `Edit` (`:86`).
pub fn from_rule(r: &super::hsc::Rule, pickup: bool) -> Draft {
    Draft { pickup, today: String::new(), rule: r.raw.clone() }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

impl Draft {
    pub fn id(&self) -> &str {
        s(&self.rule, "id")
    }

    pub fn label(&self) -> &str {
        s(&self.rule, "label")
    }

    pub fn set_label(&mut self, v: &str) {
        self.put("label", Value::String(v.to_string()));
    }

    pub fn kind(&self) -> &str {
        s(&self.rule, "kind")
    }

    /// `typeBox`'s set (`:91`): switching kind seeds the new branch's defaults.
    pub fn set_kind(&mut self, kind: &str) {
        self.put("kind", Value::String(kind.to_string()));
        match kind {
            "every-weeks" => {
                if self.start().is_empty() {
                    self.put("start", Value::String(self.today.clone()));
                }
                if self.every_weeks() == 0.0 {
                    self.put("everyWeeks", Value::from(2));
                }
            }
            "monthly-dates" => {
                if !self.rule.get("days").is_some_and(Value::is_array) {
                    self.put("days", Value::Array(vec![]));
                }
            }
            "nth-weekday" => {
                if self.nth() == 0 {
                    self.put("nth", Value::from(1));
                }
                if self.weekday().is_empty() {
                    self.put("weekday", Value::String("friday".into()));
                }
            }
            _ => {}
        }
    }

    pub fn start(&self) -> &str {
        s(&self.rule, "start")
    }

    /// `sync()` (`:95`): `rule.start = start.value.trim()`, `everyWeeks = clamp(+v||1, 1, 52)`.
    pub fn set_start(&mut self, v: &str) {
        self.put("start", Value::String(v.trim().to_string()));
    }

    pub fn every_weeks(&self) -> f64 {
        self.rule.get("everyWeeks").and_then(Value::as_f64).unwrap_or(0.0)
    }

    pub fn set_every_weeks(&mut self, v: &str) {
        // `+value` is a NUMBER in the JS, so a whole interval serializes as `2`, never `2.0`.
        let n = clamp_weeks(v);
        let val = if n.fract() == 0.0 { Value::from(n as i64) } else { Value::from(n) };
        self.put("everyWeeks", val);
    }

    pub fn days(&self) -> Vec<i64> {
        self.rule.get("days").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default()
    }

    /// `hscMonthDays`'s toggle (`:66`): `rule.days = [...selected].sort()`.
    pub fn toggle_day(&mut self, day: i64) {
        let mut d = self.days();
        if let Some(i) = d.iter().position(|x| *x == day) {
            d.remove(i);
        } else {
            d.push(day);
        }
        d.sort_unstable();
        self.put("days", Value::Array(d.into_iter().map(Value::from).collect()));
    }

    pub fn nth(&self) -> i64 {
        self.rule.get("nth").and_then(Value::as_i64).unwrap_or(0)
    }

    pub fn set_nth(&mut self, n: i64) {
        self.put("nth", Value::from(n));
    }

    pub fn weekday(&self) -> &str {
        s(&self.rule, "weekday")
    }

    pub fn set_weekday(&mut self, d: &str) {
        self.put("weekday", Value::String(d.to_string()));
    }

    fn adj(&self) -> Value {
        let fallback = serde_json::json!({"mode": "none", "weekends": !self.pickup, "holidayLayers": []});
        self.rule.get("adjustment").cloned().filter(Value::is_object).unwrap_or(fallback)
    }

    fn put_adj(&mut self, k: &str, v: Value) {
        let mut a = self.adj().as_object().cloned().unwrap_or_default();
        a.insert(k.to_string(), v);
        self.put("adjustment", Value::Object(a));
    }

    pub fn adj_mode(&self) -> String {
        self.adj().get("mode").and_then(Value::as_str).unwrap_or("none").to_string()
    }

    /// The mode set (`:84`): a business-day mode FORCES `weekends = true` on a payday.
    pub fn set_adj_mode(&mut self, mode: &str) {
        self.put_adj("mode", Value::String(mode.to_string()));
        if !self.pickup && (mode == "previous-business-day" || mode == "next-business-day") {
            self.put_adj("weekends", Value::Bool(true));
        }
    }

    pub fn adj_weekends(&self) -> bool {
        self.adj().get("weekends").and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn toggle_weekends(&mut self) {
        self.put_adj("weekends", Value::Bool(!self.adj_weekends()));
    }

    pub fn adj_days(&self) -> i64 {
        self.adj().get("days").and_then(Value::as_i64).unwrap_or(1)
    }

    /// `days._oskSubmit` (`:87`): `Math.max(1, Math.min(7, +days.value || 1))`.
    pub fn set_adj_days(&mut self, v: &str) {
        let n: i64 = v.trim().parse().unwrap_or(1);
        self.put_adj("days", Value::from(n.clamp(1, 7)));
    }

    pub fn adj_layers(&self) -> Vec<String> {
        self.adj()
            .get("holidayLayers")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
            .unwrap_or_default()
    }

    /// `hscHolidayLayers`'s toggle (`:71`): append/remove, keeping the selection ORDER.
    pub fn toggle_layer(&mut self, id: &str) {
        let mut l = self.adj_layers();
        if let Some(i) = l.iter().position(|x| x == id) {
            l.remove(i);
        } else {
            l.push(id.to_string());
        }
        self.put_adj("holidayLayers", Value::Array(l.into_iter().map(Value::String).collect()));
    }

    /// `hscEditRule`'s Save guard (`:102-105`), in order, with the JS's own strings.
    pub fn validate(&self) -> Option<&'static str> {
        if self.label().trim().is_empty() {
            return Some("Give this schedule a name.");
        }
        if !self.pickup && self.kind() == "every-weeks" && !is_iso_date(self.start()) {
            return Some("Choose a known payday date.");
        }
        if !self.pickup && self.kind() == "monthly-dates" && self.days().is_empty() {
            return Some("Choose at least one monthly date.");
        }
        None
    }

    /// The `schedules` object `hscSave` posts: the clone with this rule appended or REPLACED by id
    /// (`:106-107`, `rows.findIndex(row=>row.id===rule.id)`).
    pub fn into_schedules(&self, doc: &Schedules) -> Value {
        let mut m = doc.raw.get("schedules").and_then(Value::as_object).cloned().unwrap_or_default();
        let key = if self.pickup { "pickups" } else { "paydays" };
        let mut rows = m.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        match rows.iter().position(|r| s(r, "id") == self.id()) {
            Some(i) => rows[i] = self.rule.clone(),
            None => rows.push(self.rule.clone()),
        }
        m.insert(key.to_string(), Value::Array(rows));
        Value::Object(m)
    }

    /// The label field's Save value (`rule.label = label.value.trim()`, `:102`).
    pub fn with_label(mut self, v: &str) -> Draft {
        self.set_label(v.trim());
        self
    }

    /// `today`, kept for `set_kind`'s `rule.start = rule.start || hscDate()`.
    pub fn with_today(mut self, today: &str) -> Draft {
        self.today = today.to_string();
        self
    }

    fn put(&mut self, k: &str, v: Value) {
        if let Value::Object(o) = &mut self.rule {
            o.insert(k.to_string(), v);
        }
    }
}

/// `Math.max(1, Math.min(52, +value || 1))`.
pub fn clamp_weeks(v: &str) -> f64 {
    let n: f64 = v.trim().parse().unwrap_or(1.0);
    n.clamp(1.0, 52.0)
}

/// `/^\d{4}-\d{2}-\d{2}$/` (`:103`) — digits and dashes only, no calendar check (the JS's own test).
pub fn is_iso_date(v: &str) -> bool {
    let b = v.as_bytes();
    b.len() == 10 && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

/// The `type` a card row's Edit carries (`hsc:edit:<id>:<0|1>`).
pub fn draft_for(doc: &Schedules, id: &str, pickup: bool) -> Option<Draft> {
    let rows = if pickup { &doc.pickups } else { &doc.paydays };
    rows.iter().find(|r| r.id == id).map(|r| from_rule(r, pickup))
}

/// The adjustment-mode options, in the JS's own order (`:83`).
pub fn adj_modes(pickup: bool) -> Vec<(&'static str, &'static str)> {
    if pickup {
        vec![
            ("none", "No adjustment"),
            ("shift-forward", "Shift forward"),
            ("shift-backward", "Shift backward"),
            ("previous-business-day", "Previous business day"),
            ("next-business-day", "Next business day"),
        ]
    } else {
        vec![
            ("none", "No adjustment"),
            ("previous-business-day", "Previous business day"),
            ("next-business-day", "Next business day"),
        ]
    }
}

/// Sunday-first is NOT used here: the JS order is Monday-first for the pickup/day choices.
pub const WEEKDAYS: [(&str, &str); 7] = [
    ("monday", "Monday"),
    ("tuesday", "Tuesday"),
    ("wednesday", "Wednesday"),
    ("thursday", "Thursday"),
    ("friday", "Friday"),
    ("saturday", "Saturday"),
    ("sunday", "Sunday"),
];

/// The pickup day grid's SHORT labels (`dayOptions`, `:98`).
pub const WEEKDAYS_SHORT: [(&str, &str); 7] = [
    ("monday", "Mon"),
    ("tuesday", "Tue"),
    ("wednesday", "Wed"),
    ("thursday", "Thu"),
    ("friday", "Fri"),
    ("saturday", "Sat"),
    ("sunday", "Sun"),
];

/// The `.hsc-month-day-grid` arithmetic: 31 buttons in 7 tracks, `gap:5px`.
pub fn month_day_grid(w: f64) -> (f64, f64) {
    let cw = (w - 6.0 * 5.0) / 7.0;
    (cw, cw + 5.0)
}

/// A three-track `.hsc-choice-grid` (`repeat(3,minmax(0,1fr))`, `gap:7px`).
pub fn choice_grid(w: f64) -> (f64, f64) {
    let cw = (w - 2.0 * 7.0) / 3.0;
    (cw, cw + 7.0)
}

/// `Object` helper for the tests: a fresh rule map with the JS's key order irrelevant to the server.
pub fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    Value::Object(m)
}

#[cfg(test)]
#[path = "hsc_edit_tests.rs"]
mod tests;
