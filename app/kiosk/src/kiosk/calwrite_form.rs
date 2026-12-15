//! F18 — the calendar-writeback FORM model: its values, the exact request payload
//! (`calendar-event-form.js:216-227`), the create/update path choice and the two writes
//! (`calendar-writeback.js:38-46`, `:155-160`). Split from `calwrite.rs` (size guard); the
//! eligibility registry, the status cache and the date helpers stay there, re-exported here.
use serde_json::{json, Value};

use crate::data::http_auth;
use crate::data::http_auth::Method;
use crate::time::tz::Zone;

use super::calwrite::{datetime_ms, exclusive_end, invalidate, Cal, CREATE, DELETE, FAILED, OCCURRENCE_UPDATE, SERIES_UPDATE, UPDATE};
use super::osk_live::OskLive;
use super::textfield::{Mode, TextField};

// ---------------------------------------------------------------- the form model

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Single,
    Occurrence,
    Series,
}

impl Scope {
    /// `calendarWritebackFormScope` (`:41-43`).
    pub fn of(raw: &str) -> Scope {
        match raw {
            "occurrence" => Scope::Occurrence,
            "series" => Scope::Series,
            _ => Scope::Single,
        }
    }
    fn path(self) -> &'static str {
        match self {
            Scope::Occurrence => OCCURRENCE_UPDATE,
            Scope::Series => SERIES_UPDATE,
            Scope::Single => UPDATE,
        }
    }
}

/// `calendarWritebackFormLabels` (`:44-50`) → `(title, when, save, note)`.
pub fn labels(event: bool, scope: Scope) -> (String, String, String, String) {
    if !event {
        return ("New event".into(), "Add to a writable calendar".into(), "Save event".into(), "Changes appear on Dash-Go immediately. Remote sync follows in the background.".into());
    }
    match scope {
        Scope::Occurrence => ("Edit this occurrence".into(), "Recurring calendar event".into(), "Save this occurrence".into(), "This changes only the selected occurrence. The repeating series stays unchanged; remote sync follows in the background.".into()),
        Scope::Series => ("Edit entire series".into(), "Recurring calendar event".into(), "Save entire series".into(), "This changes the title, date, time, location, and notes for the series. Its repeat rule stays unchanged; remote sync follows in the background.".into()),
        Scope::Single => ("Manage event".into(), "Calendar event".into(), "Save event".into(), "Changes appear on Dash-Go immediately. Remote sync follows in the background.".into()),
    }
}

/// One open form's live model: the values (its single source of truth), the calendar choice, the
/// text fields (caret + OSK state) and the keyboard.
pub struct Form {
    /// `(uid, source)` for an edit; `None` for a create.
    pub event: Option<(String, String)>,
    pub scope: Scope,
    pub occurrence_ms: i64,
    pub calendars: Vec<Cal>,
    pub source: String,
    pub all_day: bool,
    pub values: crate::scene_build::wbform::Values,
    pub options_open: bool,
    pub more_open: bool,
    pub error: Option<String>,
    pub fields: Vec<(u16, TextField)>,
    pub osk: OskLive,
}

impl Form {
    /// Push every TextField's value back into `values` (what a save reads).
    pub fn sync_values(&mut self) {
        for (id, f) in &self.fields {
            if let Some(v) = self.values.get_mut(*id) {
                *v = f.value().to_string();
            }
        }
    }
    /// Re-seed every TextField from `values` (a quick chip / all-day toggle rewrote the inputs).
    pub fn sync_fields(&mut self) {
        for (id, f) in &mut self.fields {
            let v = self.values.get(*id).to_string();
            let mode = f.mode;
            let ph = f.placeholder.clone();
            let maxlen = f.maxlen;
            let mut n = TextField::new(&ph, &v, mode);
            n.maxlen = maxlen;
            if f.focused {
                n.focused = true;
            }
            *f = n;
        }
    }
    pub fn selected(&self) -> Option<&Cal> {
        self.calendars.iter().find(|c| c.source == self.source)
    }
    /// `payload` (`calendar-event-form.js:216-226`) — key order and `null`s preserved.
    pub fn payload(&self, z: &Zone) -> Value {
        let mut p = json!({
            "calUrl": self.source,
            "title": self.values.title.trim(),
            "desc": self.values.notes,
            "location": self.values.location,
            "allDay": self.all_day,
        });
        if let Some((uid, _)) = &self.event {
            p["uid"] = json!(uid);
        }
        if self.scope == Scope::Occurrence {
            p["occurrenceMs"] = json!(self.occurrence_ms.max(0));
        }
        if self.all_day {
            p["startDate"] = json!(self.values.start_date.trim());
            p["endDate"] = match exclusive_end(self.values.end_date.trim(), z) {
                Some(d) => json!(d),
                None => Value::Null,
            };
        } else {
            p["startMs"] = opt(datetime_ms(&self.values.start_date, &self.values.start_time, z));
            p["endMs"] = opt(datetime_ms(&self.values.end_date, &self.values.end_time, z));
        }
        p
    }
    /// The request BODY, in the JS object literal's key order: `serde_json::Map` is a BTreeMap
    /// without `preserve_order`, so serializing [`payload`](Self::payload)'s Value would sort the
    /// keys and put a different byte string on the wire than `JSON.stringify` does.
    pub fn body(&self, z: &Zone) -> String {
        let p = self.payload(z);
        let mut out = String::from("{");
        for (i, k) in ["calUrl", "title", "desc", "location", "allDay", "uid", "occurrenceMs", "startDate", "endDate", "startMs", "endMs"].iter().enumerate() {
            let Some(v) = p.get(*k) else { continue };
            if out.len() > 1 {
                out.push(',');
            }
            let _ = i;
            out.push_str(&serde_json::to_string(k).unwrap_or_default());
            out.push(':');
            out.push_str(&v.to_string());
        }
        out.push('}');
        out
    }

