//! F22g — the Household Schedules card's model (`GET /api/household-schedules`) and its writes.
//!
//! `renderCtrlHouseholdSchedules` (`control-household-schedules.js:115-122`) reads one document and
//! paints: the info card, the Paydays section, the Pickup days section and (when the document has
//! overrides) the One-time adjustments section. The labels are the JS helpers:
//! `hscScheduleSummary` (`:15-24`), `hscAdjustmentSummary` (`:25-31`) and `hscRulePreview` (`:8-14`),
//! each ported branch for branch.
//!
//! Writes: the list's own actions re-POST the WHOLE schedules object
//! (`hscSave`, `:32-38`: `api("/api/household-schedules","POST",{schedules:next})`) and a
//! one-time adjustment is cleared with `POST /api/household-schedules/override
//! {ruleId,nominalDate,action:"clear"}` (`hscClearOverride`, `:111-115`).
use serde_json::{Map, Value};

/// One payday or pickup rule.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub kind: String,
    pub start: String,
    pub every_weeks: Option<f64>,
    pub days: Vec<i64>,
    pub nth: Option<i64>,
    pub weekday: String,
    pub adj_mode: String,
    pub adj_weekends: bool,
    pub adj_days: Option<i64>,
    pub adj_layers: Vec<String>,
    /// The raw object, re-sent verbatim when the list writes the whole schedules document.
    pub raw: Value,
}

impl Rule {
    fn from_value(v: &Value) -> Rule {
        let a = v.get("adjustment").cloned().unwrap_or(Value::Null);
        Rule {
            id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            label: v.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            kind: v.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
            start: v.get("start").and_then(Value::as_str).unwrap_or("").to_string(),
            every_weeks: v.get("everyWeeks").and_then(Value::as_f64),
            days: v.get("days").and_then(Value::as_array).map(|d| d.iter().filter_map(Value::as_i64).collect()).unwrap_or_default(),
            nth: v.get("nth").and_then(Value::as_i64),
            weekday: v.get("weekday").and_then(Value::as_str).unwrap_or("").to_string(),
            adj_mode: a.get("mode").and_then(Value::as_str).unwrap_or("none").to_string(),
            adj_weekends: a.get("weekends").and_then(Value::as_bool).unwrap_or(false),
            adj_days: a.get("days").and_then(Value::as_i64),
            adj_layers: a.get("holidayLayers").and_then(Value::as_array).map(|l| l.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
            raw: v.clone(),
        }
    }

    /// `hscScheduleSummary(rule,type)` (`:15-24`).
    pub fn summary(&self, pickup: bool) -> String {
        let week = |n: f64| if (n as i64) == 1 { "1 week".to_string() } else { format!("{} weeks", n as i64) };
        let wk = self.every_weeks.unwrap_or(1.0);
        if pickup {
            return format!("Every {} \u{00b7} {}", week(wk), cap(&self.weekday));
        }
        match self.kind.as_str() {
            "monthly-dates" => {
                let days: Vec<String> = self.days.iter().map(|d| d.to_string()).collect();
                format!("Monthly \u{00b7} {}", days.join(" and "))
            }
            "nth-weekday" => {
                let nth = match self.nth.unwrap_or(0) {
                    1 => "First",
                    2 => "Second",
                    3 => "Third",
                    4 => "Fourth",
                    -1 => "Last",
                    _ => "",
                };
                format!("{} {} each month", nth, cap(&self.weekday))
            }
            _ => {
                let start = if self.start.is_empty() { "a known payday".to_string() } else { self.start.clone() };
                format!("Every {} from {}", week(wk), start)
            }
        }
    }

    /// `hscAdjustmentSummary(adj)` (`:25-31`).
    pub fn adjustment(&self) -> String {
        if self.adj_mode.is_empty() || self.adj_mode == "none" {
            return "No automatic adjustment".into();
        }
        let mode = match self.adj_mode.as_str() {
            "previous-business-day" => "Previous business day",
            "next-business-day" => "Next business day",
            "shift-forward" => "Holiday shift forward",
            "shift-backward" => "Holiday shift back",
            _ => "Adjustment",
        };
        let holidays = if self.adj_layers.is_empty() { "" } else { " selected holidays" };
        format!("{}{}{}", mode, if self.adj_weekends { " for weekends" } else { "" }, holidays)
    }
}

/// `String(w).replace(/^./,c=>c.toUpperCase())`.
fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// One `preview[ruleId]` row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub date: String,
    pub nominal: String,
    pub reason: String,
}

impl Preview {
    /// `hscRulePreview`'s per-row text (`:8-14`): `actual [· normally nominal [· reason]]`.
    pub fn text(&self) -> String {
        let nominal = if self.nominal.is_empty() { &self.date } else { &self.nominal };
        if !self.date.is_empty() && !nominal.is_empty() && self.date != *nominal {
            let mut out = format!("{} \u{00b7} normally {}", self.date, nominal);
            if !self.reason.is_empty() {
                out.push_str(&format!(" \u{00b7} {}", self.reason));
            }
            return out;
        }
        self.date.clone()
    }
}

