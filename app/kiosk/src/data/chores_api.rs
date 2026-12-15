//! F14 — the Chore Wheel's LOCAL SCHEDULE, fairness and payload helpers, ported op-for-op from
//! 1.5.26 `app/ui/chore-wheel-core.js` (tag v1.5.26) and the write contract of
//! `app/ui/chore-wheel.js` (`api("/api/chore-wheel", "POST", state.data)`).
//!
//! The server route is PUBLIC (F10 audit: `http_routes_post.go` runs `handlePublicPost` first, and
//! `/api/chore-wheel` is in it — no PIN, no token), so this module carries no auth: the caller hands
//! the body to `data::http` and reports the error line 1.5.26 would have shown.
//!
//! Faithfulness notes (each is a JS quirk the Rust keeps):
//! * `text(v)` is `String(v==null?"":v).trim()` — a JSON `null` and an absent key both become "".
//! * `clamp(v,lo,hi)` is `Math.max(lo, Math.min(hi, Number(v)||low))`: a non-number becomes `lo`.
//! * `stableHash` is FNV-1a over UTF-16 code units (`charCodeAt`), returned `>>> 0`.
//! * `chooseFairCandidate` decorates ONCE, sorts by (month load, last-assigned key, hash, id) and
//!   takes the first — the tie-break order is the fairness rule, not an implementation detail.
//! * A missing `cadence.anchorDate` falls back to the chore's `createdAt` date (`legacyAnchor`).
use serde_json::{json, Map, Value};

/// `DAY_NAMES` (`chore-wheel-core.js:4`).
pub const DAY_NAMES: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

fn as_array(v: Option<&Value>) -> &[Value] { v.and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[]) }
fn text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(other) => other.to_string().trim_matches('"').trim().to_string(),
    }
}
fn num(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}
fn clamp(v: Option<&Value>, low: i64, high: i64) -> i64 {
    let n = num(v).unwrap_or(low as f64);
    (n as i64).max(low).min(high)
}
fn slice_chars(s: &str, n: usize) -> String { s.chars().take(n).collect() }

/// `localDateKey(date)` for a civil (y, m, d) triple, 1-based month.
pub fn local_date_key(y: i64, m: i64, d: i64) -> String { format!("{y:04}-{m:02}-{d:02}") }
/// `validDateKey` — `/^\d{4}-\d{2}-\d{2}$/`.
pub fn valid_date_key(key: &str) -> bool {
    let b = key.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}
