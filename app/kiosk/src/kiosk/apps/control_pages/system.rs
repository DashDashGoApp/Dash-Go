//! F22f — Control page: SYSTEM. The six cards' lazy reads, the exact writes (each carrying
//! `X-Dashboard-Token` through `AuthClient::send_json`) and the confirm-armed power actions.
//! `apps/control.rs` and `scene_build/control.rs` are untouched: this module is the page's only
//! registry entry (`apps/control_pages/mod.rs::PAGES`).
//!
//! 1.5.26 anchors, quoted:
//! * `data-lazy` — a card's body is built on its FIRST `toggle`, and the page is `data-accordion`
//!   (`app/index.html:133`), so opening one card closes the one that was open.
//! * `renderCtrlUpdateRestore` — `GET /api/update/status`, fresh variant `?fresh=1&_=…`
//!   (`control-updates.js:287`); `View update log` — `GET /api/update/log` (`:271`).
//! * `ctrlRunBackupMutation` — `POST /api/backup {}`, `/api/backup/restore {name}`,
//!   `/api/backup/delete {name}`, `/api/backup/prune {keep}` (`control-backups.js:108-111`).
//! * `startSystemUpdateFromControl` — `POST /api/system-update` with NO body (`:21`);
//!   `POST /api/reboot {}` (`:86`); `POST /api/poweroff {}` (`:131-133`).
//! * `openDashboardTerminal` — `POST /api/terminal/open {}` (`control-terminal-profile.js:64`);
//!   `GET /api/terminal/status` (`:105`).
//! * `runFullHealthCheck` — `POST /api/doctor {fix,plan}` (`control-status-health.js:118`);
//!   `GET /api/doctor/status` (`:130`), `GET /api/memory/status` (`:145`),
//!   `POST /api/diagnostics {}` (`:151`), `GET /api/action-history` (`control-cache.js:29`).
//!
//! FX57: every one of those reads and writes now leaves on the console's request lane (`ctl_lane`)
//! and lands in [`adopt`]. Each 1.5.26 body composes its `#ctrlmsg` line from the ANSWER
//! (`control-updates.js:87-94`, `control-backups.js:108-111`), so the intent a write owes is parked
//! in [`SystemState::pending`] under the site it was submitted on and consumed by the answer for
//! THAT site — the `cal_after` pattern, with a key instead of a single slot. The intro line is still
//! painted BEFORE the request (`ctrlMsg(intro)`, `control-system-actions.js:105`): only the
//! answer-derived half waits for the wire.
//!
//! Confirm arming mirrors `dashConfirmTap`'s 5 s window (`tap.js:224`): the first press paints the
//! armed label, the second inside [`ARM_MS`] fires. The arming state lives HERE (page-owned), so the
//! shell's 400-line budget and its match arms stay untouched.
use crate::data::system_api::{Action, SysUpdate, Terminal, UpdateModel};
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::control_system::SystemView;
use crate::scene_build::Rect;

use super::super::control::{Act, Control};
use super::ctl_lane::{self, Site};

/// `dashConfirmTap({duration:5000})` (`tap.js:224`).
pub const ARM_MS: i64 = 5_000;

/// What a System request owes once ITS OWN answer lands.
///
/// 1.5.26 composes each line from the answer, never from the guess the press painted, so the work
/// is parked on [`SystemState::pending`] and applied by the adopt table (`system_adopt.rs`).
#[derive(Clone, Debug)]
pub enum After {
    /// `sys:update-check`'s `updateCheckMessage` (`control-updates.js:87-94`).
    Check,
    /// `sys:track`: the sixth tap re-reads the fresh status (`:56`); no line of its own.
    Track,
    /// `POST /api/update`'s `noUpdate` branch (`:253-262`), then the card re-read and the poll.
    UpdateRun,
    /// `POST /api/backup` — `${name} · ${files} files.` (`control-backups.js:110`).
    BackupCreate,
    /// `POST /api/backup/prune` — `removedCount` / `keep`.
    BackupPrune { keep: i64 },
    /// `restore`/`delete`: the answer's `name`, else `deleted`, else the name asked for.
    BackupMove { restore: bool, name: String },
    /// `POST /api/system-update` — the started line, then the System-update card's re-read.
    PkgRun,
    /// `POST /api/terminal/open` — `opened ? … : "Terminal request sent."`, then the re-read.
    TermOpen,
    /// `POST /api/doctor` from the Diag card — `Repair plan ready — review the details below.`
    Diag,
    /// `POST /api/diagnostics` — `Diagnostics ready: {loc} ({kb} KB)`.
    DiagExport,
    /// A write that paints only its intro (reboot / poweroff / the track toggle's POST).
    Plain,
}

