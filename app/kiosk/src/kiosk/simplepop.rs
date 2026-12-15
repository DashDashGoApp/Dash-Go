//! F6 — the small-modal popups' TRIGGERS, writes and dismissal: the shared runtime half of
//! [`crate::scene_build::simplepop`].
//!
//! Three surfaces, one seam:
//! * **health warnings** — `bindTripleTap(#stale, …, 700)` (`health-warning-actions.js:119-134`)
//!   reaches `openHealthWarningSilencePopup`; the four variants are
//!   [`simplepop_health::spec_for`]. A duration button POSTs `{key,minutes}` to
//!   `/api/health/warnings/silence` (`:40-48`), then closes. Cancel and `#popclose` close.
//! * **managed schedule** — `showEventPopup` opens it FIRST when the event carries valid
//!   `managedSchedule` metadata (`event-popup.js:54-60`); a shift/save/skip/restore POSTs
//!   `{ruleId,nominalDate,action,actualDate}` to `/api/household-schedules/override`
//!   (`managed-schedules-popup.js:99`).
//! * **app-calendar groups** — `showActionableAppCalendarGroupPopup` (`app-calendar-actions.js:187`)
//!   paints 1.5.26's pre-answer body and reads its one
//!   `GET /api/{chore-wheel,maintenance,routines}/day?date=…` on the lane ([`group_read`]); the rows
//!   are read-only here (toggling is the household apps' write path, not this popup's).
//!
//! NAMED GAPS, recorded rather than faked: "Open Dashboard Control" / "Edit recurring schedule"
//! and the group popups' `appgroup-open-action` target the CONTROL page, which the kiosk does not
//! mount; those buttons paint and dismiss exactly as 1.5.26 but do not navigate. The managed
//! popup's date input needs the OSK; the field paints and is inert.
use std::sync::Mutex;

use crate::data::DashboardData;
use crate::render::{Replay, Scene};
use crate::scene_build::simplepop::{self, Btn, SimplePopup, Spec};
use crate::scene_build::simplepop_dates::Day;
use crate::scene_build::simplepop_group;
use crate::scene_build::simplepop_health::{self, Entry};
use crate::scene_build::simplepop_managed::{self as man, Info};
use crate::scene_build::simplepop_writes::{self as writes, Target};
use crate::visual::styles::StyleTable;

use super::msgopts;
use super::overlay::{Overlay, OverlayKind, OverlaySlot};

// FX65: the group popup's opening day read, on the request lane (`app-calendar-actions.js:86`) — a
// `#[path]` child (like `simplepop_collision`) so the fold repaints the OPEN popup via its own state.
#[path = "simplepop_group_read.rs"]
pub(super) mod group_read;

/// `DEVICE_WARNING_SILENCEABLE_KEYS` (`display-health.js:55`).
const DEVICE_KEYS: [&str; 6] = ["storage", "clock", "config", "update", "postUpdate", "healthGuard"];

/// One open surface's live context: which kind, its button boxes and what a press means.
struct Ctx {
    kind: Kind,
    hits: Vec<(u16, [f64; 4])>,
}

#[derive(Clone)]
enum Kind {
    Health(Vec<Entry>),
    Managed { info: Info, title: String, when: String, message: String, locked: bool },
    Group {
        owner: String,
        label: String,
        action: String,
        date: Day,
        /// `today` at the moment the popup opened (the write's re-render needs it, `:91`).
        today: Day,
        payload: serde_json::Value,
        /// One entry per painted row, in the payload's order: Some(target) writes on press, None paints
        /// and does nothing (`simplepop_writes`). Produced by the same builder call that made `payload`.
        targets: Vec<Option<Target>>,
    },
}

static CTX: Mutex<Option<Ctx>> = Mutex::new(None);

fn port() -> Option<u16> {
    msgopts::port()
}