/// `dateFromKey` — the civil triple (12:00 local is irrelevant to these helpers).
pub fn date_parts(key: &str) -> (i64, i64, i64) {
    let p: Vec<i64> = key.split('-').map(|s| s.parse::<i64>().unwrap_or(0)).collect();
    (*p.first().unwrap_or(&1970), *p.get(1).unwrap_or(&1), *p.get(2).unwrap_or(&1))
}
/// Days since 1970-01-01 for a civil date (Hinnant's `days_from_civil`), matching `Date.UTC/86400000`.
pub fn day_index(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
/// `localDateKey` of a day index.
pub fn key_of_day_index(mut z: i64) -> String {
    z += 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    local_date_key(if m <= 2 { y + 1 } else { y }, m, d)
}
/// `addDays(key, n)` (`setDate(getDate()+n)`).
pub fn add_days(key: &str, n: i64) -> String {
    let (y, m, d) = date_parts(key);
    key_of_day_index(day_index(y, m, d) + n)
}
/// `date.getDay()` for a `YYYY-MM-DD` key.
pub fn weekday_of(key: &str) -> i64 {
    let (y, m, d) = date_parts(key);
    (day_index(y, m, d) + 4).rem_euclid(7) // 1970-01-01 was a Thursday
}

/// `cleanCadence`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cadence { pub kind: String, pub day: i64, pub every: i64, pub anchor: String }

impl Cadence {
    pub fn from_value(raw: Option<&Value>, created_at: &str) -> Cadence {
        let obj = raw.filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
        let kind = match text(obj.get("type")).as_str() {
            k @ ("daily" | "weekdays" | "weekly" | "days") => k.to_string(),
            _ => "daily".to_string(),
        };
        let anchor = {
            let a = text(obj.get("anchorDate"));
            if valid_date_key(&a) { a } else { legacy_anchor(created_at) }
        };
        Cadence { kind, day: clamp(obj.get("day"), 0, 6), every: clamp(obj.get("every"), 1, 365), anchor }
    }
    pub fn to_value(&self) -> Value {
        json!({ "type": self.kind, "day": self.day, "every": self.every, "anchorDate": self.anchor })
    }
    /// `cadenceText`.
    pub fn label(&self) -> String {
        match self.kind.as_str() {
            "weekly" => format!("Weekly · {}", DAY_NAMES[self.day.clamp(0, 6) as usize]),
            "days" => format!("Every {} days", self.every),
            "weekdays" => "Weekdays".to_string(),
            _ => "Daily".to_string(),
        }
    }
}

fn legacy_anchor(created_at: &str) -> String {
    let t = created_at.trim();
    if t.len() >= 10 && valid_date_key(&t[..10]) { t[..10].to_string() } else { "1970-01-01".to_string() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person { pub id: String, pub name: String }
#[derive(Clone, Debug, PartialEq)]
pub struct Chore { pub id: String, pub name: String, pub created_at: String, pub cadence: Cadence, pub effort: i64, pub eligible: Vec<String> }
#[derive(Clone, Debug, PartialEq)]
pub struct Assignment {
    pub id: String, pub date: String, pub chore_id: String, pub person_id: String, pub status: String,
    pub chore_name: String, pub person_name: String, pub source: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Settings { pub horizon_days: i64, pub calendar_output_enabled: bool }
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub schema: i64, pub revision: i64, pub people: Vec<Person>, pub chores: Vec<Chore>,
    pub assignments: Vec<Assignment>, pub settings: Settings,
}

impl State {
    /// `normalize(raw)` — the only constructor; the wire shape is exactly this object's `to_value`.
    pub fn normalize(raw: &Value) -> State {
        let empty = json!({});
        let source = if raw.is_object() { raw } else { &empty };
        let mut people = Vec::new();
        for item in as_array(source.get("people")) {
            let row = if item.is_object() { item } else { &empty };
            let id = text(row.get("id"));
            let name = slice_chars(&text(row.get("name")), 64);
            if id.is_empty() || name.is_empty() || people.iter().any(|p: &Person| p.id == id) { continue; }
            people.push(Person { id, name });
        }
        let ids: Vec<String> = people.iter().map(|p| p.id.clone()).collect();
        let mut chores = Vec::new();
        for item in as_array(source.get("chores")) {
            let row = if item.is_object() { item } else { &empty };
            let id = text(row.get("id"));
            let name = slice_chars(&text(row.get("name")), 96);
            if id.is_empty() || name.is_empty() || chores.iter().any(|c: &Chore| c.id == id) { continue; }
            let created_at = { let c = text(row.get("createdAt")); if c.is_empty() { "1970-01-01T00:00:00.000Z".into() } else { c } };
            let cadence = Cadence::from_value(row.get("cadence"), &created_at);
            let mut eligible: Vec<String> = Vec::new();
            for v in as_array(row.get("eligible")) {
                let e = text(Some(v));
                if ids.contains(&e) && !eligible.contains(&e) { eligible.push(e) }
            }
            chores.push(Chore { id, name, created_at, cadence, effort: clamp(row.get("effort"), 1, 3), eligible });
        }
        let mut assignments = Vec::new();
        for item in as_array(source.get("assignments")) {
            let row = if item.is_object() { item } else { &empty };
            let (id, date, chore_id, person_id) = (text(row.get("id")), text(row.get("date")), text(row.get("choreId")), text(row.get("personId")));
            if id.is_empty() || !valid_date_key(&date) || chore_id.is_empty() || person_id.is_empty()
                || assignments.iter().any(|a: &Assignment| a.id == id) { continue; }
            let status = match text(row.get("status")).as_str() { "completed" => "completed", "skipped" => "skipped", _ => "assigned" };
            assignments.push(Assignment {
                id, date, chore_id, person_id, status: status.to_string(),
                chore_name: slice_chars(&text(row.get("choreName")), 96),
                person_name: slice_chars(&text(row.get("personName")), 64),
                source: slice_chars(&text(row.get("source")), 24),
            });
        }
        let s = source.get("settings").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
        State {
            schema: 1,
            revision: num(source.get("revision")).unwrap_or(0.0).max(0.0).floor() as i64,
            people, chores, assignments,
            settings: Settings {
                horizon_days: clamp(s.get("horizonDays"), 1, 30),
                calendar_output_enabled: s.get("calendarOutputEnabled") != Some(&Value::Bool(false)),
            },
        }
    }

    /// The POST body 1.5.26 sends: `normalize`'s own output, key-for-key.
    pub fn to_value(&self) -> Value {
        let people: Vec<Value> = self.people.iter().map(|p| json!({ "id": p.id, "name": p.name })).collect();
        let chores: Vec<Value> = self.chores.iter().map(|c| json!({
            "id": c.id, "name": c.name, "createdAt": c.created_at, "cadence": c.cadence.to_value(),
            "effort": c.effort, "eligible": c.eligible,
        })).collect();
        let assignments: Vec<Value> = self.assignments.iter().map(|a| json!({
            "id": a.id, "date": a.date, "choreId": a.chore_id, "personId": a.person_id, "status": a.status,
            "choreName": a.chore_name, "personName": a.person_name, "source": a.source,
        })).collect();
        json!({
            "schema": self.schema, "revision": self.revision, "people": people, "chores": chores,
            "assignments": assignments,
            "settings": { "horizonDays": self.settings.horizon_days, "calendarOutputEnabled": self.settings.calendar_output_enabled },
        })
    }

    pub fn person(&self, id: &str) -> Option<&Person> { self.people.iter().find(|p| p.id == id) }
    pub fn chore(&self, id: &str) -> Option<&Chore> { self.chores.iter().find(|c| c.id == id) }

    /// `isDue(chore, key)`.
    pub fn is_due(chore: &Chore, key: &str) -> bool {
        let c = &chore.cadence;
        let wd = weekday_of(key);
        match c.kind.as_str() {
            "weekdays" => wd > 0 && wd < 6,
            "weekly" => wd == c.day,
            "days" => {
                let delta = day_index(date_parts(key).0, date_parts(key).1, date_parts(key).2)
                    - day_index(date_parts(&c.anchor).0, date_parts(&c.anchor).1, date_parts(&c.anchor).2);
                delta >= 0 && delta % c.every == 0
            }
            _ => true,
        }
    }
    pub fn due_chores<'a>(&'a self, key: &str) -> Vec<&'a Chore> { self.chores.iter().filter(|c| State::is_due(c, key)).collect() }
    /// `eligiblePeople` — an EMPTY `eligible` list means everyone.
    pub fn eligible_people<'a>(&'a self, chore: &Chore) -> Vec<&'a Person> {
        self.people.iter().filter(|p| chore.eligible.is_empty() || chore.eligible.contains(&p.id)).collect()
    }
    /// `assignmentFor(data, choreId, key)`.
    pub fn assignment_for(&self, chore_id: &str, key: &str) -> Option<&Assignment> {
        self.assignments.iter().find(|a| a.chore_id == chore_id && a.date == key)
    }
    /// `nextDue` — the first due chore with no assignment today.
    pub fn next_due(&self, key: &str) -> Option<&Chore> {
        self.due_chores(key).into_iter().find(|c| self.assignment_for(&c.id, key).is_none())
    }
}

