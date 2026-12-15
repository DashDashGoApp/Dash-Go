//! F16 — the Maintenance Tracker's data contract: the `/api/maintenance` payload, its EXACT write
//! bodies and the loopback calls, ported from 1.5.26 `app/ui/maintenance.js` +
//! `maintenance-core.js` (tag v1.5.26).
//!
//! Route table (`maintenance_http.go:14-60`, `http_routes_public_post.go:48`):
//! * PUBLIC reads — `GET /api/maintenance` (`maintenanceResponse`: `{state, summary, people}`) and
//!   `GET /api/maintenance/day?date=…`.
//! * PUBLIC writes (`handlePublicPost` runs BEFORE the dashboard token gate — no PIN, no token) —
//!   `POST /api/maintenance/{settings, tasks/add, tasks/update, tasks/complete,
//!   tasks/undo-complete, tasks/reschedule, tasks/archive, tasks/restore, tasks/delete}`.
//! * `POST /api/calendars/manage/app-output {owner,enabled}` — the enable button's route.
//!
//! Bodies are literal JS objects (`request` → `JSON.stringify(payload)`); `JSON.stringify` drops an
//! `undefined` member, which is why the ADD body carries no `id` at all (the edit body does).
use serde_json::{json, Value};

/// The response envelope `maintenanceResponse` builds.
#[derive(Clone, Debug, Default)]
pub struct Maint {
    pub state: Value,
    pub summary: Value,
    pub people: Vec<Value>,
}

impl Maint {
    pub fn from_value(v: &Value) -> Maint {
        Maint {
            state: v.get("state").cloned().filter(Value::is_object).unwrap_or_else(|| v.clone()),
            summary: v.get("summary").cloned().unwrap_or(Value::Null),
            people: v.get("people").and_then(Value::as_array).cloned().unwrap_or_default(),
        }
    }

    /// `accept(response)`: `state.data={...payload,people:Array.isArray(response.people)?…}` and
    /// `state.summary=response.summary||{}`. The summary is only replaced when present.
    pub fn apply(&mut self, v: &Value) {
        let next = Maint::from_value(v);
        let people = if v.get("people").is_some_and(Value::is_array) { next.people.clone() }
            else if next.state.get("people").is_some_and(Value::is_array) {
                next.state.get("people").and_then(Value::as_array).cloned().unwrap_or_default()
            } else { self.people.clone() };
        self.state = next.state;
        self.people = people;
        if !next.summary.is_null() { self.summary = next.summary; }
    }

    pub fn tasks(&self) -> Vec<Value> { self.state.get("tasks").and_then(Value::as_array).cloned().unwrap_or_default() }

    pub fn history(&self) -> Vec<Value> { self.state.get("history").and_then(Value::as_array).cloned().unwrap_or_default() }

    pub fn settings(&self) -> Value {
        self.state.get("settings").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}))
    }

    /// `calendarOutputEnabled()` — `settings().calendarOutputEnabled !== false`.
    pub fn calendar_output_enabled(&self) -> bool { self.settings().get("calendarOutputEnabled") != Some(&Value::Bool(false)) }

    /// `Number(settings().dueSoonDays)||30`.
    pub fn due_soon_days(&self) -> i64 {
        match self.settings().get("dueSoonDays") {
            Some(Value::Number(n)) => { let f = n.as_f64().unwrap_or(0.0); if f == 0.0 { 30 } else { f as i64 } }
            Some(Value::String(s)) => s.trim().parse::<f64>().ok().map(|f| if f == 0.0 { 30 } else { f as i64 }).unwrap_or(30),
            _ => 30,
        }
    }

    /// `defaultCalendarEnabled` — `!!settings().defaultCalendarEnabled`.
    pub fn default_calendar_enabled(&self) -> bool { js_truthy(self.settings().get("defaultCalendarEnabled").unwrap_or(&Value::Null)) }

    fn count(&self, k: &str) -> i64 {
        self.summary.get("counts").and_then(|c| c.get(k)).and_then(Value::as_i64).unwrap_or(0)
    }

    /// `accept`'s status line: `` `${counts.overdue||0} overdue ·
    /// ${(counts.today||0)+(counts.soon||0)} due soon` ``.
    pub fn status_line(&self) -> String {
        format!("{} overdue · {} due soon", self.count("overdue"), self.count("today") + self.count("soon"))
    }

    /// `summary.today` (the server's own local day) or the host's.
    pub fn summary_today(&self) -> String { summary_today_of(&self.summary) }
}

