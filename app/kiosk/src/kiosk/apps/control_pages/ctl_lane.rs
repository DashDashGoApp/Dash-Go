//! FX50 — the Dashboard Control console's REQUEST LANE: every loopback call the console makes runs
//! on one worker thread, so no press, card open or frame step waits for the wire.
//!
//! The console used to read and write through [`crate::data::auth::AuthClient`] (and
//! `calendars_api`) ON the frame thread: a card open or a button press froze the whole kiosk for the
//! round trip (tens to hundreds of ms on the device, worst 3 s), and the launcher's watchdog turns a
//! long enough stall into a `hang` strike. This module is [`crate::kiosk::req_lane`] specialised to
//! the console:
//!
//! * ONE lane per control-server port (`Lane::new("control")`), so a second console — or a second
//!   test stub in the same process — has its own worker, its own queue and its own in-flight slots.
//! * ONE request in flight per [`Site`] (`req_lane`'s key rule), which is 1.5.26's own lazy-card
//!   latch: `loadCtrlSection` marks `dataset.loaded="1"` only when the read RETURNS
//!   (`control-navigation.js:302-312`), so a re-open while the first read is still out must not dial
//!   twice. Writes pass `burst = true`, because a household can press the same toggle twice and
//!   1.5.26 posts both.
//! * The worker builds its OWN [`AuthClient`] from the port + the token copied at submit time (the
//!   real client is not borrowed across a request and never leaves the frame thread), so a `locked`
//!   answer still reaches the frame thread, which is what `Control::relock` is for.
//! * The frame thread picks answers up with one `try_recv` per frame — [`poll`] — from
//!   `tick_control`, and applies them through [`super::ctl_adopt`]. [`bump`] invalidates everything in
//!   flight when the console closes or re-opens, so a late answer can never land on the next session.
//!
//! Nothing here paints. What each answer MEANS is the adopt side's business, and 1.5.26 is its only
//! source: a card's first open paints its frame and no rows until the read returns
//! (`scene_build::control_set`'s `data-lazy`), a quick-action press paints its `ctrlMsg` intro line
//! BEFORE the POST (`control-system-actions.js:105`), and the PIN submit paints nothing at all while
//! the unlock is out (`control-location-lock.js:298`).
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::Value;

use crate::data::auth::{AuthClient, AuthError, Unlock};
use crate::data::control_api::{self, LockStatus};
use crate::kiosk::req_lane::{self, Lane};

/// Which console surface a request belongs to. ONE id per surface: the id is both the lane's key
/// (one request in flight per surface) and the tag the adopt side switches on.
pub type Site = u16;

// ---- the shell (apps/control.rs + its gate) ----------------------------------------------------
/// `GET /api/lock/status` — the open gate (`control-lifecycle.js:51-57`), and the Security card's
/// own re-read after a write.
pub const OPEN_LOCK: Site = 1;
/// `GET /api/status` — the Device-status card (`control-navigation.js:329`).
pub const STATUS: Site = 2;
/// `GET /api/doctor/status` — the Health-check card and the Diagnostics card.
pub const DOCTOR: Site = 3;
/// `POST /api/doctor {fix,plan}` — `runFullHealthCheck` (`control-status-health.js:118`).
pub const DOCTOR_RUN: Site = 4;
/// `POST /api/lock/unlock {pin}` (`control-location-lock.js:298`).
pub const UNLOCK: Site = 5;
/// `POST /api/lock/heartbeat {}` — the `every_open` keepalive (`control-lifecycle.js:13-17`).
pub const HEARTBEAT: Site = 6;
/// `POST /api/lock/revoke {}` — `closeCtrl`'s `every_open` revoke (`:86-90`).
pub const REVOKE: Site = 7;
/// The Overview quick actions that WRITE: `POST /api/calendars/sync {}` and
/// `POST /api/browser/restart {}` (`control-system-actions.js:105,121`).
pub const RUN_WRITE: Site = 8;

