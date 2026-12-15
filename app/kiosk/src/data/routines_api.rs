//! F16 — the Routines app's data contract: the `/api/routines` + `/api/routines/day` payloads, the
//! EXACT write bodies and the loopback calls, ported from 1.5.26 `app/ui/routines.js` +
//! `routines-core.js` (tag v1.5.26).
//!
//! Route table (`routines_http.go:48-60`, `routines_post.go:13-40`,
//! `http_routes_public_post.go:51`): everything is PUBLIC — reads `GET /api/routines`,
//! `GET /api/routines/day?date=YYYY-MM-DD`; writes `POST /api/routines/{settings, items,
//! occurrence}` (and the legacy `/api/routines/people`, which this app does not call).
//!
//! Bodies are literal JS objects; the kiosk sends one `steps` entry per toggle instead of the
//! 80 ms batch (`routines.js:20,41-43`) — the wire body for a single change is identical.
use serde_json::{json, Value};

/// One payload envelope (`{state, summary, today}` plus the separately fetched `day`).
#[derive(Clone, Debug, Default)]
pub struct RData {
    pub state: Value,
    pub summary: Value,
    pub day: Value,
}

impl RData {
    pub fn routines(&self) -> Vec<Value> { self.state.get("routines").and_then(Value::as_array).cloned().unwrap_or_default() }
    pub fn people(&self) -> Vec<Value> { self.state.get("people").and_then(Value::as_array).cloned().unwrap_or_default() }
    pub fn history(&self) -> Vec<Value> { self.state.get("history").and_then(Value::as_array).cloned().unwrap_or_default() }
    pub fn settings(&self) -> Value { self.state.get("settings").cloned().filter(Value::is_object).unwrap_or_else(|| json!({})) }
    pub fn calendar_output(&self) -> bool { self.settings().get("calendarOutputEnabled") != Some(&Value::Bool(false)) }
    pub fn horizon(&self) -> i64 {
        match self.settings().get("calendarHorizonDays") {
            Some(Value::Number(n)) => n.as_i64().filter(|v| *v != 0).unwrap_or(56),
            _ => 56,
        }
    }
    /// `summary.due` / `summary.completed` — the status line (`routines.js:19`).
    pub fn status_line(&self) -> String {
        let n = |k: &str| self.summary.get(k).and_then(Value::as_i64).unwrap_or(0);
        format!("{} due today · {} complete", n("due"), n("completed"))
    }
    /// `accept(response)` (`:19`): `state.data=response.state||response`, `summary`, and `day` when
    /// the mutation answered with one.
    pub fn apply(&mut self, v: &Value) {
        if let Some(s) = v.get("state").filter(|s| s.is_object()) { self.state = s.clone(); } else { self.state = v.clone(); }
        if let Some(s) = v.get("summary") { self.summary = s.clone(); }
        if let Some(d) = v.get("day") { self.day = d.clone(); }
    }
    /// `daySessions()` — every session in the day payload's person groups.
    pub fn day_people(&self) -> Vec<Value> { self.day.get("people").and_then(Value::as_array).cloned().unwrap_or_default() }
}

/// `dateKey(date)` (`routines-core.js:2-6`).
pub fn date_key(key: &str) -> String { if is_date(key) { key.to_string() } else { String::new() } }

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

pub fn today_key() -> String { crate::data::maint_api::today_key() }

/// `sessionKey(session)` — `routineId/assignmentId`.
pub fn session_key(s: &Value) -> String {
    format!("{}/{}", text(s.get("routineId")), text(s.get("assignmentId")))
}

/// `routinesCore.completed(session)` as a set of ids.
pub fn completed(session: &Value) -> std::collections::BTreeSet<String> {
    session.get("completedStepIds").and_then(Value::as_array).map(|a| a.iter().map(|v| text(Some(v))).collect()).unwrap_or_default()
}

