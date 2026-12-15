//! F18 — CALENDAR WRITEBACK: the MODEL half (status, eligibility, dates, payloads, writes).
//!
//! ## Eligibility (1.5.26 `app/ui/js/calendar-writeback.js`)
//! * `calendarWritebackActiveCalendars` (`:24-27`): `status.enabled === true` and, per calendar,
//!   `writable === true && enabled !== false && !calendarWritebackCalendarBlocked`, where a
//!   calendar is blocked on `sync === "conflict" || sync === "attention-undiscovered" ||
//!   state === "conflict"` (`:19-22`).
//! * `calendarWritebackEventCapability` (`:52-82`): the event popup's section needs the cached
//!   `ev.writeback.candidate === true` plus a registry row with `writable === true`, then the
//!   blocked → `master-off` → `calendar-off` → `ready` ladder.
//! * `calendarWritebackMountDayAdd` (`:158-166`) inserts `+ Add event` when ANY active calendar
//!   exists — the day popup's own `writeback` flag follows exactly that rule.
//!
//! ## Payloads (`calendar-event-form.js:216-226`, `calendar-writeback.js:155-160`)
//! `{calUrl, title, desc, location, allDay, [uid], [occurrenceMs], startDate+endDate | startMs+endMs}`
//! in that key order, `uid` for every edit, `occurrenceMs` for an occurrence edit, and the
//! EXCLUSIVE end date for an all-day event. A date the calendar would normalize (Feb 31) yields
//! `NaN` in 1.5.26 and `JSON.stringify` sends `null` — reproduced, never "repaired".
//! Delete sends `{calUrl, uid}` to `/api/calendar/event/delete`.
//!
//! ## Writes (`calendar-writeback.js:38-46`; Go `http_routes_public_post.go:54-70`)
//! POST, `Content-Type: application/json`, `Accept: application/json`, `X-Dashboard-Token` only
//! when the caller holds one. create/update/occurrence/series are PUBLIC unless the registry sets
//! `requirePin`; `/api/calendar/event/delete` is ALWAYS token-gated
//! (`http_routes_post_calendar.go:44`), which is why 1.5.26 offers Delete only once
//! `deleteAllowed` (a Dashboard Control PIN is configured).
use std::sync::Mutex;

use serde_json::Value;

use crate::data::model::CalendarEvent;
use crate::data::http;
use crate::time::tz::Zone;

use super::msgopts;

pub const STATUS_PATH: &str = "/api/calendar/writeback/status";
pub const CREATE: &str = "/api/calendar/event/create";
pub const UPDATE: &str = "/api/calendar/event/update";
pub const OCCURRENCE_UPDATE: &str = "/api/calendar/event/occurrence/update";
pub const SERIES_UPDATE: &str = "/api/calendar/event/series/update";
pub const DELETE: &str = "/api/calendar/event/delete";
/// `calendarWritebackConfirm`'s skip (`calendar-writeback.js:156`); public unless `requirePin`
/// (`http_routes_public_post.go:54`).
pub const SKIP_OCCURRENCE: &str = "/api/calendar/event/skip-occurrence";
/// `calendarWritebackRequest`'s fallback when the server body carries no `error` string.
pub const FAILED: &str = "Calendar change failed.";
/// The hint 1.5.26 paints instead of Delete when a PIN is required (`:144`).
pub const PIN_HINT: &str = "Set and unlock a Dashboard Control PIN to allow deleting one-time events.";

/// One registry row (`calendarWritebackStatus`'s `calendars[]`).
#[derive(Clone, Debug, Default)]
pub struct Cal {
    pub source: String,
    pub name: String,
    pub provider: String,
    pub writable: bool,
    pub enabled: bool,
    pub delete_allowed: bool,
    pub sync: String,
    pub state: String,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub enabled: bool,
    pub require_pin: bool,
    pub calendars: Vec<Cal>,
}

/// `calendarWritebackProviderLabel` (`:48-53`).
fn provider_label(p: &str) -> &'static str {
    match p.to_ascii_lowercase().as_str() {
        "google" => "Google calendar",
        "caldav" => "iCloud / CalDAV",
        _ => "Private calendar",
    }
}

fn s_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}
fn b_of(v: &Value, k: &str) -> bool {
    matches!(v.get(k), Some(Value::Bool(true)))
}