// ---- the Calendars page ------------------------------------------------------------------------
/// `GET /api/calendars/manage` — the `cals` card.
pub const CAL_MANAGE: Site = 0x20;
/// `GET /api/moon/status` — the Moon card.
pub const CAL_MOON: Site = 0x21;
/// `GET /api/cache/status` — the Event-cache card.
pub const CAL_CACHE: Site = 0x22;
/// `GET /api/cache/status` — the Calendar-source-health card.
pub const CAL_HEALTH: Site = 0x23;
/// `GET /api/household-schedules` — the Household Schedules card.
pub const CAL_SCHED: Site = 0x24;
/// A manager write, then `ctrlCalendarRefresh`'s re-read of the `cals` card.
pub const CAL_WRITE: Site = 0x25;
/// A Household Schedules write, then that card's own re-read.
pub const CAL_HSC_WRITE: Site = 0x26;
/// One Calendar-layout `postSettings` patch (the patch is applied optimistically, `:1-45`).
pub const CAL_LAYOUT: Site = 0x27;
/// `GET /api/calendars` — the Quick-visibility popup's list (`control-calendars.js:307`).
pub const CAL_LIST: Site = 0x2D;
/// A Quick-visibility chip's `POST /api/calendars/toggle {name,url}`.
pub const CV_WRITE: Site = 0x2E;
/// `Show all` / `Hide all`'s own `GET /api/calendars` (`ctrlCalendarSetAllVisibility`, `:300-306`).
/// Its own id, because the intent (`which way`) rides THIS answer and the popup's `CAL_LIST` read
/// may be in flight at the same time.
pub const CV_ALL_READ: Site = 0x2F;
/// The N `POST /api/calendars/toggle` bodies one `Show all`/`Hide all` owes, in ONE job so the
/// whole burst is ordered on the worker and the frame thread sees a single answer.
pub const CV_ALL_WRITE: Site = 0x53;

// ---- the System page (FX57) -------------------------------------------------------------------
// One id per ACTION, not one per card: every System write composes its `#ctrlmsg` line from the
// ANSWER (`control-updates.js:87-94`, `control-backups.js:108-111`), so the intent a write owes has
// to be tied to the request that produced it. A unique key per action is 1.5.26's own posture too:
// a second press of the SAME action while the first is out is refused (the lane's one-per-key rule),
// and two DIFFERENT actions in flight can never swap lines.
/// `GET /api/update/status` (`renderCtrlUpdateRestore`, `control-updates.js:287`).
pub const SYS_UPDATE: Site = 0x40;
/// `GET /api/system-update/status`.
pub const SYS_PKG: Site = 0x41;
/// `GET /api/terminal/status`.
pub const SYS_TERM: Site = 0x42;
/// `GET /api/action-history`.
pub const SYS_HIST: Site = 0x43;
/// `GET /api/update/log`.
pub const SYS_LOG_UPDATE: Site = 0x44;
/// `GET /api/logs?name=system-update`.
pub const SYS_LOG_PKG: Site = 0x45;
/// `GET /api/memory/status`.
pub const SYS_LOG_MEM: Site = 0x46;
/// `POST /api/update {}` (`control-updates.js:253`).
pub const SYS_W_UPDATE: Site = 0x47;
/// `POST /api/update/track/toggle {}` (`:47-56`).
pub const SYS_W_TRACK: Site = 0x48;
/// `POST /api/backup {}` (`control-backups.js:108`).
pub const SYS_W_BACKUP: Site = 0x49;
/// `POST /api/backup/prune {keep}` (`:111`).
pub const SYS_W_PRUNE: Site = 0x4A;
/// `POST /api/backup/restore {name}` (`:109`).
pub const SYS_W_RESTORE: Site = 0x4B;
/// `POST /api/backup/delete {name}` (`:110`).
pub const SYS_W_DELETE: Site = 0x4C;
/// `POST /api/system-update` with NO body (`control-system-actions.js:21`).
pub const SYS_W_SYSUP: Site = 0x4D;
/// `POST /api/reboot {}` (`:86`).
pub const SYS_W_REBOOT: Site = 0x4E;
/// `POST /api/poweroff {}` (`:131-133`).
pub const SYS_W_POWEROFF: Site = 0x4F;
/// `POST /api/terminal/open {}` (`control-terminal-profile.js:64`).
pub const SYS_W_TERM: Site = 0x50;
/// `POST /api/doctor {fix,plan}` from the Diagnostics card (`control-status-health.js:118`).
pub const SYS_W_DOCTOR: Site = 0x51;
/// `POST /api/diagnostics {}` (`control-calendars-logs.js:151`).
pub const SYS_W_DIAG: Site = 0x52;