    /// `:236-240`.
    pub fn path(&self) -> &'static str {
        if self.event.is_none() {
            CREATE
        } else {
            self.scope.path()
        }
    }
    /// The seven fields a form always has, seeded from `values`.
    pub fn new_fields(values: &crate::scene_build::wbform::Values) -> Vec<(u16, TextField)> {
        use crate::scene_build::wbform as w;
        vec![
            (w::F_TITLE, TextField::new("Event title", &values.title, Mode::Text).maxlen(300)),
            (w::F_START_DATE, TextField::new("YYYY-MM-DD", &values.start_date, Mode::Date)),
            (w::F_START_TIME, TextField::new("HH:MM", &values.start_time, Mode::Time)),
            (w::F_END_DATE, TextField::new("YYYY-MM-DD", &values.end_date, Mode::Date)),
            (w::F_END_TIME, TextField::new("HH:MM", &values.end_time, Mode::Time)),
            (w::F_LOCATION, TextField::new("Location (optional)", &values.location, Mode::Text).maxlen(2000)),
            (w::F_NOTES, TextField::new("Notes (optional)", &values.notes, Mode::Text).maxlen(2000)),
        ]
    }
}

fn opt(v: Option<i64>) -> Value {
    v.map(|x| json!(x)).unwrap_or(Value::Null)
}

/// Send one write (`calendarWritebackRequest`, `calendar-writeback.js:38-46`): 2xx returns the
/// body, anything else its `error` string (or [`FAILED`]).
pub fn send(port: u16, path: &str, body: &str, token: &str) -> Result<Value, String> {
    let bytes = body;
    // `calendarWritebackRequest` adds `X-Dashboard-Token` only when the caller holds one
    // (`calendar-writeback.js:38-41`): create/edit are public unless the registry sets
    // `requirePin`, while `/api/calendar/event/delete` is ALWAYS token-gated.
    let headers: Vec<(&str, &str)> = if token.is_empty() { Vec::new() } else { vec![(crate::data::auth::TOKEN_HEADER, token)] };
    let resp = http_auth::send(port, Method::Post, path, Some(bytes.as_bytes()), &headers, 1 << 20).map_err(|e| e.0)?;
    let json: Value = serde_json::from_slice(&resp.body).unwrap_or_else(|_| json!({}));
    if !(200..300).contains(&resp.status) {
        let msg = json.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(FAILED);
        return Err(msg.to_string());
    }
    Ok(json)
}

/// Save the open form: refuse without a calendar, POST, then drop the cached status.
pub fn save(port: u16, f: &Form, z: &Zone, token: &str) -> Result<Value, String> {
    if f.selected().is_none() {
        return Err("Choose a calendar before saving this event.".into());
    }
    let out = send(port, f.path(), &f.body(z), token)?;
    invalidate();
    Ok(out)
}

/// `calendarWritebackConfirm`'s delete: `{calUrl, uid}` → `/api/calendar/event/delete`.
pub fn delete(port: u16, uid: &str, source: &str, token: &str) -> Result<Value, String> {
    let out = send(port, DELETE, &format!("{{\"calUrl\":{},\"uid\":{}}}", serde_json::to_string(source).unwrap_or_default(), serde_json::to_string(uid).unwrap_or_default()), token)?;
    invalidate();
    Ok(out)
}