/// `stableHash` (FNV-1a, UTF-16 code units, `>>> 0`).
pub fn stable_hash(value: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for u in value.encode_utf16() {
        hash ^= u as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}
/// `n.toString(36)` for a u32.
pub fn base36(mut n: u32) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 { return "0".into() }
    let mut out = Vec::new();
    while n > 0 { out.push(D[(n % 36) as usize]); n /= 36 }
    out.reverse();
    String::from_utf8(out).unwrap()
}
/// `assignmentID(chore,person,key)`.
pub fn assignment_id(chore: &Chore, person: &Person, key: &str) -> String {
    format!("a-{key}-{}", base36(stable_hash(&format!("{key}|{}|{}", chore.id, person.id))))
}

/// `choreIndexes`' fairness inputs for one key: the month load per person (skipped rows excluded),
/// the latest assignment date ≤ key per person, and the latest assignment per chore (`>` on
/// date, then id).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FairIndex { pub month_prefix: String, pub load: Vec<(String, i64)>, pub last_by_person: Vec<(String, String)>, pub last_by_chore: Vec<(String, String, String, String)> }

impl FairIndex {
    pub fn build(st: &State, key: &str) -> FairIndex {
        let prefix: String = key.chars().take(7).collect();
        let mut ix = FairIndex { month_prefix: prefix.clone(), ..Default::default() };
        let load = |ix: &FairIndex, id: &str| ix.load.iter().find(|(p, _)| p == id).map(|(_, v)| *v).unwrap_or(0);
        for a in &st.assignments {
            if a.status == "skipped" { continue; }
            let effort = st.chore(&a.chore_id).map(|c| c.effort.clamp(1, 3)).unwrap_or(1);
            if a.date.chars().take(7).collect::<String>() == prefix {
                let v = load(&ix, &a.person_id) + effort;
                match ix.load.iter_mut().find(|(p, _)| *p == a.person_id) {
                    Some(slot) => slot.1 = v,
                    None => ix.load.push((a.person_id.clone(), v)),
                }
            }
            let prior = ix.last_by_person.iter().find(|(p, _)| *p == a.person_id).map(|(_, d)| d.clone()).unwrap_or_default();
            if a.date.as_str() <= key && a.date > prior {
                match ix.last_by_person.iter_mut().find(|(p, _)| *p == a.person_id) {
                    Some(slot) => slot.1 = a.date.clone(),
                    None => ix.last_by_person.push((a.person_id.clone(), a.date.clone())),
                }
            }
            let cur = ix.last_by_chore.iter().find(|(c, _, _, _)| *c == a.chore_id).cloned();
            let better = match &cur {
                None => true,
                Some((_, d, id, _)) => a.date > *d || (a.date == *d && a.id > *id),
            };
            if better {
                let row = (a.chore_id.clone(), a.date.clone(), a.id.clone(), a.person_id.clone());
                match ix.last_by_chore.iter_mut().find(|(c, _, _, _)| *c == a.chore_id) {
                    Some(slot) => *slot = row,
                    None => ix.last_by_chore.push(row),
                }
            }
        }
        ix
    }
    pub fn load_of(&self, id: &str) -> i64 { self.load.iter().find(|(p, _)| p == id).map(|(_, v)| *v).unwrap_or(0) }
    pub fn last_of(&self, id: &str) -> String { self.last_by_person.iter().find(|(p, _)| p == id).map(|(_, d)| d.clone()).unwrap_or_default() }
    pub fn prior_person(&self, chore_id: &str) -> Option<String> { self.last_by_chore.iter().find(|(c, _, _, _)| c == chore_id).map(|(_, _, _, p)| p.clone()) }
}