// ---- the Display page (FX57) -----------------------------------------------------------------
/// `GET /api/themes` — the Theme card's catalogue (and the re-read after every theme write).
pub const DISP_THEMES: Site = 0x60;
/// `GET /config/settings.json` — the settings document the Display cards are built from.
pub const DISP_CONFIG: Site = 0x61;
/// `POST /api/settings` — one `postSettings()` patch (`applySettings` already ran).
pub const DISP_PATCH: Site = 0x62;
/// `POST /api/display/off {}`.
pub const DISP_OFF: Site = 0x63;
/// `POST /api/display/on {}`.
pub const DISP_ON: Site = 0x64;
/// `GET /api/weather/alerts` — the Weather card.
pub const DISP_WEATHER: Site = 0x65;
/// `GET /api/maps/status` — the Event maps card.
pub const DISP_MAPS: Site = 0x66;
/// A maps write (`prewarm`, `cleanup`, `clear-*`).
pub const DISP_MAPSW: Site = 0x67;
/// `POST /api/theme {name}`.
pub const DISP_THEME_W: Site = 0x68;
/// `POST /api/seasonal {enabled}`.
pub const DISP_SEASONAL: Site = 0x69;
/// `POST /api/theme/base {name}`.
pub const DISP_BASE: Site = 0x6A;

// ---- the Settings page (FX57) -----------------------------------------------------------------
/// `GET /api/lock/status` — the Security card's OWN read (never `OPEN_LOCK`: see `SET_REREAD`).
/// OT6: `GET /api/profile`'s site (`0x70`) went with the Performance-profile card.
pub const SET_SECURITY: Site = 0x71;
/// `GET /api/location`.
pub const SET_LOCATION: Site = 0x72;
/// `GET /api/household/people`.
pub const SET_PEOPLE: Site = 0x73;
/// `GET /api/todo/status` — the Lists card.
pub const SET_TODO: Site = 0x74;
/// `GET /api/geocode?q=…` — the Location editor's search.
pub const SET_GEO: Site = 0x75;
/// `POST /api/lock/config {timeout}`.
pub const SET_LOCKCFG: Site = 0x77;
/// Any `/api/household/people*` write.
pub const SET_PEOPLE_W: Site = 0x78;
/// `POST /api/location {lat,lon,city}`.
pub const SET_LOC_W: Site = 0x79;
/// `POST /api/lock/pin` / `/pin/set` / `/pin/remove`.
pub const SET_PIN: Site = 0x7A;
/// The lock status a CARD re-reads after a write. Its own id, because the console's `OPEN_LOCK`
/// gate owns `0x01`: a Security-card write's re-read must never be refused by — or refuse — the
/// gate's own lazy read (`Control::open`'s one-per-site key).
pub const SET_REREAD: Site = 0x7C;

/// The first id of the "write, then re-read THAT card" family; `+ card` is the card's own site.
pub const CAL_CARD_WRITE: Site = 0x30;

/// The site of a write that re-reads `card` (`renderCtrlMoon`/`renderCtrlCache` both re-run their
/// loader after a successful write).
pub fn card_write(card: usize) -> Site { CAL_CARD_WRITE + card as Site }

/// What came back. Every variant is owned data: the frame thread decides what it MEANS.
pub enum Out {
    /// a `/api/lock/status` document.
    Lock(LockStatus),
    /// the token client's answer (every authenticated read and write).
    Auth(Result<Value, AuthError>),
    /// the public calendar routes (`data::calendars_api`, no token client).
    Plain(Result<Value, String>),
    /// a void write (`data::settings_post`, `/api/lock/revoke`).
    Unit(Result<(), String>),
    /// `POST /api/lock/unlock`.
    Unlock(Result<Unlock, AuthError>),
}

/// One answer, tagged with the surface that asked.
pub struct Answer {
    pub site: Site,
    pub out: Out,
}