/// `ACTIVE_STALE_WARNINGS` from the kiosk's `/api/health` answer. The browser builds it from
/// `facts[]` + freshness clocks; the native model carries `warnings[].{key,level,message}`, so the
/// tier/silenceable split follows the SAME key policy and `ageMs` stays 0 (no age in that shape).
/// DIVERGENCE, recorded: a data-freshness entry the browser derives from its own clocks has no
/// native counterpart, so only server-reported warnings reach the popup.
pub fn health_entries(data: &DashboardData) -> Vec<Entry> {
    data.health
        .warnings
        .iter()
        .filter(|w| w.level == "degraded" || w.level == "failing")
        .map(|w| {
            let device = DEVICE_KEYS.contains(&w.key.as_str());
            Entry {
                key: if w.key.is_empty() { "device".into() } else { w.key.clone() },
                text: if w.message.is_empty() { format!("{} is {}", w.key, w.level) } else { w.message.clone() },
                tier: if device { "device".into() } else { "data".into() },
                silenceable: if device { w.level == "degraded" } else { true },
                age_ms: 0,
            }
        })
        .collect()
}

fn open(slot: &mut OverlaySlot, p: SimplePopup, kind: Kind) {
    let hits = p.hits.clone();
    slot.open(Overlay::new(OverlayKind::Simple, p.items, p.panel).with_dismiss(p.close));
    if let Ok(mut c) = CTX.lock() {
        *c = Some(Ctx { kind, hits });
    }
}

/// The health-warning popup, if the current entries reach one. False leaves the frame alone.
pub fn open_health(slot: &mut OverlaySlot, data: &DashboardData, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let Some(table) = table else { return false };
    let entries = health_entries(data);
    let Some(spec) = simplepop_health::spec_for(&entries) else { return false };
    let p = simplepop::build(&spec, table, base, rp);
    open(slot, p, Kind::Health(entries));
    true
}

/// The managed-schedule popup for an event whose metadata gate accepts it.
pub fn open_managed(slot: &mut OverlaySlot, info: Info, title: &str, when: &str, locked: bool, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let spec = if locked { man::locked_spec(title, when, &info) } else { man::spec(title, when, &info, "") };
    let p = simplepop::build(&spec, table, base, rp);
    open(slot, p, Kind::Managed { info, title: title.to_string(), when: when.to_string(), message: String::new(), locked });
    true
}

/// The group popup for `owner`, painted in 1.5.26's PRE-ANSWER state: the intro, the cell's own
/// titles as read-only rows (`appCalendarActionPendingRows`, `:13-22`) and the open action. The day
/// read leaves on the lane ([`group_read`]) and its answer repaints the body (`render(payload)`,
/// `:88`) — the press never waits for it. `title`/`when` come from the group table and the tapped day.
pub fn open_group(slot: &mut OverlaySlot, owner: &str, date: Day, titles: &[String], today: Day, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let Some((label, action)) = simplepop_group::info(owner) else { return false };
    // FX65: no payload yet — the body 1.5.26 commits before the read answers; `titles` is the cell's own list (`events`).
    let (spec, targets) = group_spec(owner, label, action, &date.long(), &serde_json::Value::Null, date, today, titles);
    let p = simplepop::build(&spec, table, base, rp);
    open(slot, p, Kind::Group { owner: owner.to_string(), label: label.to_string(), action: action.to_string(), date, today, payload: serde_json::Value::Null, targets });
    let _ = group_read::begin(owner, date);
    true
}

/// The popup's spec AND the write target of each painted row — one call, one payload walk, so a
/// row's press id can never point at another row's identifier.
fn group_spec(owner: &str, label: &str, action: &str, when: &str, payload: &serde_json::Value, date: Day, today: Day, titles: &[String]) -> (Spec, Vec<Option<Target>>) {
    match owner {
        "chore-wheel" => simplepop_group::chores_spec(label, action, when, payload, date, today, titles),
        "maintenance" => simplepop_group::maintenance_spec(label, action, when, payload, date, today, titles),
        // Routines have no row route in 1.5.26: the popup shows progress, the tracker page writes it.
        _ => (simplepop_group::routines_spec(label, action, when, payload), Vec::new()),
    }
}

