//! F22g — the Calendars page's DATA layer: the Calendar Manager model
//! (`GET /api/calendars/manage`, `control-calendars.js:1-349`), the private-connection and
//! writeback status it embeds (`control-private-calendars.js`, `control-calendar-writeback.js`),
//! and every write the page issues, with 1.5.26's exact method, path and body.
//!
//! The route bodies are the JS's own object literals, written by hand because `JSON.stringify`
//! keeps insertion order while `serde_json::Map` sorts (the same reason `settings_post::body`
//! writes by hand):
//! * `POST /api/calendars/toggle {name,url}` (`control-calendars.js:203,212,222,229,238`);
//! * `POST /api/calendars/manage/app-output {owner,enabled}` (`:195,199`);
//! * `POST /api/calendars/manage/delete {url,name}` (`:232`), `/manage/restore {id}` (`:257`);
//! * `POST /api/calendars/manage/repair {}` (`:320`);
//! * `POST /api/calendars/private/{discover `{}`,activate {pair,remoteId,editable},editable
//!   {source,editable},repair {source},sync {source},deactivate {source},resolve
//!   {source,winner}}` (`control-private-calendars.js:18,141,120,116,132,136,107,111`);
//! * `POST /api/calendar/writeback/config {enabled,requirePin,calendars:[{source,enabled}]}` with
//!   the patch merged over it (`control-calendar-writeback.js:20-22`);
//! * the small cards' `{}` / `{force:true}` bodies (`control-cache.js:73,79`,
//!   `control-location-lock.js:33`, `control-calendars-logs.js:70`).
//!
//! Labels are the JS's own functions, one per rule: `ctrlCalendarManagerStatusLabel`,
//! `SourceLabel`, `AccessLabel`, `HealthLabel`, `Detail`, `Summary` (`control-calendars.js:119-170`)
//! and `ctrlPrivateCalendarPresentation` (`control-private-calendars.js:53-66`).
use serde_json::Value;

use super::auth::TOKEN_HEADER;
// The model lives in `calendarmodel` (400-line guard); every caller still says `calendars_api::Row`.
pub use super::calendarmodel::*;
use super::http_auth::{self, Method};

/// `GET /api/calendars/manage` (`renderCtrlCals`, `control-calendars.js:341`).
pub const MANAGE_PATH: &str = "/api/calendars/manage";
/// `GET /api/calendars` — the raw list the Quick-visibility popup rebuilds from after every
/// toggle (`control-calendars.js:289,322`).
pub const CALENDARS_PATH: &str = "/api/calendars";
/// `POST /api/calendars/toggle` (`:203`).
pub const TOGGLE_PATH: &str = "/api/calendars/toggle";
/// `POST /api/calendars/manage/repair` (`:320`).
pub const REPAIR_PATH: &str = "/api/calendars/manage/repair";
/// `POST /api/calendars/manage/restore` (`:257`).
pub const RESTORE_PATH: &str = "/api/calendars/manage/restore";
/// `POST /api/calendars/manage/delete` (`:232`).
pub const DELETE_PATH: &str = "/api/calendars/manage/delete";
/// `POST /api/calendars/manage/app-output` (`:195,199`).
pub const APP_OUTPUT_PATH: &str = "/api/calendars/manage/app-output";
/// `POST /api/calendar/writeback/config` (`control-calendar-writeback.js:22`).
pub const WRITEBACK_CONFIG_PATH: &str = "/api/calendar/writeback/config";
/// `POST /api/calendars/private/*` (`control-private-calendars.js`).
pub const PRIVATE_PREFIX: &str = "/api/calendars/private/";
/// `POST /api/cache/rebuild` (`control-cache.js:73`).
pub const CACHE_REBUILD_PATH: &str = "/api/cache/rebuild";
/// `POST /api/moon/update` (`control-location-lock.js:33`).
pub const MOON_UPDATE_PATH: &str = "/api/moon/update";
/// `GET /api/moon/status` (`control-location-lock.js:36`).
pub const MOON_STATUS_PATH: &str = "/api/moon/status";
/// `GET /api/cache/status` (`control-cache.js:53`).
pub const CACHE_STATUS_PATH: &str = "/api/cache/status";