/// One lane per control-server port: the map holds `&'static Mutex` (leaked, one small entry per
/// port this process ever drives — one on the device) so a caller can hold the LANE's lock without
/// holding the map's.
fn lane(port: u16) -> MutexGuard<'static, Lane<(Site, Out)>> {
    static LANES: OnceLock<Mutex<HashMap<u16, &'static Mutex<Lane<(Site, Out)>>>>> = OnceLock::new();
    let cell = {
        let mut map = LANES.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
        *map.entry(port).or_insert_with(|| Box::leak(Box::new(Mutex::new(Lane::new("control")))))
    };
    cell.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hand one job to the worker. `burst` = this submit gets its OWN key, so it never refuses a second
/// press (1.5.26 posts every write; only a card's lazy READ is one-at-a-time).
fn submit<F>(port: u16, site: Site, burst: bool, job: F) -> bool
where
    F: FnOnce() -> Out + Send + 'static,
{
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let surface = if burst {
        format!("ctl{site}#{}", NEXT.fetch_add(1, Ordering::Relaxed))
    } else {
        format!("ctl{site}")
    };
    lane(port).submit(req_radio(&surface, port), move || (site, job()))
}

/// `req_lane::key`, spelled once so the shape cannot drift between sites.
fn req_radio(surface: &str, port: u16) -> String { req_lane::key(surface, port) }

/// The worker's private client: the console's port + the token as it stood at submit time.
fn client(port: u16, token: &str) -> AuthClient {
    let mut a = AuthClient::new(port);
    if !token.is_empty() {
        a.set_token(token);
    }
    a
}

/// `GET path` with the token attached (`api()` sends `X-Dashboard-Token` on GETs too,
/// `control-api.js:62`).
pub fn get_auth(port: u16, token: &str, site: Site, path: &str) -> bool {
    let (tok, p) = (token.to_string(), path.to_string());
    submit(port, site, false, move || {
        let mut a = client(port, &tok);
        Out::Auth(a.get_json_auth(&p))
    })
}

/// `POST path` with the token attached.
pub fn post_auth(port: u16, token: &str, site: Site, path: &str, body: &Value) -> bool {
    let (tok, p, b) = (token.to_string(), path.to_string(), body.clone());
    submit(port, site, true, move || {
        let mut a = client(port, &tok);
        Out::Auth(a.post_json_auth(&p, &b))
    })
}

/// `POST path` with the token attached and NO body (`/api/system-update`, `control-system-actions.js:21`).
pub fn post_auth_none(port: u16, token: &str, site: Site, path: &str) -> bool {
    let (tok, p) = (token.to_string(), path.to_string());
    submit(port, site, false, move || {
        let mut a = client(port, &tok);
        Out::Auth(a.send_json(crate::data::http_auth::Method::Post, &p, None))
    })
}

/// `POST path` with the token attached, ONE in flight for `site`: the System page's writes each own a
/// site (so their `#ctrlmsg` intent cannot swap), and 1.5.26 disables every one of these buttons
/// while its own request is out — a second press of the same action is refused, not doubled.
pub fn post_auth_once(port: u16, token: &str, site: Site, path: &str, body: &Value) -> bool {
    let (tok, p, b) = (token.to_string(), path.to_string(), body.clone());
    submit(port, site, false, move || {
        let mut a = client(port, &tok);
        Out::Auth(a.post_json_auth(&p, &b))
    })
}

/// A public read (`data::calendars_api::get_json`'s own token handling).
pub fn get_plain(port: u16, token: Option<&str>, site: Site, path: &str) -> bool {
    let (tok, p) = (token.map(str::to_string), path.to_string());
    submit(port, site, false, move || Out::Plain(crate::data::calendars_api::get_json(port, tok.as_deref(), &p)))
}

/// A public write: a PRE-SERIALISED body, so 1.5.26's own key order survives.
pub fn post_plain(port: u16, token: Option<&str>, site: Site, path: &str, body: &str) -> bool {
    let (tok, p, b) = (token.map(str::to_string), path.to_string(), body.to_string());
    submit(port, site, true, move || Out::Plain(crate::data::calendars_api::post(port, tok.as_deref(), &p, &b)))
}