/// The four lazy cards' reads, the three output consoles' text and the two disclosure/arm states.
#[derive(Default)]
pub struct SystemState {
    pub update: Option<UpdateModel>,
    pub pkg: Option<SysUpdate>,
    pub terminal: Option<Terminal>,
    pub history: Option<Vec<Action>>,
    pub update_log: Option<String>,
    pub pkg_log: Option<String>,
    pub mem_log: Option<String>,
    /// `details.ctrlbackupcard[open]` — the backup row list's disclosure.
    pub backups_open: bool,
    /// The armed confirm: `(tag, deadline_ms)`.
    pub armed: Option<(String, i64)>,
    /// F22k: `ctrlUpdateBindTrackToggle`'s `attachTaps(tile,{maxTaps:6,gap:650})`
    /// (`control-updates.js:57-60`) — `(consecutive taps, the last tap's MONOTONIC ms)`.
    pub track_taps: (u32, i64),
    /// F22m: `/api/update/progress` while an update runs (`system_poll`).
    pub poll: super::system_poll::Poll,
    /// FX57: the lines owed to requests still out, keyed by the site they were submitted on.
    pub pending: Vec<(Site, After)>,
}

/// `attachTaps`'s window: a tap more than `gap` ms after the previous one STARTS A NEW gesture
/// (`tap.js:104-107`: `inWindow = now-lastAt<=gap`), and the 6th tap in one gesture fires once.
pub const TRACK_TAPS: u32 = 6;
pub const TRACK_GAP_MS: i64 = 650;

impl SystemState {
    /// One press on the Track TILE: true on the tap that completes the gesture.
    pub fn track_tap(&mut self, now_ms: i64) -> bool {
        let (n, last) = self.track_taps;
        let inside = n > 0 && now_ms.saturating_sub(last) <= TRACK_GAP_MS;
        let n = if inside { n + 1 } else { 1 };
        let fired = n >= TRACK_TAPS;
        self.track_taps = (if fired { 0 } else { n }, now_ms);
        fired
    }

    /// Park the line `after` owes for `site` (one slot per site: the lane is FIFO per key, so an
    /// older answer can never consume a newer intent).
    pub fn park(&mut self, site: Site, after: After) {
        self.pending.retain(|(s, _)| *s != site);
        if self.pending.len() >= 16 {
            self.pending.remove(0);
        }
        self.pending.push((site, after));
    }

    /// Take the line `site`'s answer owes, if this answer is the one that owed it.
    pub fn take(&mut self, site: Site) -> Option<After> {
        let i = self.pending.iter().position(|(s, _)| *s == site)?;
        Some(self.pending.remove(i).1)
    }

    /// The painter's borrowed view.
    pub fn view(&self) -> SystemView<'_> {
        SystemView {
            update: self.update.as_ref(),
            pkg: self.pkg.as_ref(),
            terminal: self.terminal.as_ref(),
            history: self.history.as_deref(),
            update_log: self.update_log.as_deref(),
            pkg_log: self.pkg_log.as_deref(),
            mem_log: self.mem_log.as_deref(),
            backups_open: self.backups_open,
            armed: self.armed.as_ref().map(|(t, _)| t.as_str()),
        }
    }

    /// True while `tag` is the armed confirm and its 5 s window is still open.
    pub fn is_armed(&self, tag: &str, now_ms: i64) -> bool {
        self.armed.as_ref().is_some_and(|(t, until)| t == tag && now_ms < *until)
    }
}

