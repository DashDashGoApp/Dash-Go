//! FX65 — the app-calendar GROUP popup's opening DAY READ, off the frame thread.
//!
//! 1.5.26 opens the chores / maintenance / routines group popup through `popupOpenTransaction` and
//! paints its PRE-ANSWER body in the frame it commits: the intro (`Checking chores…` /
//! `Checking maintenance tasks…` / `Checking person-centered routine checklists…`), the calendar
//! cell's own titles as read-only `Checking…` rows (chores/maintenance) and the popup's
//! `appgroup-open-action` button. The day read then leaves and `render(payload)` replaces the body:
//!
//! ```js
//! appCalendarActionRequest("/api/chore-wheel/day?date="+…,null,read)
//!   .then(render).catch(error=>{if(error&&error.name==="AbortError")return;intro.textContent=…})
//! ```
//!
//! (`app-calendar-actions.js:73-186`.) The await never freezes the page, and the READ IS CANCELLED
//! when the popup closes (`appCalendarActionAbortable` → `ctx.onCancel(() => controller.abort())`,
//! `:23-30`; a WRITE is deliberately never aborted).
//!
//! The kiosk asked the same question with a BLOCKING `http::get` from the press seam
//! (`simplepop::group_payload`), so the press that opened the popup froze input, the clock and the
//! glass for the whole read — `CONNECT_TIMEOUT` 1.5 s plus the read's own budget
//! (`data/http.rs:13-15`). This module ports the await ([`crate::kiosk::req_lane`], the FX40 recipe):
//!
//! * the press paints the pre-answer body and hands the read to the request lane
//!   ([`begin`], called by `simplepop::open_group`);
//! * the frame step's [`poll`] folds the answer into the OPEN popup — `render(payload)` is the same
//!   `simplepop_group::*_spec` the pending body came from, now with the server's day;
//! * ONE read in flight per popup key ([`key`]): a second tap on the same chip while its read is
//!   out reuses it, exactly as `popupOpenTransaction`'s surface would;
//! * a new popup, or the popup closing, `bump()`s the lane ([`cancel`]) — 1.5.26's `abort()` — so a
//!   late answer can never paint over a surface that moved on;
//! * one `http::get`, so the read is bounded by the client's own `TOTAL_DEADLINE` (3 s): a dribbling
//!   server cannot hold the worker, let alone the frame thread.
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::Value;

use crate::kiosk::overlay::OverlaySlot;
use crate::kiosk::req_lane::{self, Lane};
use crate::render::{Replay, Scene};
use crate::scene_build::simplepop_dates::Day;
use crate::scene_build::simplepop_group;
use crate::visual::styles::StyleTable;

/// The body cap the blocking door read with — `1 << 20`.
const MAX_DAY: usize = 1 << 20;
/// The lane surface name; the popup key ([`key`]) adds the owner and the day.
const KEY: &str = "simplepop-group-day";

/// One answer off the group lane: the day projection `render(payload)` takes, or the sentence the
/// popup's `.catch` paints into the intro.
pub enum Reply {
    Day(Value),
    Failed(String),
}

/// Which popup the read belongs to: only THAT surface may adopt its answer. The key makes the
/// match exact (a leftover answer from a popup that moved on can never paint the next one).
#[derive(Clone)]
struct Armed {
    key: req_lane::Key,
    owner: String,
    date: Day,
}

static ARM: Mutex<Option<Armed>> = Mutex::new(None);

fn lane() -> MutexGuard<'static, Lane<Reply>> {
    static LANE: OnceLock<Mutex<Lane<Reply>>> = OnceLock::new();
    LANE.get_or_init(|| Mutex::new(Lane::new("spgday"))).lock().unwrap_or_else(|e| e.into_inner())
}

/// The key one popup's read holds: `owner@day` on the control port, so two stubs in one process can
/// never collide and a second tap on the SAME chip is refused while its read is out.
pub fn key(owner: &str, date: Day, port: u16) -> req_lane::Key {
    req_lane::key(&format!("{KEY}:{owner}:{}", date.iso()), port)
}

/// `appCalendarActionRequest("/api/{chore-wheel,maintenance,routines}/day?date=…")` (`:86,110,151`).
/// `encodeURIComponent(date)` is the identity on `YYYY-MM-DD`.
fn path(owner: &str, date: Day) -> String {
    let which = match owner {
        "chore-wheel" => "chore-wheel",
        "maintenance" => "maintenance",
        _ => "routines",
    };
    format!("/api/{which}/day?date={}", date.iso())
}