/// One `schedules.overrides` row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Override {
    pub rule_id: String,
    pub nominal: String,
    pub actual: String,
    pub action: String,
}

/// The whole `GET /api/household-schedules` document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schedules {
    pub paydays: Vec<Rule>,
    pub pickups: Vec<Rule>,
    pub overrides: Vec<Override>,
    pub preview: Vec<(String, Vec<Preview>)>,
    pub holiday_layers: Vec<(String, String)>,
    pub migrated: bool,
    pub raw: Value,
}

impl Schedules {
    pub fn from_value(v: &Value) -> Schedules {
        let sch = v.get("schedules").cloned().unwrap_or(Value::Null);
        let rules = |k: &str| sch.get(k).and_then(Value::as_array).map(|a| a.iter().map(Rule::from_value).collect()).unwrap_or_default();
        let preview = v
            .get("preview")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(k, rows)| {
                        let rows = rows
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|r| Preview {
                                        date: r.get("date").and_then(Value::as_str).unwrap_or("").to_string(),
                                        nominal: r.get("nominalDate").and_then(Value::as_str).unwrap_or("").to_string(),
                                        reason: r.get("reason").and_then(Value::as_str).unwrap_or("").to_string(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        (k.clone(), rows)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Schedules {
            paydays: rules("paydays"),
            pickups: rules("pickups"),
            overrides: sch
                .get("overrides")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|o| Override {
                            rule_id: o.get("ruleId").and_then(Value::as_str).unwrap_or("").to_string(),
                            nominal: o.get("nominalDate").and_then(Value::as_str).unwrap_or("").to_string(),
                            actual: o.get("actualDate").and_then(Value::as_str).unwrap_or("").to_string(),
                            action: o.get("action").and_then(Value::as_str).unwrap_or("").to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            holiday_layers: v
                .get("holidayLayers")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|l| (l.get("id").and_then(Value::as_str).unwrap_or("").to_string(), l.get("label").and_then(Value::as_str).unwrap_or("").to_string())).collect())
                .unwrap_or_default(),
            preview,
            migrated: v.get("migrated").and_then(Value::as_bool).unwrap_or(false),
            raw: v.clone(),
        }
    }

    /// `hscRulePreview(data,id)` joined with ` · ` (`:6`).
    pub fn preview_text(&self, id: &str) -> String {
        self.preview
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, rows)| rows.iter().map(|r| r.text()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" \u{00b7} "))
            .unwrap_or_default()
    }

    /// `hscSave(next)`'s body: `{schedules:next}` with the whole document.
    pub fn save_body(&self, next: &Value) -> String {
        format!("{{\"schedules\":{}}}", serde_json::to_string(next).unwrap_or_else(|_| "{}".into()))
    }

    /// The `schedules` object with one rule's `enabled` flipped (`hscRuleCard`'s Pause/Resume) or one
    /// rule removed (payday `Remove`) — always a copy, like `hscClone`.
    pub fn with_toggled(&self, id: &str, pickup: bool) -> Value {
        self.edit(|m| {
            let key = if pickup { "pickups" } else { "paydays" };
            if let Some(rows) = m.get_mut(key).and_then(Value::as_array_mut) {
                for r in rows.iter_mut() {
                    if r.get("id").and_then(Value::as_str) == Some(id) {
                        let on = r.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                        if let Value::Object(o) = r {
                            o.insert("enabled".into(), Value::Bool(!on));
                        }
                    }
                }
            }
        })
    }

    /// `next.paydays.filter(id)` + `next.overrides.filter(ruleId)` (`:76-78`).
    pub fn without_payday(&self, id: &str) -> Value {
        self.edit(|m| {
            if let Some(rows) = m.get_mut("paydays").and_then(Value::as_array_mut) {
                rows.retain(|r| r.get("id").and_then(Value::as_str) != Some(id));
            }
            if let Some(rows) = m.get_mut("overrides").and_then(Value::as_array_mut) {
                rows.retain(|r| r.get("ruleId").and_then(Value::as_str) != Some(id));
            }
        })
    }

    fn edit<F: FnOnce(&mut Map<String, Value>)>(&self, f: F) -> Value {
        let mut m = self.raw.get("schedules").and_then(Value::as_object).cloned().unwrap_or_default();
        f(&mut m);
        Value::Object(m)
    }

    /// The name a rule shows in the adjustments list (`[...paydays,...pickups].find(id)?.label`).
    pub fn label_of(&self, id: &str) -> String {
        self.paydays
            .iter()
            .chain(self.pickups.iter())
            .find(|r| r.id == id)
            .map(|r| r.label.clone())
            .unwrap_or_else(|| id.to_string())
    }