/// One press on the System page. `None` = not this page's tag.
pub(crate) fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Act> {
    if let Some(rest) = tag.strip_prefix("sec:") {
        let idx: usize = rest.parse().ok()?;
        let open = c.system_open != Some(idx);
        c.system_open = if open { Some(idx) } else { None };
        // `data-lazy` builds a card's body ONCE (`control-lazy-loader.js` never evicts it), so a
        // re-open must not re-read: only a card that has no model yet is loaded here.
        let loaded = match idx {
            0 => c.system.as_ref().and_then(|s| s.update.as_ref()).is_some(),
            1 => c.system.as_ref().and_then(|s| s.pkg.as_ref()).is_some(),
            2 => c.system.as_ref().and_then(|s| s.terminal.as_ref()).is_some(),
            3 => c.system.as_ref().and_then(|s| s.history.as_ref()).is_some(),
            4 => c.doctor.is_some(),
            _ => true,
        };
        if open && !loaded {
            load(c, idx);
        }
        return Some(Act::Rebuild);
    }
    if !tag.starts_with("sys:") {
        return None;
    }
    {
        // 1.5.26 keeps NO per-card state on the console object: the Power & updates card is not
        // `data-lazy` (`control-system-actions.js:122-136`), so its three confirm-armed buttons are
        // built with the tab and must work on a freshly-opened System page — before ANY card has run
        // its lazy read. A missing `SystemState` is therefore materialised here; treating it as "not
        // my tag" swallowed every `sys:*` press made from that card (no arm, no request, no message).
        let state = c.system.get_or_insert_with(Default::default);
        if tag == "sys:log-close" {
            state.update_log = None;
            state.pkg_log = None;
            state.mem_log = None;
            return Some(Act::Rebuild);
        }
        if tag == "sys:backups" {
            state.backups_open = !state.backups_open;
            return Some(Act::Rebuild);
        }
        if is_confirm(tag) && !state.is_armed(tag, now_ms) {
            state.armed = Some((tag.to_string(), now_ms + ARM_MS));
            return Some(Act::Rebuild);
        }
        state.armed = None;
    }
    Some(acts::fire(c, tag, now_ms))
}

/// `confirmBtn`/`confirmAction` callers (`control-terminal-profile.js:10-23`,
/// `control-system-actions.js:74-87,127-133`, `doctorSafeRepairAction`).
fn is_confirm(tag: &str) -> bool {
    matches!(
        tag,
        "sys:update-run" | "sys:pkg-run" | "sys:pkg-reboot" | "sys:power-update" | "sys:power-reboot"
            | "sys:power-off" | "sys:diag-repair"
    ) || tag.starts_with("sys:backup-prune")
        || tag.starts_with("sys:backup-restore:")
        || tag.starts_with("sys:backup-delete:")
}
/// The write half (`system_acts.rs`): `fire` runs one `sys:*` action's route and message.
#[path = "system_acts.rs"]
pub(crate) mod acts;
/// FX57: the answer half — one arm per System site.
#[path = "system_adopt.rs"]
pub(crate) mod adopt;


/// A card's first-open read (`data-lazy`) — the same call the Refresh actions re-run.
pub(crate) fn load(c: &mut Control, idx: usize) {
    let now = c.now_ms;
    reload(c, idx, now);
}

/// One lazy card's GET, on the request lane (FX57). The model lands in [`adopt`]; a card whose read
/// is still out is NOT re-dialled (`ctl_lane`'s one-per-site key is 1.5.26's `data-loaded` latch).
pub(crate) fn reload(c: &mut Control, idx: usize, _now_ms: i64) {
    let (port, token) = (c.port(), c.token().unwrap_or_default());
    let site = match idx {
        0 => ctl_lane::SYS_UPDATE,
        1 => ctl_lane::SYS_PKG,
        2 => ctl_lane::SYS_TERM,
        3 => ctl_lane::SYS_HIST,
        // `renderCtrlDiagnostics` reads the SAME saved doctor summary as the Overview health card
        // (`control-calendars-logs.js:130`), so the Diag card's first open loads it.
        4 if c.doctor.is_none() => return c.load_doctor(),
        _ => return,
    };
    let path = match idx {
        0 => "/api/update/status",
        1 => "/api/system-update/status",
        2 => "/api/terminal/status",
        _ => "/api/action-history",
    };
    ctl_lane::get_auth(port, &token, site, path);
}

/// The page painter (`scene_build/control_system.rs`).
pub(crate) fn paint(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    crate::scene_build::control_system::system(p, spec, page, cursor, root)
}