pub fn parse_status(v: &Value) -> Status {
    let raw = v.get("calendars").and_then(Value::as_array).cloned().unwrap_or_default();
    let calendars = raw
        .iter()
        .filter_map(|c| {
            let source = s_of(c, "source");
            if source.is_empty() {
                return None;
            }
            let name = {
                let n = s_of(c, "name");
                let t = n.trim().to_string();
                if t.is_empty() { "Private calendar".to_string() } else { t }
            };
            Some(Cal {
                name,
                provider: provider_label(&s_of(c, "provider")).to_string(),
                writable: b_of(c, "writable"),
                enabled: c.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                delete_allowed: b_of(c, "deleteAllowed"),
                sync: s_of(c, "sync"),
                state: s_of(c, "state"),
                source,
            })
        })
        .collect();
    Status { enabled: b_of(v, "enabled"), require_pin: b_of(v, "requirePin"), calendars }
}

/// `calendarWritebackCalendarBlocked` (`:19-22`).
pub fn blocked(c: &Cal) -> bool {
    c.sync == "conflict" || c.sync == "attention-undiscovered" || c.state == "conflict"
}

/// `calendarWritebackActiveCalendars` (`:24-27`).
pub fn active(s: &Status) -> Vec<&Cal> {
    if !s.enabled {
        return Vec::new();
    }
    s.calendars.iter().filter(|c| c.writable && c.enabled && !blocked(c)).collect()
}

/// The event popup's READY-section capability (`calendarWritebackEventCapability`, `:52-82`).
#[derive(Clone, Debug, PartialEq)]
pub struct Cap {
    pub state: &'static str, // ready | conflict | repair-needed | master-off | calendar-off
    pub can_edit: bool,
    pub can_occurrence_edit: bool,
    pub can_series_edit: bool,
    pub can_skip: bool,
    pub occurrence_ms: i64,
    pub can_delete: bool,
    pub delete_requires_pin: bool,
}

impl Cap {
    fn blank(state: &'static str) -> Cap {
        Cap { state, can_edit: false, can_occurrence_edit: false, can_series_edit: false, can_skip: false, occurrence_ms: 0, can_delete: false, delete_requires_pin: false }
    }
    /// Any button this state paints (the popup's action row is empty otherwise).
    pub fn has_actions(&self) -> bool {
        self.can_edit || self.can_occurrence_edit || self.can_series_edit || self.can_skip || self.can_delete
    }
}

pub fn capability(wb: Option<&Value>, source: &str, status: &Status) -> Option<Cap> {
    let cached = wb?;
    if !b_of(cached, "candidate") {
        return None;
    }
    let cal = status.calendars.iter().find(|c| c.source == source)?;
    if !cal.writable {
        return None;
    }
    if blocked(cal) {
        return Some(Cap::blank(if cal.sync == "attention-undiscovered" { "repair-needed" } else { "conflict" }));
    }
    if !status.enabled {
        return Some(Cap::blank("master-off"));
    }
    if !cal.enabled {
        return Some(Cap::blank("calendar-off"));
    }
    let occ = cached.get("occurrenceMs").and_then(Value::as_i64).unwrap_or(0);
    let can_edit = b_of(cached, "canEdit");
    Some(Cap {
        state: "ready",
        can_edit,
        can_occurrence_edit: b_of(cached, "canOccurrenceEdit") && occ > 0,
        can_series_edit: b_of(cached, "canSeriesEdit"),
        can_skip: b_of(cached, "canSkip") && occ > 0,
        occurrence_ms: occ,
        can_delete: can_edit && cal.delete_allowed,
        delete_requires_pin: can_edit && !cal.delete_allowed,
    })
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);

/// The `uid` of the event whose popup the slot is showing (`eventPopup`'s own `ev`): the
/// writeback buttons are the popup's, and a press on one must resolve to THAT event. Set by
/// `evtap::open` (the only opener), cleared when a writeback surface opens.
static OPEN_EVENT: Mutex<Option<CalendarEvent>> = Mutex::new(None);

/// The popup's own event OBJECT (`showEventPopup(ev)` hands the object, not a uid).
pub fn mark_event(ev: &CalendarEvent) {
    if let Ok(mut g) = OPEN_EVENT.lock() {
        *g = Some(ev.clone());
    }
}
pub fn open_event() -> Option<CalendarEvent> {
    OPEN_EVENT.lock().ok()?.clone()
}

/// `calendarWritebackStatus()` — one GET of `/api/calendar/writeback/status`, cached until
/// [`invalidate`] (a successful save) or a failed read returns `None`.
///
/// FX58: this is the BLOCKING door (a press seam and tests); the popup-open path never calls it —
/// it reads [`cached`] and lets `kiosk::calcap` dial on the request lane.
pub fn status() -> Option<Status> {
    if let Ok(g) = STATUS.lock()
        && let Some(s) = g.as_ref() {
            return Some(s.clone());
        }
    let port = msgopts::port()?;
    let body = http::get(port, STATUS_PATH, 1 << 20).ok()?;
    let v: Value = serde_json::from_slice(&body).ok()?;
    let s = parse_status(&v);
    if let Ok(mut g) = STATUS.lock() {
        *g = Some(s.clone());
    }
    Some(s)
}