/// `api(path,"POST",payload)` (`control-api.js:55-73`) for a body already rendered as JSON text.
/// Returns the parsed answer, or `api()`'s own error string (`payload.error`, else `HTTP <status>`).
pub fn post(port: u16, token: Option<&str>, path: &str, body: &str) -> Result<Value, String> {
    let headers: Vec<(&str, &str)> = match token {
        Some(t) if !t.is_empty() => vec![(TOKEN_HEADER, t)],
        _ => Vec::new(),
    };
    let resp = http_auth::send(port, Method::Post, path, Some(body.as_bytes()), &headers, 1 << 20)
        .map_err(|e| e.0)?;
    if (200..300).contains(&resp.status) {
        return Ok(serde_json::from_slice(&resp.body).unwrap_or(Value::Null));
    }
    let json: Value = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
    match json.get("error").and_then(Value::as_str) {
        Some(e) if !e.is_empty() => Err(e.to_string()),
        _ => Err(format!("HTTP {}", resp.status)),
    }
}

/// `GET /api/calendars/manage` with the token header 1.5.26 sends on every request.
pub fn load_manage(port: u16, token: Option<&str>) -> Result<Manage, String> {
    let headers: Vec<(&str, &str)> = match token {
        Some(t) if !t.is_empty() => vec![(TOKEN_HEADER, t)],
        _ => Vec::new(),
    };
    let r = http_auth::send(port, Method::Get, MANAGE_PATH, None, &headers, 1 << 20).map_err(|e| e.0)?;
    if !(200..300).contains(&r.status) {
        let json: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        return Err(match json.get("error").and_then(Value::as_str) {
            Some(e) if !e.is_empty() => e.to_string(),
            _ => format!("HTTP {}", r.status),
        });
    }
    serde_json::from_slice::<Value>(&r.body).map(|v| Manage::from_value(&v)).map_err(|e| e.to_string())
}

/// `GET <path>` with the token header 1.5.26's `api()` adds (`control-api.js:62`) — the Moon and
/// Event-cache cards' reads.
pub fn get_json(port: u16, token: Option<&str>, path: &str) -> Result<Value, String> {
    let headers: Vec<(&str, &str)> = match token {
        Some(t) if !t.is_empty() => vec![(TOKEN_HEADER, t)],
        _ => Vec::new(),
    };
    let r = http_auth::send(port, Method::Get, path, None, &headers, 1 << 20).map_err(|e| e.0)?;
    if !(200..300).contains(&r.status) {
        let json: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        return Err(match json.get("error").and_then(Value::as_str) {
            Some(e) if !e.is_empty() => e.to_string(),
            _ => format!("HTTP {}", r.status),
        });
    }
    serde_json::from_slice(&r.body).map_err(|e| e.to_string())
}

/// `JSON.stringify({a:"x",b:true})` with the literal's insertion order (no `serde_json::Map`).
pub fn object(pairs: &[(&str, Val)]) -> String {
    let mut out = String::from("{");
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&serde_json::to_string(k).unwrap_or_default());
        out.push(':');
        out.push_str(&v.render());
    }
    out.push('}');
    out
}

/// One payload value, rendered the way `JSON.stringify` prints it.
pub enum Val {
    S(String),
    B(bool),
    N(f64),
}

impl Val {
    pub fn s(v: &str) -> Val {
        Val::S(v.to_string())
    }
    fn render(&self) -> String {
        match self {
            Val::S(t) => serde_json::to_string(t).unwrap_or_else(|_| "\"\"".into()),
            Val::B(b) => if *b { "true".into() } else { "false".into() },
            Val::N(n) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
        }
    }
}

/// `{name,url}` (`:203`).
pub fn toggle_body(name: &str, url: &str) -> String {
    object(&[("name", Val::s(name)), ("url", Val::s(url))])
}

/// `{owner,enabled}` (`:195`).
pub fn app_output_body(owner: &str, enabled: bool) -> String {
    object(&[("owner", Val::s(owner)), ("enabled", Val::B(enabled))])
}

/// `{url,name}` (`:232`).
pub fn delete_body(url: &str, name: &str) -> String {
    object(&[("url", Val::s(url)), ("name", Val::s(name))])
}

/// `{id}` (`:257`).
pub fn restore_body(id: &str) -> String {
    object(&[("id", Val::s(id))])
}

/// `{pair,remoteId,editable}` (`control-private-calendars.js:141`).
pub fn activate_body(pair: &str, remote_id: &str, editable: bool) -> String {
    object(&[("pair", Val::s(pair)), ("remoteId", Val::s(remote_id)), ("editable", Val::B(editable))])
}