    /// `hscHolidayLabel` (`:13`): the installed layer's label, else its id.
    pub fn holiday_label(&self, id: &str) -> String {
        self.holiday_layers.iter().find(|(k, _)| k == id).map(|(_, l)| l.clone()).unwrap_or_else(|| id.to_string())
    }
}

/// One override row's text (`:120`): `name · normally nominal [· skipped | · moved to actual]`.
pub fn override_text(s: &Schedules, o: &Override) -> String {
    let name = s.label_of(&o.rule_id);
    let tail = if o.action == "skip" { " \u{00b7} skipped".to_string() } else { format!(" \u{00b7} moved to {}", o.actual) };
    format!("{} \u{00b7} normally {}{}", name, o.nominal, tail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Schedules {
        Schedules::from_value(&json!({
            "migrated": false,
            "holidayLayers": [{"id":"us-federal","label":"US federal holidays"}],
            "preview": {
                "payday": [{"date":"2026-11-20","nominalDate":"2026-11-20"},{"date":"2026-12-04","nominalDate":"2026-12-04"}],
                "recycling": [{"date":"2026-11-30","nominalDate":"2026-12-01","reason":"shifted off a holiday"}]
            },
            "schedules": {
                "paydays": [{"id":"payday","label":"Payday","enabled":true,"kind":"every-weeks","start":"2026-11-20","everyWeeks":2,"adjustment":{"mode":"previous-business-day","weekends":true,"holidayLayers":["us-federal"]}}],
                "pickups": [{"id":"trash","label":"Trash pickup","enabled":true,"weekday":"monday","everyWeeks":1,"adjustment":{"mode":"shift-forward","days":1}}],
                "overrides": [{"ruleId":"recycling","nominalDate":"2026-12-01","actualDate":"2026-11-30","action":"move"}]
            }
        }))
    }

    /// `hscScheduleSummary` / `hscAdjustmentSummary` branch for branch (`:15-31`).
    #[test]
    fn the_rule_summaries_are_the_js_helpers() {
        let s = doc();
        assert_eq!(s.paydays[0].summary(false), "Every 2 weeks from 2026-11-20");
        assert_eq!(s.paydays[0].adjustment(), "Previous business day for weekends selected holidays");
        assert_eq!(s.pickups[0].summary(true), "Every 1 week \u{00b7} Monday");
        assert_eq!(s.pickups[0].adjustment(), "Holiday shift forward");
        let monthly = Rule { kind: "monthly-dates".into(), days: vec![1, 15], ..Rule::default() };
        assert_eq!(monthly.summary(false), "Monthly \u{00b7} 1 and 15");
        let nth = Rule { kind: "nth-weekday".into(), nth: Some(2), weekday: "friday".into(), ..Rule::default() };
        assert_eq!(nth.summary(false), "Second Friday each month");
        let none = Rule { adj_mode: "none".into(), ..Rule::default() };
        assert_eq!(none.adjustment(), "No automatic adjustment");
    }

    /// `hscRulePreview`'s `actual · normally nominal · reason` text (`:8-14`).
    #[test]
    fn the_preview_and_override_texts_are_the_js_expressions() {
        let s = doc();
        assert_eq!(s.preview_text("payday"), "2026-11-20 \u{00b7} 2026-12-04");
        assert_eq!(s.preview_text("recycling"), "2026-11-30 \u{00b7} normally 2026-12-01 \u{00b7} shifted off a holiday");
        assert_eq!(s.label_of("recycling"), "recycling");
        assert_eq!(s.holiday_label("us-federal"), "US federal holidays");
        let o = Override { rule_id: "trash".into(), nominal: "2026-12-01".into(), actual: String::new(), action: "skip".into() };
        assert_eq!(override_text(&s, &o), "Trash pickup \u{00b7} normally 2026-12-01 \u{00b7} skipped");
    }

    /// The list's writes: the whole schedules object, and the payday Remove drops its overrides.
    #[test]
    fn the_list_writes_resend_the_whole_document() {
        let s = doc();
        let next = s.with_toggled("trash", true);
        assert_eq!(next["pickups"][0]["enabled"], json!(false));
        // The body is `{schedules:<whole document>}`; key ORDER is serde_json's sorted map, which
        // the Go server's decoder ignores, so assert the shape, not a byte prefix.
        let body: serde_json::Value = serde_json::from_str(&s.save_body(&next)).expect("json body");
        let obj = body.as_object().expect("object");
        assert_eq!(obj.len(), 1, "{body}");
        for k in ["paydays", "pickups", "overrides"] {
            assert!(body["schedules"].get(k).is_some(), "missing {k}: {body}");
        }
        assert_eq!(body["schedules"]["pickups"][0]["enabled"], json!(false));
        let gone = s.without_payday("payday");
        assert_eq!(gone["paydays"].as_array().map(|a| a.len()), Some(0));
        assert_eq!(gone["pickups"].as_array().map(|a| a.len()), Some(1));
        // `raw` is untouched (the JS clones before editing).
        assert_eq!(s.paydays.len(), 1);
    }
}
