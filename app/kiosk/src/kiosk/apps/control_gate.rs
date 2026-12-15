//! FX50 — the console's OPEN GATE and its shell reads, on the console's request lane.
//!
//! Everything here used to run ON the frame thread: `openCtrl`'s `GET /api/lock/status`
//! (`control-lifecycle.js:51-57`) ran before the console could mount, `GET /api/status`
//! (`control-navigation.js:329`) ran before the Overview could paint, and the PIN submit
//! (`control-location-lock.js:298`) froze the kiosk for the unlock's round trip. The moon triple tap
//! therefore stopped the whole loop before its first frame.
//!
//! What 1.5.26 paints while each of those is out — and what this port now paints, because none of
//! them can be awaited on the frame thread:
//! * **open** — `lazyOpenCtrl` adds `.show` and paints `#ctrlshellstatus` "Loading Dashboard
//!   Control…" (`control-lazy-loader.js:10-22`) BEFORE `openCtrl` is even called, so the gate is
//!   never awaited before a frame. The console paints immediately; `loadCtrlSection` marks a card
//!   loaded only when its read RETURNS (`control-navigation.js:302-312`), so the Device-status card
//!   paints its frame and no rows for those first frames (`control_overview::overview`'s
//!   `let Some(st) = status else { return 0.0 }` — the same body it paints today for a card whose
//!   first open is still loading).
//! * **a quick action** — `ctrlMsg(intro)` BEFORE the POST (`control-system-actions.js:105`), then
//!   the message is replaced by the answer's own line or by the server's error.
//! * **a health check** — `ctrlMsg("Running health check…")` before `POST /api/doctor`
//!   (`control-status-health.js:118`), then the summary label.
//! * **a PIN submit** — NOTHING (`control-location-lock.js:298-303`): the digits stay on the pad and
//!   the page changes when the token lands. This port paints exactly that.
//!
//! `gate_pending` is the one fact the pad needs before its answer: while `/api/lock/status` is out
//! the console has no idea whether it is locked, so a press is INERT (1.5.26 cannot receive one
//! either: its `#ctrlpanel` is `pinlocked` or the panel is not yet interactive at that point in
//! `openCtrl`). It clears on the first lock answer, whatever that answer says.
use crate::data::auth::{AuthClient, AuthError};
use crate::data::control_api::{self, DoctorModel, Fresh, LockStatus, StatusModel};
use crate::kiosk::pinpad::{self, Key, PinPad};
use crate::scene_build::pinpad::PadKind;

use super::super::control_pages::ctl_lane::{self, Out, DOCTOR, DOCTOR_RUN, STATUS};
use super::{Act, Control, IDLE_MS, Tab};

/// How many settle→adopt rounds [`Control::settle`] may take before it gives up (a write's re-read,
/// the gate's Overview read: two are typical, the cap only bounds a pathological chain).
pub const SETTLE_ROUNDS: usize = 8;

impl Control {
    /// `openCtrl`'s gate decision. `None` when there is no control server to talk to — the shell
    /// keeps its beta placeholder rather than mounting a console with no data.
    pub fn open(port: Option<u16>, fresh: Fresh, now_ms: i64) -> Option<Control> {
        let port = port?;
        let mut c = Control {
            tab: Tab::Overview,
            locked: false,
            lock: LockStatus::default(),
            pad: PinPad::new(PadKind::Control),
            status: None,
            doctor: None,
            msg: String::new(),
            pin_notice: String::new(),
            status_open: true,
            more_open: false,
            mapcache_details_open: false,
            health_open: false,
            qa_open: false,
            display_open: None,
            system_open: None,
            system: None,
            display: None,
            content_open: None,
            content: Some(super::super::control_content::ContentState::default()),
            cal_open: None,
            cal: None,
            cal_moon: None,
            cal_cache: None,
            cal_sched: None,
            hsc_edit: None,
            cal_health: None,
            calvis: None,
            reload_calendars: false,
            settingspage: None,
            fresh,
            idle_ms: IDLE_MS,
            settings: crate::data::model::Settings::default(),
            weather: None,
            maps: None,
            muted_label: String::new(),
            time_edit: None,
            time_value: String::new(),
            write_error: String::new(),
            preview: None,
            scroll: 0.0,
            input_epoch: 0,
            focus_epoch: 0,
            open_anchored: false,
            page_max: [None; 6],
            auth: AuthClient::new(port),
            port,
            now_ms,
            last_input_ms: now_ms,
            revoke: None,
            beat: crate::kiosk::heartbeat::Beat::new(),
            press: None,
            closed: false,
            gate_pending: true,
            cal_after: None,
            cal_setall: None,
        };
        // `if(await controlLockEnabled()){ if(!CTRL_TOKEN){ showPinLock(); return; } }` (`:51-57`):
        // the question leaves on the lane; no token is held on a fresh console, so `CTRL_TOKEN`
        // is empty exactly as 1.5.26's `sessionStorage` is after a reload.
        if !ctl_lane::lock_status(port, c.auth.token()) {
            // The lane refused (its worker is gone): there is no gate to wait for, and the console
            // behaves exactly as a FAILED `/api/lock/status` read does (`controlLockStatus` maps any
            // failure to `{enabled:false}`, `control-location-lock.js:84-88`) — unlocked, with the
            // Overview's own read owed.
            c.gate_pending = false;
            c.load_overview();
        }
        Some(c)
    }