/// `progress(session)` → `(done, total)`.
pub fn progress(session: &Value) -> (usize, usize) {
    let steps = session.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
    let done = completed(session);
    (steps.iter().filter(|s| done.contains(&text(s.get("id")))).count(), steps.len())
}

/// `personSummary(person)` (`:60`).
pub fn person_summary(person: &Value) -> String {
    let name = match text(person.get("name")) { n if n.is_empty() => "Household member".to_string(), n => n };
    let sessions = person.get("sessions").and_then(Value::as_array).cloned().unwrap_or_default();
    let (mut done, mut total, mut complete) = (0usize, 0usize, 0usize);
    for s in &sessions {
        let (d, t) = progress(s);
        done += d; total += t;
        if s.get("state").and_then(Value::as_str) == Some("completed") { complete += 1; }
    }
    if complete == sessions.len() && !sessions.is_empty() { format!("{name} · Complete") }
    else { format!("{name} · {} routine{} · {done}/{total} complete", sessions.len(), if sessions.len() == 1 { "" } else { "s" }) }
}

/// `scheduleLabel(schedule)` (`routines-core.js:9-13`).
pub fn schedule_label(schedule: &Value) -> String {
    let kind = schedule.get("kind").and_then(Value::as_str).unwrap_or("weekdays");
    let every = schedule.get("every").and_then(Value::as_f64).unwrap_or(1.0).max(1.0) as i64;
    let time = if schedule.get("allDay") != Some(&Value::Bool(false)) { "All day".to_string() }
        else { match schedule.get("time").and_then(Value::as_str) { Some(t) if !t.is_empty() => t.to_string(), _ => "Any time".to_string() } };
    let s = |n: &str| n.to_string(); // both arms were the same in 1.5.26
    let label = match kind {
        "days" => format!("Every {every} day{}", s(if every == 1 { "" } else { "s" })),
        "weekdays" => format!("Every {every} week{} on weekdays", s(if every == 1 { "" } else { "s" })),
        "weekly" => format!("Every {every} week{}", s(if every == 1 { "" } else { "s" })),
        "monthly" => format!("Every {every} month{}", s(if every == 1 { "" } else { "s" })),
        "yearly" => format!("Every {every} year{}", s(if every == 1 { "" } else { "s" })),
        "once" => "One time".to_string(),
        _ => "Scheduled".to_string(),
    };
    format!("{label} · {time}")
}

/// `humanDate(value)` — `weekday, month day` in the kiosk locale.
pub fn human_date(key: &str) -> String {
    let k = date_key(key);
    if k.is_empty() { return key.to_string() }
    let (y, m, d) = split(&k);
    let wd = weekday(y, m, d);
    format!("{}, {} {}", wd, MONTHS[(m.clamp(1, 12) - 1) as usize], d)
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

fn split(k: &str) -> (i64, i64, i64) {
    let p: Vec<i64> = k.split('-').filter_map(|s| s.parse().ok()).collect();
    (p.first().copied().unwrap_or(0), p.get(1).copied().unwrap_or(1), p.get(2).copied().unwrap_or(1))
}

fn weekday(y: i64, m: i64, d: i64) -> &'static str {
    // Sakamoto's algorithm.
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let w = (yy + yy / 4 - yy / 100 + yy / 400 + t[(m.clamp(1, 12) - 1) as usize] + d) % 7;
    WEEKDAYS[w.rem_euclid(7) as usize]
}

/// `shift(date, days)` — the date controls' previous/next.
pub fn shift(key: &str, days: i64) -> String {
    let mut days_total = civil_days(key) + days;
    let mut y = 1970i64;
    loop {
        let len = if leap(y) { 366 } else { 365 };
        if days_total >= len { days_total -= len; y += 1; } else { break }
    }
    let mut m = 1;
    loop {
        let len = days_in_month(y, m);
        if days_total >= len { days_total -= len; m += 1; } else { break }
    }
    format!("{y:04}-{m:02}-{:02}", days_total + 1)
}

