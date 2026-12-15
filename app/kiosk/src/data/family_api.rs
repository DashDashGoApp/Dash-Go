//! F15 — the Family Message Board's data contract: the `/api/family-board` payload, its EXACT write
//! bodies and the loopback calls, ported from 1.5.26 `app/ui/family-board.js` (tag v1.5.26).
//!
//! Route table (`family_board_http.go:1-100`, `http_routes_public_post.go:45`):
//! * PUBLIC reads — `GET /api/family-board`, `/api/family-board/summary`,
//!   `/api/family-board/inboxes`.
//! * PUBLIC writes (`handlePublicPost` runs BEFORE the dashboard token gate, so no PIN, no token) —
//!   `POST /api/family-board/{notes/acknowledge,settings,notes/add,notes/update,notes/archive,
//!   notes/restore,notes/delete}` (`familyBoardHouseholdAction`).
//! * PRIVATE inbox routes carry `X-DashGo-Inbox-Token` from `POST /api/family-board/inboxes/unlock`
//!   `{personId,pin}` (`family_board_inbox_http.go:34-60`); the unlock itself is public and the PIN
//!   is the body's `pin`. Everything private is under `/api/family-board/inboxes/*` or
//!   `/api/family-board/messages/*`.
//!
//! Bodies are literal JS objects (`request` → `JSON.stringify(payload)`), so the key ORDER here is
//! the order the gate compares byte-for-byte.
use serde_json::{json, Value};

use crate::layout::family_board as fb;
use crate::time::tz::Zone;

/// The response envelope `familyBoardResponse` builds: `{state, summary, inboxes}`.
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub state: Value,
    pub inboxes: Vec<Value>,
    pub summary: Value,
}

impl Board {
    pub fn from_value(v: &Value) -> Board {
        Board {
            state: v.get("state").cloned().filter(|x| x.is_object()).unwrap_or_else(|| v.clone()),
            inboxes: v.get("inboxes").and_then(Value::as_array).cloned().unwrap_or_default(),
            summary: v.get("summary").cloned().unwrap_or(Value::Null),
        }
    }

    /// `accept(response)`: `state.data = response.state || response`; the directory only replaces
    /// the cached one when the response carries an ARRAY (`Array.isArray(response.inboxes)`).
    pub fn apply(&mut self, v: &Value) {
        let next = Board::from_value(v);
        self.state = next.state;
        if v.get("inboxes").is_some_and(Value::is_array) { self.inboxes = next.inboxes; }
        if !next.summary.is_null() { self.summary = next.summary; }
    }

    pub fn notes(&self) -> Vec<Value> {
        self.state.get("notes").and_then(Value::as_array).cloned().unwrap_or_default()
    }

    pub fn settings(&self) -> Value {
        self.state.get("settings").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}))
    }

    /// `alertsEnabled()` — `!!settings().showUrgentAlertsOnDashboard`.
    pub fn alerts_enabled(&self) -> bool {
        self.settings().get("showUrgentAlertsOnDashboard").is_some_and(|v| match v {
            Value::Bool(b) => *b,
            Value::Null => false,
            Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0 && !n.as_f64().unwrap_or(0.0).is_nan(),
            Value::String(s) => !s.is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::Object(_) => true,
        })
    }

    /// `activeOrder(noteList())` — the float-free replay already committed in
    /// `tests/layout_family_board.rs`.
    pub fn active(&self) -> Vec<Value> { fb::active_order(&Value::Array(self.notes())) }
    pub fn archived(&self) -> Vec<Value> { fb::archive_order(&Value::Array(self.notes())) }
}

/// `emptyExpiration()` — the default draft choice (`{kind:"none",date:"",amount:"30",unit:"minutes"}`).
pub fn empty_expiration() -> Value {
    json!({"kind":"none","date":"","amount":"30","unit":"minutes"})
}