/// Arm the read for this popup and dial it unless the same popup's read is already out.
///
/// `false` = nothing was dialled (no control port, or no worker thread): the pre-answer body stays,
/// which is what a kiosk with no control server shows.
pub fn begin(owner: &str, date: Day) -> bool {
    let Some(port) = super::port() else { return false };
    let k = key(owner, date, port);
    let already = lane().busy(&k);
    // The pending body is already painted; record WHICH popup awaits this answer.
    if let Ok(mut g) = ARM.lock() {
        *g = Some(Armed { key: k.clone(), owner: owner.to_string(), date });
    }
    if already {
        return true; // the read already out IS this popup's answer
    }
    // A DIFFERENT group opened over the old popup: its read is cancelled (`abort()`), never adopted.
    lane().bump();
    dial(port, k, owner, date)
}

fn dial(port: u16, k: req_lane::Key, owner: &str, date: Day) -> bool {
    let p = path(owner, date);
    lane().submit(k, move || match crate::data::http::get(port, &p, MAX_DAY) {
        Ok(b) => match serde_json::from_slice::<Value>(&b) {
            Ok(v) => Reply::Day(v),
            Err(e) => Reply::Failed(format!("json: {e}")),
        },
        Err(e) => Reply::Failed(e.0),
    })
}

/// The popup closed (or another surface replaced it): 1.5.26's `ctx.onCancel(() => abort())`.
pub fn cancel() {
    if let Ok(mut g) = ARM.lock() {
        *g = None;
    }
    lane().bump();
}

/// The frame step's adoption: `render(payload)` into the popup that asked for it. `true` = the
/// picture moved.
pub fn poll(slot: &mut OverlaySlot, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let mut moved = false;
    loop {
        // `let … else`: the lane guard must not outlive the statement (the fold re-enters the
        // popup's own state, never the lane).
        let Some(l) = lane().poll() else { break };
        let Some(armed) = armed_for(&l.key) else { continue };
        moved |= fold(slot, &armed, l.reply, table, base, rp);
    }
    moved
}

/// Take the ARM iff it is THIS key's. An answer for a popup that has already moved on leaves the
/// next popup's arm alone (its own answer is still coming).
fn armed_for(key: &str) -> Option<Armed> {
    let mut g = ARM.lock().ok()?;
    if !g.as_ref().is_some_and(|a| a.key == key) {
        return None;
    }
    g.take()
}

/// `render(next.day || next)` is the WRITE's arm (`:91`); the READ's is plain `render(payload)`, so
/// the answer IS the day — no `day` unwrapping here (a `/day` answer has no `day` key).
fn fold(slot: &mut OverlaySlot, armed: &Armed, reply: Reply, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    // Only the surface ON THE GLASS may adopt: another popup mounted over this one ends its read
    // (`appCalendarActionAbortable`'s `ctx.onCancel`), and this `slot` is the authority on that.
    if slot.active().map(|o| o.kind()) != Some(crate::kiosk::overlay::OverlayKind::Simple) {
        return false;
    }
    let kind = super::CTX.lock().ok().and_then(|c| c.as_ref().map(|c| c.kind.clone()));
    let Some(super::Kind::Group { owner, label, action, date, today, .. }) = kind else { return false };
    if owner != armed.owner || date != armed.date {
        return false; // the popup moved on: this answer is not its
    }
    let Some(table) = table else { return false };
    match reply {
        Reply::Day(v) => {
            super::repaint_group(slot, &owner, &label, &action, date, &v, today, table, base, rp);
            true
        }
        Reply::Failed(m) => {
            // `.catch`: the intro becomes the sentence and the host keeps what it held.
            let text = sentence(&owner, &m);
            let spec = simplepop_group::failed_spec(&owner, &label, &action, &date.long(), &text, &[], date, today);
            let p = crate::scene_build::simplepop::build(&spec, table, base, rp);
            super::open(slot, p, super::Kind::Group { owner, label, action, date, today, payload: Value::Null, targets: Vec::new() });
            true
        }
    }
}

/// The `.catch` sentence. 1.5.26 paints `error.message || "<X> … unavailable."`, and
/// `appCalendarActionRequest` always carries a message: the server's own `error` for a non-2xx
/// (`:7`), else the transport's. A native transport line ("connect 127.0.0.1:…: Connection
/// refused") is no sentence for a household to read, so an answer with no `error` of its own falls
/// back to the popup's own `"<X> are unavailable."` — recorded divergence: 1.5.26's
/// `|| "Household action failed"` is what a bodiless rejection would show.
fn sentence(owner: &str, msg: &str) -> String {
    let tail = msg.split_once(": ").map(|(_, t)| t).unwrap_or("");
    if let Ok(v) = serde_json::from_str::<Value>(tail)
        && let Some(e) = v.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            return e.to_string();
        }
    match owner {
        "chore-wheel" => "Chores are unavailable.".into(),
        "maintenance" => "Maintenance is unavailable.".into(),
        _ => "Routine details are unavailable.".into(),
    }
}

/// TEST witness: how many reads are out, and how many answers the lane dropped as stale (a popup
/// that closed before its answer, or a group replaced by another).
pub fn witness() -> (usize, u64) {
    let g = lane();
    (g.inflight(), g.stats().dropped)
}