/// Rebuild the group popup from `payload` and make it the live surface, kind included: after a
/// write the cached payload and row targets are the point, not just the pixels.
fn repaint_group(slot: &mut OverlaySlot, owner: &str, label: &str, action: &str, date: Day, payload: &serde_json::Value, today: Day, table: &StyleTable, base: &Scene, rp: &mut Replay) {
    let (spec, targets) = group_spec(owner, label, action, &date.long(), payload, date, today, &[]);
    let p = simplepop::build(&spec, table, base, rp);
    let hits = p.hits.clone();
    slot.open(Overlay::new(OverlayKind::Simple, p.items, p.panel).with_dismiss(p.close));
    if let Ok(mut c) = CTX.lock()
        && let Some(c) = c.as_mut() {
            c.kind = Kind::Group { owner: owner.to_string(), label: label.to_string(), action: action.to_string(), date, today, payload: payload.clone(), targets };
            c.hits = hits;
        }
}

/// One row press: the POST, then the repaint from the answer's own day.
#[allow(clippy::too_many_arguments)]
fn group_write(_slot: &mut OverlaySlot, owner: &str, label: &str, action: &str, date: Day, today: Day, target: &Target, _table: &StyleTable, _base: &Scene, _rp: &mut Replay) {
    let _ = (owner, label, action, today);
    let (path, body) = writes::request(target, &date.iso(), &today.iso());
    // FX51: the POST leaves on the popup's lane; the answer (`next.day || next`) is adopted per frame
    // by [`adopt`], which repaints the rows from the server's own projection.
    if super::simplepop_lane::busy() {
        return;
    }
    super::simplepop_lane::begin_group(path.to_string(), body);
}

/// One press at `(x, y)` while a simple popup is open. Consumes it exactly as the slot would —
/// inside the panel a button fires, anywhere else the surface closes.
pub fn tap(slot: &mut OverlaySlot, x: f64, y: f64, z: &crate::time::tz::Zone, now_ms: i64, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let Some(o) = slot.active() else { return false };
    if o.kind() != OverlayKind::Simple {
        return false;
    }
    let inside = o.hit(x, y) && !o.on_close(x, y);
    let id = inside.then(|| CTX.lock().ok().and_then(|c| c.as_ref().and_then(|c| c.hits.iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| *i)))).flatten();
    let ctx = CTX.lock().ok().and_then(|c| c.as_ref().map(|c| c.kind.clone()));
    let (Some(id), Some(ctx)) = (id, ctx) else {
        if !inside {
            close(slot);
        }
        return true;
    };
    if !act(slot, id, &ctx, z, now_ms, table, base, rp) {
        close(slot);
    }
    true
}

fn close(slot: &mut OverlaySlot) {
    slot.close();
    if let Ok(mut c) = CTX.lock() {
        *c = None;
    }
    // FX65: the day read is aborted with the surface (`appCalendarActionAbortable`, `:23-30`).
    group_read::cancel();
}

/// Run one button. False = close afterwards; true = the popup stays open (it repainted).
#[allow(clippy::too_many_arguments)]
fn act(slot: &mut OverlaySlot, id: u16, ctx: &Kind, _z: &crate::time::tz::Zone, _now_ms: i64, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    match ctx {
        Kind::Health(entries) => {
            if let Some(minutes) = simplepop_health::duration_of(id) {
                let Some(e) = entries.iter().find(|e| e.silenceable) else { return false };
                // The POST is out on the lane: the popup STAYS (1.5.26 closes it in the `.then`).
                let _ = repaint_health(slot, entries, table, base, rp);
                let _ = silence(&e.key, minutes);
                return true;
            }
            false
        }
        Kind::Managed { info, title, when, message, locked } => managed_act(slot, id, info, title, when, message, *locked, table, base, rp),
        Kind::Group { owner, label, action, date, today, payload, targets } => {
            let Some(table) = table else { return false };
            // A row press writes FIRST and repaints from the answer — `render(next.day || next)`
            // (`app-calendar-actions.js:91,118,126`) — so there is no follow-up GET and a rejected
            // write leaves the painted rows exactly as they were.
            if let Some(idx) = id.checked_sub(writes::ROW_BASE) {
                let Some(Some(target)) = targets.get(idx as usize) else {
                    // A row the server never identified paints and cannot write; so does an id past
                    // the end of the row list.
                    return true;
                };
                let target = target.clone();
                group_write(slot, owner, label, action, *date, *today, &target, table, base, rp);
                return true;
            }
            // `appgroup-open-action` only navigates (`:80-81`): it never re-renders the body, so a
            // popup still holding the pre-answer (or the failed) body keeps exactly what it paints.
            if payload.is_null() {
                return true;
            }
            repaint_group(slot, owner, label, action, *date, payload, *today, table, base, rp);
            true
        }
    }
}