fn leap(y: i64) -> bool { (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 }
fn days_in_month(y: i64, m: i64) -> i64 {
    match m { 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31, 4 | 6 | 9 | 11 => 30, _ => if leap(y) { 29 } else { 28 } }
}
fn civil_days(key: &str) -> i64 {
    let (y0, m, d) = split(key);
    let y = if m <= 2 { y0 - 1 } else { y0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// `String(v==null?"":v)`.
pub fn text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

// ---- exact write bodies -----------------------------------------------------------------------

/// `mutate("/api/routines/occurrence",{op:"steps",routineId,assignmentId,date,steps:[{stepId,checked}]})`.
pub fn steps_body(routine_id: &str, assignment_id: &str, date: &str, step_id: &str, checked: bool) -> Value {
    json!({"op":"steps","routineId":routine_id,"assignmentId":assignment_id,"date":date,"steps":[{"stepId":step_id,"checked":checked}]})
}

/// `{op:"complete"|"skip", routineId, assignmentId, date}`.
pub fn occurrence_body(op: &str, routine_id: &str, assignment_id: &str, date: &str) -> Value {
    json!({"op": op, "routineId": routine_id, "assignmentId": assignment_id, "date": date})
}

/// `{op:"archive"|"restore"|"delete", id}`.
pub fn item_op_body(op: &str, id: &str) -> Value { json!({"op": op, "id": id}) }

/// `{calendarOutputEnabled}` / `{calendarHorizonDays}` (`:66`).
pub fn settings_body(enabled: bool) -> Value { json!({"calendarOutputEnabled": enabled}) }
pub fn horizon_body(days: i64) -> Value { json!({"calendarHorizonDays": days}) }

/// The full item body (`routines.js:62`), key order as the JS literal builds it.
pub fn item_body(op: &str, id: &str, title: &str, note: &str, steps: Vec<Value>, assignments: Vec<Value>) -> Value {
    json!({"op": op, "id": id, "title": title, "note": note, "steps": steps, "assignments": assignments})
}

/// `[{text:"…"}]` from the textarea, one per non-empty line.
pub fn steps_from_text(raw: &str) -> Vec<Value> {
    raw.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()).map(|l| json!({"text": l})).collect()
}

// ---- loopback calls ---------------------------------------------------------------------------

pub fn load(port: u16) -> Option<Value> {
    let bytes = crate::data::http::get(port, "/api/routines", 8 * 1024 * 1024).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn load_day(port: u16, date: &str) -> Option<Value> {
    load_day_reason(port, date).ok()
}

/// [`load_day`] keeping the failure line (`load()`'s own catch, `routines.js:24`).
pub fn load_day_reason(port: u16, date: &str) -> Result<Value, String> {
    let path = format!("/api/routines/day?date={date}");
    let r = crate::data::http_auth::send(port, crate::data::http_auth::Method::Get, &path, None, &[], 8 * 1024 * 1024)
        .map_err(|_| crate::data::family_api::UNAVAILABLE.to_string())?;
    let j: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if !(200..300).contains(&r.status) {
        return Err(crate::data::family_api::err_line(&j));
    }
    Ok(j)
}

pub fn post(port: u16, path: &str, body: &Value) -> Option<Value> {
    post_reason(port, path, body).ok()
}

/// [`post`] keeping WHY it failed (`routines.js:26` paints `error.message`, else
/// `Could not save Routines.`).
pub fn post_reason(port: u16, path: &str, body: &Value) -> Result<Value, String> {
    let mut buf = serde_json::to_vec(body).map_err(|e| format!("encode: {e}"))?;
    buf.push(b'\n');
    let r = crate::data::http_auth::send(port, crate::data::http_auth::Method::Post, path, Some(&buf), &[], 8 * 1024 * 1024)
        .map_err(|_| crate::data::family_api::UNAVAILABLE.to_string())?;
    let j: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if !(200..300).contains(&r.status) {
        return Err(crate::data::family_api::err_line(&j));
    }
    Ok(j)
}