/// `{source,editable}` (`:116`).
pub fn editable_body(source: &str, editable: bool) -> String {
    object(&[("source", Val::s(source)), ("editable", Val::B(editable))])
}

/// `{source}` (`:132`, `:136`, `:120`).
pub fn source_body(source: &str) -> String {
    object(&[("source", Val::s(source))])
}

/// `{source,winner}` (`:107`).
pub fn resolve_body(source: &str, winner: &str) -> String {
    object(&[("source", Val::s(source)), ("winner", Val::s(winner))])
}

/// `{enabled,requirePin,calendars:[{source,enabled}]}` with the patch merged over it by
/// `Object.assign` (`control-calendar-writeback.js:20-22`). `patch` is a single key.
pub fn writeback_body(wb: &Writeback, patch: Option<(&str, bool)>) -> String {
    let (mut enabled, mut require_pin) = (wb.enabled, wb.require_pin);
    if let Some((k, v)) = patch {
        match k {
            "enabled" => enabled = v,
            _ => require_pin = v,
        }
    }
    let cals: Vec<String> = wb
        .calendars
        .iter()
        .map(|(src, en)| object(&[("source", Val::s(src)), ("enabled", Val::B(*en))]))
        .collect();
    format!(
        "{{\"enabled\":{},\"requirePin\":{},\"calendars\":[{}]}}",
        enabled, require_pin, cals.join(",")
    )
}

/// `{ruleId,nominalDate,action}` (`control-household-schedules.js:113`).
pub fn override_body(rule_id: &str, nominal: &str, action: &str) -> String {
    object(&[("ruleId", Val::s(rule_id)), ("nominalDate", Val::s(nominal)), ("action", Val::s(action))])
}