fn repaint_health(slot: &mut OverlaySlot, entries: &[Entry], table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let Some(table) = table else { return false };
    let Some(spec) = simplepop_health::spec_for(entries) else { return false };
    let p = simplepop::build(&spec, table, base, rp);
    let hits = p.hits.clone();
    slot.open(Overlay::new(OverlayKind::Simple, p.items, p.panel).with_dismiss(p.close));
    if let Ok(mut c) = CTX.lock()
        && let Some(c) = c.as_mut() {
            c.hits = hits;
        }
    true
}

/// `postHealthWarningSilence` (`health-warning-actions.js:40-48`): `{key,minutes}`, no token, on the
/// lane (FX51) — the popup closes when the answer lands, not when the press is handled.
fn silence(key: &str, minutes: u32) -> bool {
    if port().is_none() || super::simplepop_lane::busy() {
        return false;
    }
    super::simplepop_lane::begin_health(key.to_string(), minutes)
}

#[allow(clippy::too_many_arguments)]
fn managed_act(slot: &mut OverlaySlot, id: u16, info: &Info, title: &str, when: &str, message: &str, locked: bool, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    // 1.5.26 (`managed-schedules-popup.js`): `Done` is `closeScrim` and nothing else (`:106`); the
    // locked surface's `Open Dashboard Control` (`:89`) and `Edit recurring schedule` (`:107`,
    // `:126`) both run `managedScheduleOpenControl()` (`:36-53`) — close the popup, open Dashboard
    // Control and land on the Household Schedules card. A press outside the popup still dismisses.
    if id == man::ACT_DONE {
        return false;
    }
    if locked || id == man::ACT_UNLOCK || id == man::ACT_EDIT {
        super::managed_control::request();
        return false; // `closeScrim()` inside `managedScheduleOpenControl` (`:37`)
    }
    let (action, actual) = if let Some(off) = man::shift_of(id) {
        ("move", Some(info.actual.unwrap_or(info.nominal).add(off)))
    } else {
        match id {
            man::ACT_SAVE => ("move", Some(info.actual.unwrap_or(info.nominal))),
            man::ACT_SKIP => ("skip", None),
            man::ACT_RESTORE => ("clear", None),
            _ => return false,
        }
    };
    let Some(table) = table else { return false };
    let _ = message;
    // FX51: `commit` paints `Saving schedule adjustment…` and awaits the POST (`:96-99`); the answer
    // is adopted per frame ([`adopt`]), which closes the panel on success or paints the failure line.
    if super::simplepop_lane::busy() {
        return true;
    }
    let msg = man::SAVING.to_string();
    let spec = man::spec(title, when, info, &msg);
    let p = simplepop::build(&spec, table, base, rp);
    let hits = p.hits.clone();
    slot.open(Overlay::new(OverlayKind::Simple, p.items, p.panel).with_dismiss(p.close));
    if let Ok(mut c) = CTX.lock()
        && let Some(c) = c.as_mut() {
            c.hits = hits;
            if let Kind::Managed { message, .. } = &mut c.kind {
                *message = msg;
            }
        }
    super::simplepop_lane::begin_managed(info.clone(), action.to_string(), actual);
    true
}