/// `expirationPayload(expiration)` (`family-board.js:29-35`), key order preserved:
/// date → `{kind,date}`; duration → `{kind,amount,unit}`; else `{kind: keep|none}`.
pub fn expiration_payload(exp: &Value) -> Value {
    let kind = exp.get("kind").and_then(Value::as_str).unwrap_or("none").to_string();
    match kind.as_str() {
        "date" => json!({"kind":"date","date":exp.get("date").cloned().unwrap_or_else(|| json!(""))}),
        "duration" => json!({
            "kind":"duration",
            "amount":exp.get("amount").cloned().unwrap_or_else(|| json!("")),
            "unit":exp.get("unit").cloned().unwrap_or_else(|| json!("")),
        }),
        "keep" => json!({"kind":"keep"}),
        _ => json!({"kind":"none"}),
    }
}

/// `mutate(endpoint,{text,priority,pinned,expiration,id})` (`family-board.js:100-112`) — the exact
/// add/update/restore body, keys in JS object order.
pub fn note_body(text: &str, priority: &str, pinned: bool, expiration: &Value, id: &str) -> Value {
    json!({
        "text": text,
        "priority": priority,
        "pinned": pinned,
        "expiration": expiration_payload(expiration),
        "id": id,
    })
}

/// `mutate("/api/family-board/notes/acknowledge",{id})` / archive / delete — `{id}` and nothing else.
pub fn id_body(id: &str) -> Value { json!({"id": id}) }

/// `mutate("/api/family-board/settings",{showUrgentAlertsOnDashboard:…})`.
pub fn settings_body(on: bool) -> Value { json!({"showUrgentAlertsOnDashboard": on}) }

/// `request("/api/family-board/inboxes/unlock",{personId,pin})`.
pub fn unlock_body(person_id: &str, pin: &str) -> Value { json!({"personId": person_id, "pin": pin}) }

/// `request("/api/family-board/inboxes/lock",{})`.
pub fn empty_body() -> Value { json!({}) }

/// `request("/api/family-board/messages",{recipientPersonId,text,priority})`.
pub fn message_body(recipient: &str, text: &str, priority: &str) -> Value {
    json!({"recipientPersonId": recipient, "text": text, "priority": priority})
}

/// `request("/api/family-board/messages/"+id+"/"+action,{})` — path helper, `encodeURIComponent`'d id.
pub fn message_path(id: &str, action: &str) -> String {
    format!("/api/family-board/messages/{}/{action}", encode_uri(id))
}

/// `encodeURIComponent` for the id characters the board mints (`fb_<digits>`) and anything else an
/// operator may have written: unreserved `A-Za-z0-9-_.!~*'()` pass through, the rest is UTF-8 %XX.
pub fn encode_uri(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')');
        if keep { out.push(b as char); } else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}

// ---- loopback calls ---------------------------------------------------------------------------