/// The truthiness helper the row classifiers use (`outputEnabled` and friends).
pub fn json_truthy(v: Option<&Value>) -> bool {
    truthy(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manage() -> Value {
        json!({
            "calendars": [
                {"name":"Household","url":"/cal/household.ics","enabled":true,"kind":"local","color":"teal","sourceLabel":"Household ICS · local"},
                {"name":"Workshop","url":"/cal/work.ics","enabled":false,"kind":"symlink","color":"blue","sourceLabel":"Workshop"},
                {"name":"Chores","url":"/cal/chores.ics","enabled":true,"kind":"app","owner":"chores","outputEnabled":false,"color":"green"},
                {"name":"Studio","url":"/cal/studio.ics","enabled":true,"kind":"writeback","color":"purple","sourceLabel":"Studio"}
            ],
            "privateCalendars": {
                "available": true, "notices": ["Discovery finished."],
                "selected": [{"source":"/cal/studio.ics","name":"Studio","provider":"google","providerLabel":"Google","writable":false,"sync":"ok","state":"idle"}],
                "candidates": [{"source":"remote:1","name":"Side project","provider":"icloud","pair":"acct","remoteId":"r1","selected":false}]
            },
            "writeback": {"enabled": true, "requirePin": false, "calendars": [{"source":"/cal/studio.ics","enabled":true}], "last": {"detail":"Last write 2h ago."}},
            "trash": [{"id":"t1","name":"Old feed","isSymlink":true,"purgeAfter":"2027-01-09T00:00:00Z"}],
            "retentionDays": 30
        })
    }

    /// The manager's own labels, one per JS rule (`control-calendars.js:176-208`).
    #[test]
    fn the_row_labels_are_the_js_functions() {
        let m = Manage::from_value(&manage());
        let r = &m.rows;
        assert_eq!(r[0].status_label(), "Shown");
        assert_eq!(r[0].source_label(), "Household ICS");
        assert_eq!(r[0].access_label(), "Local");
        assert_eq!(r[0].health_label(), "Healthy");
        assert_eq!(r[0].detail(), "Household ICS \u{00b7} Local");
        assert_eq!(r[1].detail(), "Calendar link \u{00b7} Local \u{00b7} external target preserved \u{00b7} hidden from dashboard");
        assert_eq!(r[2].status_label(), "Output off");
        assert_eq!(r[2].source_label(), "Dash-Go app");
        // The selected private twin makes the row read Google / View-only, and the access badge
        // is `readonly` (`:186` uses `privateWritable===true`).
        assert_eq!(r[3].source_label(), "Google");
        assert_eq!(r[3].access_label(), "View-only");
        assert_eq!(r[3].detail(), "Google \u{00b7} View-only");
        // writeback rows are excluded from the local list (`:264`).
        let local: Vec<&str> = r.iter().filter(|x| x.is_local()).map(|x| x.name.as_str()).collect();
        assert_eq!(local, ["Household", "Workshop", "Chores"]);
        assert_eq!(Row::summary(r), "4 calendars \u{00b7} 2 shown on dashboard \u{00b7} 0 two-way synced");
    }

    /// `ctrlPrivateCalendarPresentation`'s ladder, in the JS's own order.
    #[test]
    fn the_private_presentation_ladder_is_ordered_like_the_js() {
        let base = PrivateRow { provider: "google".into(), ..PrivateRow::default() };
        let p = |sync: &str, writable: bool| PrivateRow { sync: sync.into(), writable, ..base.clone() };
        assert_eq!(p("conflict", true).presentation(true, true, true).1, "Conflict");
        assert_eq!(p("attention-undiscovered", true).presentation(true, true, true).1, "Needs attention");
        assert_eq!(p("attention-auth", true).presentation(true, true, true).1, "Authorization required");
        assert_eq!(p("skipped", true).presentation(true, true, true).1, "Authorization required");
        assert_eq!(p("attention-empty", true).presentation(true, true, true).1, "Needs attention");
        assert_eq!(p("failed", true).presentation(true, true, true).1, "Needs attention");
        assert_eq!(p("ok", false).presentation(true, true, true).1, "View-only");
        assert_eq!(p("ok", true).presentation(true, false, true).1, "Needs attention");
        assert_eq!(p("ok", true).presentation(false, true, true).1, "Edits off");
        assert_eq!(p("ok", true).presentation(true, true, false).1, "Edits off");
        assert_eq!(p("ok", true).presentation(true, true, true).1, "Two-way");
    }

    /// Every write body is the JS object literal, in the literal's order.
    #[test]
    fn the_write_bodies_are_the_js_literals() {
        assert_eq!(toggle_body("Household", "/cal/h.ics"), r#"{"name":"Household","url":"/cal/h.ics"}"#);
        assert_eq!(app_output_body("chores", false), r#"{"owner":"chores","enabled":false}"#);
        assert_eq!(delete_body("/cal/h.ics", "Household"), r#"{"url":"/cal/h.ics","name":"Household"}"#);
        assert_eq!(restore_body("t1"), r#"{"id":"t1"}"#);
        assert_eq!(activate_body("acct", "r1", true), r#"{"pair":"acct","remoteId":"r1","editable":true}"#);
        assert_eq!(editable_body("/cal/s.ics", false), r#"{"source":"/cal/s.ics","editable":false}"#);
        assert_eq!(source_body("/cal/s.ics"), r#"{"source":"/cal/s.ics"}"#);
        assert_eq!(resolve_body("/cal/s.ics", "remote"), r#"{"source":"/cal/s.ics","winner":"remote"}"#);
        assert_eq!(override_body("trash", "2027-01-05", "clear"), r#"{"ruleId":"trash","nominalDate":"2027-01-05","action":"clear"}"#);
        let wb = Writeback { enabled: true, require_pin: false, calendars: vec![("/cal/s.ics".into(), true)], last_detail: String::new() };
        assert_eq!(writeback_body(&wb, None), r#"{"enabled":true,"requirePin":false,"calendars":[{"source":"/cal/s.ics","enabled":true}]}"#);
        // `Object.assign(payload,patch)` overrides ONE field and keeps the rest (`:21`).
        assert_eq!(
            writeback_body(&wb, Some(("requirePin", true))),
            r#"{"enabled":true,"requirePin":true,"calendars":[{"source":"/cal/s.ics","enabled":true}]}"#
        );
    }

    /// A missing `outputEnabled` keeps output ON and a missing `enabled` reads as shown
    /// (`item.enabled!==false`, `:176`).
    #[test]
    fn absent_flags_read_as_enabled() {
        let m = Manage::from_value(&json!({"calendars":[{"name":"A","url":"a"}]}));
        assert!(m.rows[0].enabled && m.rows[0].output_enabled);
        assert_eq!(m.rows[0].status_label(), "Shown");
        assert!(!json_truthy(Some(&json!(0))));
        assert!(json_truthy(Some(&json!("x"))));
    }
}