/// The buttons an open managed popup paints — for tests and operators.
pub fn managed_buttons(i: &Info, locked: bool) -> Vec<Btn> {
    let spec = if locked { man::locked_spec("", "", i) } else { man::spec("", "", i, "") };
    spec.blocks.iter().flat_map(|b| match b {
        crate::scene_build::simplepop::Block::Buttons { buttons, .. } => buttons.clone(),
        _ => Vec::new(),
    }).collect()
}

/// FX51: fold one answer off the popup lane into the OPEN surface.
///
/// * health — success closes the popup (`:44-48` closes after the POST); a failure keeps it, which is
///   the closest native truth (1.5.26 would paint `setHealthWarningPopupStatus`, and this popup has
///   no status node — recorded divergence);
/// * managed — success closes (`closeScrim()` after the refresh, `:99-107`); a failure paints
///   `Unlock Dashboard Control, then try again.` for a locked/token answer, else the server's own
///   line, with the panel up (`:109-113`);
/// * a group row — the answer IS the new day: `render(next.day || next)` (`app-calendar-actions.js:91`).
///   A rejected write repaints nothing: the rows keep the state the server is still claiming
///   (recorded divergence — 1.5.26 draws the server's message in the row).
#[path = "simplepop_collision.rs"]
mod collision;

pub(super) fn adopt(slot: &mut OverlaySlot, done: super::simplepop_lane::Done, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let kind = CTX.lock().ok().and_then(|c| c.as_ref().map(|c| c.kind.clone()));
    let Some(kind) = kind else { return false };
    match (done, kind) {
        (super::simplepop_lane::Done::Health(Ok(_)), _) => {
            close(slot);
            true
        }
        (super::simplepop_lane::Done::Health(Err(m)), Kind::Health(entries)) => {
            let _ = m;
            repaint_health(slot, &entries, table, base, rp)
        }
        // A successful override: `closeScrim()`, UNLESS the server reports `adjustment.collision`
        // (`managed-schedules-popup.js:100-108`) — that arm lives in `simplepop_collision`.
        (super::simplepop_lane::Done::Managed(Ok(v)), Kind::Managed { info, title, when, locked, .. }) => {
            collision::fold(slot, Ok(v), &info, &title, &when, locked, table, base, rp)
        }
        (super::simplepop_lane::Done::Managed(Err(m)), Kind::Managed { info, title, when, locked, .. }) => {
            let text = if m.to_lowercase().contains("locked") || m.to_lowercase().contains("unlock") || m.to_lowercase().contains("token") {
                man::UNLOCK_AGAIN.to_string()
            } else {
                m
            };
            let Some(table) = table else { return false };
            let spec = man::spec(&title, &when, &info, &text);
            let p = simplepop::build(&spec, table, base, rp);
            let hits = p.hits.clone();
            slot.open(Overlay::new(OverlayKind::Simple, p.items, p.panel).with_dismiss(p.close));
            if let Ok(mut c) = CTX.lock()
                && let Some(c) = c.as_mut() {
                    c.hits = hits;
                    if let Kind::Managed { message, .. } = &mut c.kind {
                        *message = text;
                    }
                }
            let _ = locked;
            true
        }
        (super::simplepop_lane::Done::Group(Ok(v)), Kind::Group { owner, label, action, date, today, .. }) => {
            let Some(table) = table else { return false };
            let next = v.get("day").cloned().unwrap_or(v);
            repaint_group(slot, &owner, &label, &action, date, &next, today, table, base, rp);
            true
        }
        _ => false,
    }
}

/// TEST witness: the open popup's painted hit boxes (screen-space rects, by press id).
pub fn witness_hits() -> Vec<(u16, [f64; 4])> {
    CTX.lock().ok().and_then(|g| g.as_ref().map(|c| c.hits.clone())).unwrap_or_default()
}

/// TEST witness: the group day reads still out, and how many answers the lane dropped as stale.
pub fn witness_group_reads() -> (usize, u64) {
    group_read::witness()
}