    /// `/api/lock/status` landed: raise the pad or read the Overview, exactly as `openCtrl` does.
    pub(crate) fn adopt_lock(&mut self, out: Out) -> bool {
        let Out::Lock(lock) = out else { return false };
        self.lock = lock;
        self.gate_pending = false;
        if self.lock.enabled && !self.auth.has_token() {
            // `showPinLock()` (`control-location-lock.js:284`): `#ctrlpanel.pinlocked`, the pad, and
            // the server's own pre-loaded notice (unavailable config / a running lockout).
            self.locked = true;
            self.pad = PinPad::new(PadKind::Control);
            self.pin_notice = self.open_notice();
            return true;
        }
        self.load_overview();
        true
    }

    /// `renderCtrlAll`'s happy path: the Overview's default-open Device status card. One read in
    /// flight at a time (1.5.26's `cachedApi`, `control-navigation.js:315`).
    pub(crate) fn load_overview(&mut self) {
        if ctl_lane::busy_site(self.port, STATUS) {
            return;
        }
        ctl_lane::get_auth(self.port, self.auth.token(), STATUS, control_api::STATUS_PATH);
    }

    /// The answer to [`Self::load_overview`].
    pub(crate) fn adopt_status(&mut self, out: Out) -> bool {
        match out {
            Out::Auth(Ok(v)) => {
                self.status = Some(StatusModel::from_value(&v, &self.fresh, self.now_ms));
                true
            }
            Out::Auth(Err(AuthError::Locked)) => {
                self.relock();
                true
            }
            Out::Auth(Err(e)) => {
                self.msg = format!("Control panel unavailable: {} (is dashboard-control-server installed?)", e.message());
                true
            }
            _ => false,
        }
    }

    /// `GET /api/doctor/status` (`renderCtrlHealthOverview`, `control-status-health.js:138`).
    pub(crate) fn load_doctor(&mut self) {
        if ctl_lane::busy_site(self.port, DOCTOR) {
            return;
        }
        ctl_lane::get_auth(self.port, self.auth.token(), DOCTOR, control_api::DOCTOR_STATUS_PATH);
    }

    /// The answer to [`Self::load_doctor`].
    pub(crate) fn adopt_doctor(&mut self, out: Out) -> bool {
        match out {
            Out::Auth(Ok(v)) => {
                self.doctor = Some(DoctorModel::from_value(&v));
                true
            }
            Out::Auth(Err(AuthError::Locked)) => {
                self.relock();
                true
            }
            Out::Auth(Err(e)) => {
                self.msg = format!("Health-check status unavailable: {}", e.message());
                true
            }
            _ => false,
        }
    }

    /// `runFullHealthCheck(showOutput, target, fix, plan)`'s POST (`control-status-health.js:118`):
    /// the intro line is painted BEFORE the request (`ctrlMsg(intro)`, `:116`), then the answer's own
    /// summary label replaces it.
    pub(crate) fn run_doctor(&mut self, fix: bool, plan: bool) {
        self.msg = if plan {
            "Finding and explaining possible repairs; no changes are being made\\u{2026}".into()
        } else if fix {
            "Applying only safe, reversible Doctor repairs\\u{2026}".into()
        } else {
            "Running health check\\u{2026}".into()
        };
        ctl_lane::post_auth(
            self.port,
            self.auth.token(),
            DOCTOR_RUN,
            control_api::DOCTOR_PATH,
            &serde_json::json!({ "fix": fix, "plan": plan }),
        );
    }