/// `calendarWritebackRefresh` drops the cached status (`:36-39`); the loop's own data poll then
/// reloads the event cache, which is what repaints the calendar and the popup.
pub fn invalidate() {
    if let Ok(mut g) = STATUS.lock() {
        *g = None;
    }
}

/// The registry as the last ANSWER left it, without dialling: `None` = nothing has answered yet
/// (`CALENDAR_WRITEBACK_STATUS===null`). FX58: the popup-open path reads ONLY this — a frame step
/// may never wait for the network.
pub fn cached() -> Option<Status> {
    STATUS.lock().ok()?.clone()
}

/// Adopt one lane answer into the cache (`calendarWritebackStatus`'s `CALENDAR_WRITEBACK_STATUS=
/// status`, `:14`). A FAILED read never reaches here: it leaves the slot as it was, so the next
/// popup open dials again — 1.5.26 caches `{enabled:false,calendars:[]}` on a failure, which paints
/// the same empty section but would hide a calendar that came back.
pub fn adopt(s: Status) {
    if let Ok(mut g) = STATUS.lock() {
        *g = Some(s);
    }
}

/// `calendarWritebackMountDayAdd` over the CACHED registry — the day popup's first frame asks
/// this (the answer is not in yet, so it paints no row) and its repaint asks it again.
pub fn day_add_now() -> bool {
    cached().map(|s| !active(&s).is_empty()).unwrap_or(false)
}

/// [`event_cap`] over the CACHED registry: `None` while the answer has not landed. Never dials.
pub fn event_cap_now(ev: &CalendarEvent) -> Option<Cap> {
    let st = cached()?;
    capability(ev.raw.get("writeback"), &s_of(&ev.raw, "calUrl"), &st)
}

/// `calendarWritebackMountDayAdd`: the day popup paints `+ Add event` when any calendar is active.
pub fn day_add() -> bool {
    status().map(|s| !active(&s).is_empty()).unwrap_or(false)
}

/// The event's writeback flag for the popup: a capability is what paints the actions section.
pub fn event_cap(ev: &CalendarEvent) -> Option<Cap> {
    let st = status()?;
    let src = s_of(&ev.raw, "calUrl");
    capability(ev.raw.get("writeback"), &src, &st)
}

// ---------------------------------------------------------------- dates (`calendar-event-form.js:2-20`)

fn pad2(n: i64) -> String {
    format!("{n:02}")
}
pub fn local_date(ms: i64, z: &Zone) -> String {
    let t = z.local(ms);
    format!("{}-{}-{}", t.year, pad2(t.month as i64), pad2(t.day as i64))
}
pub fn local_time(ms: i64, z: &Zone) -> String {
    let t = z.local(ms);
    format!("{}:{}", pad2(t.hour as i64), pad2(t.min as i64))
}

/// `calendarWritebackDateTime` (`:8-20`): a date `Date()` would normalize (Feb 31) is REJECTED, so
/// the payload sends JSON `null` exactly as 1.5.26's `JSON.stringify` does.
pub fn datetime_ms(date: &str, time: &str, z: &Zone) -> Option<i64> {
    let d: Vec<Option<i64>> = date.split('-').map(|p| p.parse().ok()).collect();
    let c: Vec<Option<i64>> = time.split(':').map(|p| p.parse().ok()).collect();
    if d.len() != 3 || c.len() != 2 || d.iter().any(Option::is_none) || c.iter().any(Option::is_none) {
        return None;
    }
    let (y, mo, da) = (d[0]?, d[1]?, d[2]?);
    let (hh, mi) = (c[0]?, c[1]?);
    if !(0..=23).contains(&hh) || !(0..=59).contains(&mi) {
        return None;
    }
    let ms = z.utc_from_local_pick(y, mo, da, hh, mi, 0, false);
    let back = z.local(ms);
    (back.year == y && back.month as i64 == mo && back.day as i64 == da).then_some(ms)
}

/// `exclusiveEndDate` (`:139-143`): the INCLUSIVE display day + 1.
pub fn exclusive_end(value: &str, z: &Zone) -> Option<String> {
    let p: Vec<Option<i64>> = value.split('-').map(|x| x.parse().ok()).collect();
    if p.len() != 3 {
        return None;
    }
    let ms = z.utc_from_local_pick(p[0]?, p[1]?, p[2]?, 0, 0, 0, false);
    Some(local_date(z.add_days_ms(ms, 1), z))
}

pub use super::calwrite_form::*;