/// `(summary&&summary.today)||today()`.
pub fn summary_today_of(summary: &Value) -> String {
    match summary.get("today").and_then(Value::as_str) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => today_key(),
    }
}

/// `String(v==null?fallback||"" : v).trim()` (`maintenance-core.js:3`).
pub fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_string(),
        other => other.to_string(),
    }
}

/// JS `!!value`.
pub fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `dateKey(v)` — only a strict `YYYY-MM-DD` passes.
pub fn date_key(v: &Value) -> String {
    let s = text(v);
    let b = s.as_bytes();
    let ok = b.len() == 10 && b[4] == b'-' && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if ok { s } else { String::new() }
}

/// `new Date().getFullYear()-MM-DD` in the host's zone.
pub fn today_key() -> String {
    let z = crate::time::tz::Zone::load_default();
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let l = z.local(ms);
    format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `dateLabel(v)` — `toLocaleDateString(undefined,{month:"short",day:"numeric",year:"numeric"})`.
/// The kiosk locale is en-GB (`maintenance-core.js:5`), so the order is `24 Jun 2026`; an
/// unparseable key prints `—`.
pub fn date_label(v: &Value) -> String {
    let k = date_key(v);
    if k.is_empty() { return "—".into() }
    let (y, m, d) = split_key(&k);
    format!("{} {} {}", d, MONTHS[(m.clamp(1, 12) - 1) as usize], y)
}

fn split_key(k: &str) -> (i64, i64, i64) {
    let p: Vec<i64> = k.split('-').filter_map(|s| s.parse().ok()).collect();
    (p.first().copied().unwrap_or(0), p.get(1).copied().unwrap_or(1), p.get(2).copied().unwrap_or(1))
}

/// Days since 1970-01-01 for a proleptic Gregorian `YYYY-MM-DD` (H. Hinnant's civil algorithm).
fn days_from_key(k: &str) -> i64 {
    let (y0, m, d) = split_key(k);
    let y = if m <= 2 { y0 - 1 } else { y0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// `status(task,summary)` (`maintenance-core.js:6`): overdue / today / soon / later.
pub fn status(task: &Value, summary: &Value) -> &'static str {
    let today = summary.get("today").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(today_key);
    let soon = summary.get("dueSoonDays").and_then(Value::as_i64).unwrap_or(30);
    let day = date_key(task.get("nextDueOn").unwrap_or(&Value::Null));
    if day.is_empty() { return "later" }
    if day < today { return "overdue" }
    if day == today { return "today" }
    if days_from_key(&day) - days_from_key(&today) <= soon { "soon" } else { "later" }
}

/// `dueLabel(task,summary)` (`maintenance-core.js:7`).
pub fn due_label(task: &Value, summary: &Value) -> String {
    let kind = status(task, summary);
    let day = date_label(task.get("nextDueOn").unwrap_or(&Value::Null));
    if kind == "overdue" {
        let today = summary.get("today").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(today_key);
        let due = date_key(task.get("nextDueOn").unwrap_or(&Value::Null));
        let raw = days_from_key(&today) - days_from_key(&due);
        let diff = (raw as f64).round().max(1.0) as i64;
        return format!("Due {day} · {diff} day{} overdue", if diff == 1 { "" } else { "s" });
    }
    if kind == "today" { return format!("Due today · {day}") }
    format!("Due {day}")
}

/// `cadenceLabel(task)` — `Every {n} {unit}`.
pub fn cadence_label(v: &Value) -> String {
    let c = v.get("cadence").cloned().unwrap_or(Value::Null);
    let n = match c.get("every") {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    let n = if n == 0 { 1 } else { n };
    let unit = c.get("unit").and_then(Value::as_str).unwrap_or("months");
    format!("Every {n} {unit}")
}

/// `active(tasks)` — `state==="active"`, sorted by `nextDueOn` (localeCompare on ASCII keys).
pub fn active(tasks: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = tasks.iter().filter(|t| t.get("state").and_then(Value::as_str) == Some("active")).cloned().collect();
    out.sort_by(|a, b| text(a.get("nextDueOn").unwrap_or(&Value::Null)).cmp(&text(b.get("nextDueOn").unwrap_or(&Value::Null))));
    out
}

/// `taskPersonID(task)`.
pub fn task_person_id(task: &Value) -> String { text(task.get("responsiblePersonId").unwrap_or(&Value::Null)) }

/// `personFor(id)`.
pub fn person_for(people: &[Value], id: &str) -> Option<Value> {
    people.iter().find(|p| text(p.get("id").unwrap_or(&Value::Null)) == id).cloned()
}

/// `activePeople()` — `state==="active" && id && name`.
pub fn active_people(people: &[Value]) -> Vec<Value> {
    people.iter().filter(|p| p.get("state").and_then(Value::as_str) == Some("active")
        && !text(p.get("id").unwrap_or(&Value::Null)).is_empty()
        && !text(p.get("name").unwrap_or(&Value::Null)).is_empty()).cloned().collect()
}

/// `taskPersonLabel(task)`.
pub fn task_person_label(task: &Value, people: &[Value]) -> String {
    let id = task_person_id(task);
    if id.is_empty() { return String::new() }
    let person = person_for(people, &id);
    let snapshot = text(task.get("responsiblePersonNameSnapshot").unwrap_or(&Value::Null));
    let name = text(person.as_ref().and_then(|p| p.get("name")).unwrap_or(&Value::Null));
    let name = if name.is_empty() { if snapshot.is_empty() { "Former household member".into() } else { snapshot } } else { name };
    if person.and_then(|p| p.get("state").map(text)).as_deref() == Some("active") { name } else { format!("Former: {name}") }
}

/// `assignmentPeople()` — active people plus anyone a task still names.
pub fn assignment_people(people: &[Value], tasks: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for p in people {
        let id = text(p.get("id").unwrap_or(&Value::Null));
        if id.is_empty() || seen.contains(&id) { continue }
        let active = p.get("state").and_then(Value::as_str) == Some("active");
        if active || tasks.iter().any(|t| task_person_id(t) == id) {
            seen.insert(id);
            out.push(p.clone());
        }
    }
    out
}

/// `hasPersonUI()`.
pub fn has_person_ui(people: &[Value], tasks: &[Value]) -> bool {
    !active_people(people).is_empty() || tasks.iter().any(|t| !task_person_id(t).is_empty())
}

// ---- exact write bodies (`maintenance.js` call sites) ------------------------------------------

/// `mutate("/api/maintenance/settings",{dueSoonDays,defaultCalendarEnabled})`.
pub fn settings_body(days: i64, calendar: bool) -> Value { json!({"dueSoonDays": days, "defaultCalendarEnabled": calendar}) }

/// `{...draft, id}` — `JSON.stringify` drops an undefined `id`, so ADD has none.
pub fn task_body(draft: &Value, id: Option<&str>) -> Value {
    let mut o = draft.as_object().cloned().unwrap_or_default();
    if let Some(id) = id { o.insert("id".into(), Value::String(id.to_string())); }
    Value::Object(o)
}

/// `mutate("/api/maintenance/tasks/complete",{id,completedOn})`.
pub fn complete_body(id: &str, on: &str) -> Value { json!({"id": id, "completedOn": on}) }

/// `{id}` for archive / delete / restore-by-id, and `{id,nextDueOn}` for restore/reschedule.
pub fn id_body(id: &str) -> Value { json!({"id": id}) }
pub fn date_body(id: &str, next_due: &str) -> Value { json!({"id": id, "nextDueOn": next_due}) }

/// `enableCalendarOutput` → `{owner:"maintenance",enabled:true}`.
pub fn calendar_output_body() -> Value { json!({"owner": "maintenance", "enabled": true}) }

// ---- loopback calls ---------------------------------------------------------------------------

/// `load()` — `GET /api/maintenance`.
pub fn load(port: u16) -> Option<Value> {
    let bytes = crate::data::http::get(port, "/api/maintenance", 8 * 1024 * 1024).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// A PUBLIC write: `POST <path>` with the JSON body, returning the parsed response.
pub fn post(port: u16, path: &str, body: &Value) -> Option<Value> {
    post_reason(port, path, body).ok()
}

/// [`post`] keeping WHY it failed: `request()` rejects with the body's own `error` string
/// (`maintenance.js:46` paints it, else `Could not save maintenance task.`).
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