    /// The answer to [`Self::run_doctor`]: 1.5.26 deletes the cached summary and re-reads it
    /// (`:121-123`), then paints the summary label.
    pub(crate) fn adopt_doctor_run(&mut self, out: Out) -> bool {
        match out {
            Out::Auth(Ok(v)) => {
                self.load_doctor();
                let label = v.get("summary").and_then(|s| s.get("label")).and_then(|l| l.as_str()).unwrap_or("Health check finished");
                self.msg = label.to_string();
                true
            }
            Out::Auth(Err(AuthError::Locked)) => {
                self.relock();
                true
            }
            Out::Auth(Err(e)) => {
                self.msg = format!("Doctor unavailable: {}", e.message());
                true
            }
            _ => false,
        }
    }

    /// `submit()` (`control-location-lock.js:298`): the unlock leaves on the lane; 1.5.26 paints
    /// NOTHING while it is out, so the digits stay on the pad until the answer lands.
    pub fn submit_pin(&mut self, now_ms: i64) -> Act {
        self.note_input(now_ms);
        if !pinpad::valid(self.pad.value()) {
            // The pad paints its own `Enter 4–8 digits.` notice.
            self.pad.press(Key::Ok);
            self.pin_notice = self.pad.notice().to_string();
            return Act::Rebuild;
        }
        if !ctl_lane::unlock(self.port, self.auth.token(), &self.pad.value().to_string()) {
            return Act::None;
        }
        Act::None
    }

    /// The unlock's answer, folded into the pad the way [`pinpad::unlock`] does it — the token only
    /// ever lands here, on the frame thread.
    pub(crate) fn adopt_unlock(&mut self, out: Out) -> bool {
        let Out::Unlock(r) = out else { return false };
        match r {
            Ok(u) => {
                self.auth.set_token(&u.token);
                if !u.timeout.is_empty() {
                    self.lock.timeout = u.timeout;
                    self.lock.timeout_label = u.timeout_label;
                }
                self.locked = false;
                self.pin_notice.clear();
                self.load_overview();
                if self.health_open {
                    self.load_doctor();
                }
            }
            // `val=""; draw();` then the server's own line (`:314-330`).
            Err(AuthError::WrongPin(_)) => {
                self.pad.set_wrong_pin();
                self.pin_notice = self.pad.notice().to_string();
            }
            Err(AuthError::Lockout { seconds, .. }) => {
                self.lock.lockout_remaining = seconds;
                self.pad.set_lockout(seconds);
                self.pin_notice = self.pad.notice().to_string();
            }
            Err(e) => {
                self.pad.set_notice(&e.message());
                self.pin_notice = e.message();
            }
        }
        true
    }

    /// Run one write action; a `locked` answer re-shows the pad (`ctrlHandleLockedApi`). The intro
    /// line is painted BEFORE the request (`ctrlMsg(intro)`), like every 1.5.26 `caction`.
    pub(crate) fn run(&mut self, intro: &str, f: fn(&mut AuthClient) -> Result<serde_json::Value, AuthError>) -> Act {
        self.msg = intro.into();
        ctl_lane::run_write(self.port, self.auth.token(), f);
        Act::Rebuild
    }

    /// The answer to [`Control::run`]: the message clears on success, or carries the server's line.
    pub(crate) fn adopt_run_write(&mut self, out: Out) -> bool {
        match out {
            Out::Auth(Ok(_)) => {
                self.msg.clear();
                true
            }
            Out::Auth(Err(AuthError::Locked)) => {
                self.relock();
                true
            }
            Out::Auth(Err(e)) => {
                self.msg = e.message();
                true
            }
            _ => false,
        }
    }

    /// TEST / one-shot door: block (bounded) until the console owes nothing, adopting every answer
    /// on the way. An adopted answer often SUBMITS the next request (a write owes its own re-read,
    /// the gate owes the Overview), so this quiesces in rounds: settle → adopt → settle again while
    /// anything is still out (bounded at [`SETTLE_ROUNDS`]). The frame loop NEVER calls this —
    /// `tick_control` adopts with one `try_recv` per frame, which is what keeps a press off the wire.
    pub fn settle(&mut self, ms: u64) -> bool {
        let mut changed = false;
        for _ in 0..SETTLE_ROUNDS {
            ctl_lane::settle(self.port, ms);
            changed |= self.drain();
            if !ctl_lane::busy(self.port) {
                break;
            }
        }
        changed
    }

    /// Adopt every answer that has landed (the frame step's own pickup, and the settle door's).
    pub(crate) fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Some(a) = ctl_lane::poll(self.port) {
            changed |= super::super::control_pages::ctl_adopt::adopt(self, a);
        }
        changed
    }

}