/// `chooseFairCandidate(data, chore, key, excludeId, index)`.
pub fn choose_fair_candidate<'a>(st: &'a State, ix: &FairIndex, chore: &Chore, key: &str, exclude: &str) -> Option<&'a Person> {
    let candidates = st.eligible_people(chore);
    if candidates.is_empty() { return None }
    let prior = ix.prior_person(&chore.id);
    let not_prior: Vec<&Person> = candidates.iter().copied().filter(|p| prior.as_deref() != Some(p.id.as_str())).collect();
    let mut pool: Vec<&Person> = not_prior.iter().copied().filter(|p| p.id != exclude).collect();
    if pool.is_empty() { pool = candidates.iter().copied().filter(|p| p.id != exclude).collect(); }
    if pool.is_empty() { pool = candidates; }
    let mut rows: Vec<(i64, String, u32, String, &Person)> = pool.into_iter().map(|p| {
        (ix.load_of(&p.id), ix.last_of(&p.id), stable_hash(&format!("{key}|{}|{}", chore.id, p.id)), p.id.clone(), p)
    }).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
    rows.first().map(|r| r.4)
}

/// `makeAssignment(chore, person, key, source)`.
pub fn make_assignment(chore: &Chore, person: &Person, key: &str, source: &str) -> Assignment {
    Assignment {
        id: assignment_id(chore, person, key), date: key.to_string(), chore_id: chore.id.clone(),
        chore_name: chore.name.clone(), person_id: person.id.clone(), person_name: person.name.clone(),
        status: "assigned".into(), source: if source.is_empty() { "manual".into() } else { source.into() },
    }
}

/// `recentAssignments(data, limit)` — history rows, newest date first then id.
pub fn recent_assignments(st: &State, limit: usize) -> Vec<&Assignment> {
    let mut rows: Vec<&Assignment> = st.assignments.iter().collect();
    rows.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
    rows.truncate(limit.max(1));
    rows
}

/// The POST body for a spin's write: 1.5.26 pushes `makeAssignment(...)` onto `state.data.assignments`
/// and POSTs `core.normalize(state.data)` — this is that exact Value.
pub fn spin_write_body(st: &State, chore: &Chore, person: &Person, key: &str) -> (State, Value) {
    let mut next = st.clone();
    next.assignments.push(make_assignment(chore, person, key, "spin"));
    let next = State::normalize(&next.to_value());
    let body = next.to_value();
    (next, body)
}

/// A `Value` object's keys in insertion order, for tests that pin the body shape.
pub fn keys(v: &Value) -> Vec<String> { v.as_object().map(|m: &Map<String, Value>| m.keys().cloned().collect()).unwrap_or_default() }

/// The `/api/chore-wheel` route path (`chore-wheel.js` `api("/api/chore-wheel")`).
pub const PATH: &str = "/api/chore-wheel";

/// `openChoreWheel`'s GET: `core.normalize(await api("/api/chore-wheel"))` — the payload IS the
/// state object, so the caller normalizes it (`State::normalize`).
pub fn http_load(port: u16) -> Result<Value, String> {
    let raw = crate::data::http::get(port, PATH, 1 << 20).map_err(|e| e.0)?;
    serde_json::from_slice(&raw).map_err(|e| format!("chore-wheel json: {e}"))
}

/// `saveChange`'s POST: `api("/api/chore-wheel", "POST", state.data)` returns the NEW state, which
/// 1.5.26 immediately re-normalizes. The response is returned as-is; the caller normalizes.
pub fn http_save(port: u16, body: &Value) -> Result<Value, String> {
    let bytes = serde_json::to_vec(body).map_err(|e| format!("encode {PATH}: {e}"))?;
    let raw = crate::data::http::post_json(port, PATH, &bytes, 1 << 20).map_err(|e| e.0)?;
    serde_json::from_slice(&raw).map_err(|e| format!("chore-wheel json: {e}"))
}