/// `load()` — `GET /api/family-board` (`family-board.js:97`).
pub fn load(port: u16) -> Option<Value> {
    let bytes = crate::data::http::get(port, "/api/family-board", 4 * 1024 * 1024).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// `request()`'s throw when the answer carries no `error` string (`family-board.js:33-34`).
pub const UNAVAILABLE: &str = "Family Message Board is unavailable";

/// A PUBLIC write: `POST <path>` with the JSON body, returning the parsed response.
pub fn post(port: u16, path: &str, body: &Value) -> Option<Value> {
    post_reason(port, path, body).ok()
}

/// [`post`] keeping WHY it failed: 1.5.26's `request()` rejects with the body's own `error`
/// string, else [`UNAVAILABLE`] (`family-board.js:33-34`), and `mutate`'s catch paints it into
/// `#familyboard-status` (`:107-109`). A transport failure is the browser's opaque `TypeError`
/// there, so it gets the same fallback line.
pub fn post_reason(port: u16, path: &str, body: &Value) -> Result<Value, String> {
    let mut buf = serde_json::to_vec(body).map_err(|e| format!("encode: {e}"))?;
    buf.push(b'\n');
    let r = crate::data::http_auth::send(port, crate::data::http_auth::Method::Post, path, Some(&buf), &[], 4 * 1024 * 1024)
        .map_err(|_| UNAVAILABLE.to_string())?;
    let j: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if !(200..300).contains(&r.status) {
        return Err(err_line(&j));
    }
    Ok(j)
}

/// The `error` a failed answer carries, else [`UNAVAILABLE`].
pub fn err_line(j: &Value) -> String {
    j.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(UNAVAILABLE).to_string()
}

/// A PRIVATE inbox call: `POST <path>` plus `X-DashGo-Inbox-Token` (`request`'s header, `:36-44`).
pub fn post_token(port: u16, path: &str, body: &Value, token: &str) -> Option<Value> {
    post_token_reason(port, path, body, token).ok()
}

/// [`post_token`] keeping the failure line (`inboxMutate`'s catch, `:113-115`).
pub fn post_token_reason(port: u16, path: &str, body: &Value, token: &str) -> Result<Value, String> {
    let buf = serde_json::to_vec(body).map_err(|e| format!("encode: {e}"))?;
    let headers = [("X-DashGo-Inbox-Token", token)];
    let r = crate::data::http_auth::send(port, crate::data::http_auth::Method::Post, path, Some(&buf), &headers, 4 * 1024 * 1024)
        .map_err(|_| UNAVAILABLE.to_string())?;
    let j: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if !(200..300).contains(&r.status) {
        return Err(err_line(&j));
    }
    Ok(j)
}

/// `GET /api/family-board/inboxes/<id>` with the inbox token (`inboxLoad`, `:60`) — the ONE read
/// that needs a request header, so it speaks the same loopback framing as `data::http::get`
/// (literal 127.0.0.1, `Connection: close`, 200-only).
///
/// FX39: through `http_auth::send` (`Method::Get` carries the header and no body), which owns the
/// read budget and the TOTAL deadline — this copy ended in `read_to_end` with no read timeout, so a
/// server that accepted and never answered froze the family board's press for ever.
pub fn inbox_load(port: u16, person_id: &str, token: &str) -> Option<Value> {
    inbox_load_reason(port, person_id, token).ok()
}

/// [`inbox_load`] keeping the failure line: the read is awaited INSIDE `inboxUnlock`'s try
/// (`family-board.js:60,74`), so a failed load paints that catch's message.
pub fn inbox_load_reason(port: u16, person_id: &str, token: &str) -> Result<Value, String> {
    let path = format!("/api/family-board/inboxes/{}", encode_uri(person_id));
    let headers = [("X-DashGo-Inbox-Token", token)];
    let r = crate::data::http_auth::send(port, crate::data::http_auth::Method::Get, &path, None, &headers, 4 * 1024 * 1024)
        .map_err(|_| UNAVAILABLE.to_string())?;
    let j: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if !(200..300).contains(&r.status) {
        return Err(err_line(&j));
    }
    Ok(j)
}

// ---- labels -----------------------------------------------------------------------------------

/// `expirationLabel(value)` (`family-board-core.js`), 2.0.0's local-midnight rule (D35).
pub fn expiration_label(note: &Value, z: &Zone, now_ms: i64) -> String {
    fb::expiration_label(note.get("expiresAt").unwrap_or(&Value::Null), z, now_ms)
}

/// `archiveLabel(note)`.
pub fn archive_label(note: &Value, z: &Zone, now_ms: i64) -> String { fb::archive_label(note, z, now_ms) }

/// `privateMessageWhen(value)` — `date.toLocaleString(undefined,{month:"short",day:"numeric",
/// hour:"numeric",minute:"2-digit"})`; a missing/NaN stamp prints `Just now`.
pub fn private_when(stamp: i64, z: &Zone) -> String {
    if stamp <= 0 { return "Just now".into() }
    let l = z.local(stamp);
    let hour = if l.hour.is_multiple_of(12) { 12 } else { l.hour % 12 };
    let ampm = if l.hour < 12 { "AM" } else { "PM" };
    format!("{} {}, {}:{:02} {ampm}", MONTHS[(l.month as usize).clamp(1, 12) - 1], l.day, hour, l.min)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