/// N writes in ONE lane job, in order (`Show all`/`Hide all`'s toggle burst).
pub fn post_batch(port: u16, token: Option<&str>, site: Site, path: &str, bodies: Vec<String>) -> bool {
    let (tok, p) = (token.map(str::to_string), path.to_string());
    submit(port, site, false, move || {
        for b in bodies {
            if let Err(e) = crate::data::calendars_api::post(port, tok.as_deref(), &p, &b) {
                return Out::Plain(Err(e));
            }
        }
        Out::Plain(Ok(serde_json::json!({})))
    })
}

/// One `postSettings()` patch (`data::settings_post`, the full-body POST).
pub fn post_settings(port: u16, token: Option<&str>, site: Site, patch: serde_json::Map<String, Value>, cur: crate::data::model::Settings) -> bool {
    let tok = token.map(str::to_string);
    submit(port, site, true, move || {
        Out::Unit(crate::data::settings_post::post(port, tok.as_deref(), &patch, &cur))
    })
}

/// One of `control_api`'s write routes, which are written as `fn(&mut AuthClient)` (the console's
/// `Control::run` signature): `POST /api/calendars/sync {}` / `POST /api/browser/restart {}`
/// (`control-system-actions.js:105,121`).
pub fn run_write(port: u16, token: &str, f: fn(&mut AuthClient) -> Result<Value, AuthError>) -> bool {
    let tok = token.to_string();
    submit(port, RUN_WRITE, true, move || {
        let mut a = client(port, &tok);
        Out::Auth(f(&mut a))
    })
}

/// `GET /api/lock/status` — a FAILED read is `{enabled:false}` in 1.5.26 (`:84-88`), never a hang.
pub fn lock_status(port: u16, token: &str) -> bool {
    let tok = token.to_string();
    submit(port, OPEN_LOCK, false, move || {
        let mut a = client(port, &tok);
        Out::Lock(control_api::load_lock(&mut a))
    })
}

/// `POST /api/lock/unlock {pin}` on a private client, so the token only lands on the frame thread.
pub fn unlock(port: u16, token: &str, pin: &str) -> bool {
    let (tok, p) = (token.to_string(), pin.to_string());
    submit(port, UNLOCK, false, move || {
        let mut a = client(port, &tok);
        Out::Unlock(a.unlock(&p))
    })
}

/// `POST /api/lock/heartbeat {}` — fire and forget, exactly like the JS `setInterval` body.
pub fn heartbeat(port: u16, token: &str) -> bool { post_auth(port, token, HEARTBEAT, crate::kiosk::heartbeat::HEARTBEAT_PATH, &serde_json::json!({})) }

/// `POST /api/lock/revoke {}` with the token that was just dropped (`control-lifecycle.js:86-90`).
pub fn revoke(port: u16, token: &str) -> bool {
    let (tok, port2) = (token.to_string(), port);
    submit(port, REVOKE, true, move || {
        // `control_api::revoke` swallows its own answer (1.5.26's `catch(_){}`), so the lane only
        // needs to keep the socket off the frame thread.
        control_api::revoke(port2, &tok);
        Out::Unit(Ok(()))
    })
}

/// The frame step's pickup: the next answer for `port`, if one has landed. ONE `try_recv`.
pub fn poll(port: u16) -> Option<Answer> {
    lane(port).poll().map(|l| Answer { site: l.reply.0, out: l.reply.1 })
}

/// Is ANY request out for `port`? (The loop's wake deadline.)
pub fn busy(port: u16) -> bool { lane(port).inflight() > 0 }

/// Is a request for `site` out? A lazy card's `load` asks before it dials a second time.
pub fn busy_site(port: u16, site: Site) -> bool { lane(port).busy(&req_radio(&format!("ctl{site}"), port)) }

/// The console closed (or re-opened): every answer still in flight is stale, and every site is free.
pub fn bump(port: u16) { lane(port).bump() }

/// TEST / one-shot door: block (bounded) until no request is out for `port`, so a test's simulated
/// window sees the answers the live loop adopts frame by frame. The frame thread NEVER calls this.
pub fn settle(port: u16, ms: u64) { lane(port).wait_idle(ms); }
