//! F22a — the Dashboard Control console's STATE MACHINE: the PIN gate, the six-tab nav, the
//! Overview page's data, the quick actions and the idle relock.
//!
//! 1.5.26 sources (`app/ui/js/` at tag v1.5.26), quoted:
//! * open — `openDashboardControlFromLauncher` (`app-launcher.js:272`) → `lazyOpenCtrl` → `openCtrl`
//!   (`control-lifecycle.js:29`): add `.show`, reset the page to `overview`, `collapseCtrlSections()`,
//!   `armOverlayAutoClose()`, clear the message, withdraw `#ctrlpin.show`/`#ctrlpanel.pinlocked`,
//!   then `if(await controlLockEnabled()){ if(!CTRL_TOKEN){ showPinLock(); return; } }` (`:51-57`).
//! * gate — `showPinLock` (`control-location-lock.js:284-341`): `#ctrlpanel.pinlocked` hides the head
//!   and message, `#ctrlpin` shows 1-9/Clear/0/OK, `submit()` posts `/api/lock/unlock {pin}`, a wrong
//!   PIN shows `Wrong passcode. Try again.`, a 429 counts the seconds down from the server's own
//!   `try again in Ns`, and `available:false` disables the keys with the server's message.
//! * tabs — `switchCtrlPage` (`control-navigation.js:190`): ONE `.ctrlpage.show`, the pressed nav
//!   button `.on`.
//! * idle — the shared overlay timer: `POPUP_IDLE_MS = 3*60000` (`popup-overlays.js:2`),
//!   `armOverlayAutoClose()` on open (`control-lifecycle.js:46`) and `noteOverlayInput` re-arms on
//!   every pointer/key/wheel (`popup-overlays.js:38-41`); `closeOverlaysForIdle` → `closeCtrl()`.
//! * close — `closeCtrl` (`control-lifecycle.js:70-98`) revokes the token ONLY when the lock timeout
//!   is `every_open` (`:86-90`), with `POST /api/lock/revoke {}` and the token that was just dropped.
//! * Escape — 1.5.26 binds NO Escape handler to `#ctrl` (`boot.js` binds the moon triple tap and
//!   nothing else); the native slot's Escape closes the surface. Recorded as a native-shell
//!   affordance in `Dash-Go_2.0.0_Quirks.md`, never claimed as 1.5.26 behaviour.
use crate::data::auth::AuthClient;
use crate::data::control_api::{self, DoctorModel, Fresh, LockStatus, StatusModel};
use crate::kiosk::pinpad::{Key, PadOutcome, PinPad};
use crate::scene_build::pinpad::PadKind;

#[path = "control_display_acts.rs"]
mod display_acts;
// FX50: the open gate, the shell reads and the PIN submit, on the console's request lane.
#[path = "control_gate.rs"]
mod gate;

pub use super::control_tabs::Tab;

/// The 3-minute overlay idle window (`popup-overlays.js:2`).
pub const IDLE_MS: u64 = 3 * 60 * 1000;

/// What a press did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Nothing happened.
    None,
    /// The picture changed (repaint).
    Rebuild,
    /// Close the console (`closeCtrl`).
    Close,
}

/// The console's live state. One per open Control session.
pub struct Control {
    pub tab: Tab,
    /// True while the PIN pad owns the panel (`#ctrlpanel.pinlocked`).
    pub locked: bool,
    pub lock: LockStatus,
    pub pad: PinPad,
    /// `/api/status`, parsed for the Device-status card. `None` until the first read lands.
    pub status: Option<StatusModel>,
    /// `/api/doctor/status`, read only when the Health-check card is opened.
    pub doctor: Option<DoctorModel>,
    /// `#ctrlmsg` — empty means NO box (`#ctrlmsg:empty` collapses, `control-status-maintenance.css:6`).
    pub msg: String,
    /// `#ctrlpin .pinstatus`.
    pub pin_notice: String,
    /// `#ctrlpage-overview` is `data-accordion`: Device status is the default-open card and any
    /// other card opening closes it.
    pub status_open: bool,
    pub more_open: bool,
    /// FX108: the Display page's `Cache details` disclosure (`details.mapcachedetails`).
    pub mapcache_details_open: bool,
    pub health_open: bool,
    pub qa_open: bool,
    /// The Display page's open card (`#ctrlpage-display` is `data-accordion`: one at a time).
    pub display_open: Option<usize>,
    /// The System page's open card + its four lazy card states (page-owned module).
    pub system_open: Option<usize>,
    pub system: Option<crate::kiosk::apps::control_pages::system::SystemState>,
    /// The three F22d card bodies' lazy state (`/api/themes` + the settings document).
    pub display: Option<crate::kiosk::apps::control_display::DisplayState>,
    /// F22i: the Messages page's open card (`#ctrlpage-content` is `data-accordion`) and its
    /// per-card lazy state (reads, editor, OSK focus).
    pub content_open: Option<usize>,
    pub content: Option<crate::kiosk::apps::control_content::ContentState>,
    /// The Calendars page's open card and its `GET /api/calendars/manage` model (F22g).
    pub cal_open: Option<usize>,
    pub cal: Option<crate::data::calendars_api::Manage>,
    /// The Moon and Event-cache cards' lazy reads (F22g-c).
    pub cal_moon: Option<crate::data::calstatus::MoonStatus>,
    pub cal_cache: Option<crate::data::calstatus::CacheStatus>,
    pub cal_sched: Option<crate::data::hsc::Schedules>,
    /// F22n: the Household Schedules rule editor's open draft + live keyboard (`hscEditRule`).
    pub hsc_edit: Option<crate::kiosk::apps::control_pages::hsc_edit::Editor>,
    pub cal_health: Option<crate::data::calhealth::Health>,
    /// F22k: the Quick-visibility popup's `GET /api/calendars` list; `Some` = the popup is OPEN.
    pub calvis: Option<crate::data::calvis::CalVis>,
    /// Set by a calendar visibility write (and by a settings write that re-lays-out the dashboard):
    /// the dashboard's own data must be re-read (`ctrlCalendarRefresh` ends in
    /// `discoverCalendars();loadCalendars()`, `control-calendars.js:105-118`; the F3b settings path
    /// re-lays-out from the reloaded document).
    pub reload_calendars: bool,
    /// F22j: the Settings page's five lazy card models + its transient state (page-owned module).
    pub settingspage: Option<crate::kiosk::apps::control_pages::control::SettingsState>,
    pub fresh: Fresh,
    pub idle_ms: u64,
    /// F22e: the Display cards' state — `CONFIG`/`SETTINGS`, the two card reads, the inline time
    /// editor, the last write's error (`#ctrlmsg`) and a `Preview alert` the caller must raise.
    pub settings: crate::data::model::Settings,
    pub weather: Option<crate::data::display_api::WeatherAlerts>,
    pub maps: Option<crate::data::display_api::MapCache>,
    pub muted_label: String,
    pub time_edit: Option<String>,
    pub time_value: String,
    pub write_error: String,
    pub preview: Option<i64>,
    /// `#ctrlmain .ctrlpage.show` scrollTop (the page is the console's only scroller).
    pub scroll: f64,
    /// FX63-2: `scrollRootState(page,"control-page").inputEpoch` (`settings-scroll-lifecycle.js:12-18`)
    /// — one count per pointer press on the page and per wheel notch, which is the whole of what
    /// 1.5.26's `focusCtrlSection` compares to stop fighting a finger that has started scrolling.
    pub input_epoch: u64,
    /// The epoch a card toggle was handled at (`focusCtrlSection`'s `const inputEpoch=state…:115`);
    /// the deferred focus scroll is skipped when the two differ (`:118`).
    pub focus_epoch: u64,
    /// FX83: the console's OPEN page anchor has been applied (WebKit's scroll anchoring pins an
    /// open first card's frame to the page port on the first layout — [`super::control_focus`]).
    /// One-shot per mount: a household's own scrolling must never be undone by a later rebuild.
    pub open_anchored: bool,
    /// FX25: each page's `scrollHeight - clientHeight` as of its LAST build (1.5.26 gives every
    /// `.ctrlpage` its own scroller, so a switch never inherits a stale offset from a longer page).
    /// A switch clamps the carried offset against this, which is why it costs ONE build instead of
    /// two (build → discover the new height → rebuild to clamp).
    pub page_max: [Option<f64>; 6],
    pub(crate) auth: AuthClient,
    pub(crate) port: u16,
    pub now_ms: i64,
    last_input_ms: i64,
    /// The `every_open` revoke the caller owes on close: the token that was just dropped.
    pub revoke: Option<String>,
    /// F27d: the `every_open` keepalive's latch (`ctrlRefreshEveryOpenHeartbeat`'s interval).
    pub beat: crate::kiosk::heartbeat::Beat,
    /// FX26a: the control a press is painting (`:active`/`.tapdown` -> `--ctrl-accent-bg-strong`),
    /// plus the 120 ms clear the release arms. `None` = nothing pressed.
    pub press: Option<crate::kiosk::control_press::Pressed>,
    pub closed: bool,
    /// FX50: `/api/lock/status` is still out, so the console does not yet know whether it is locked
    /// — every press is INERT until it lands (`openCtrl`'s gate, `control-lifecycle.js:51-57`).
    pub gate_pending: bool,
    /// FX57: `ctrlCalendarSetAllVisibility`'s `which way` (`true` = show all). It rides the READ's
    /// answer (the list decides which rows to toggle) and then the batch's, so neither the read nor
    /// the burst needs the popup's own list state.
    pub cal_setall: Option<bool>,
    /// FX50: the line a Calendars write owes once ITS OWN answer (and the re-read after it) lands —
    /// `cal:repair`'s active-source count, a visibility chip's `shown`/`hidden` (`calendars::After`).
    pub cal_after: Option<crate::kiosk::apps::control_pages::calendars::After>,
}

impl Control {
    /// A 401 `locked` from ANY call clears the token and shows the pad (`control-api.js:18`).
    pub(crate) fn relock(&mut self) {
        self.auth.clear_token();
        self.locked = true;
        self.pad = PinPad::new(PadKind::Control);
        self.status = None;
        self.doctor = None;
        self.msg.clear();
        self.pin_notice = self.open_notice();
    }

    /// Any press/key re-arms the idle timer (`noteOverlayInput`, `popup-overlays.js:38-41`).
    pub fn note_input(&mut self, now_ms: i64) {
        self.last_input_ms = now_ms;
    }

    /// Per-frame step: the 3-minute idle close. True = the caller must close the surface.
    pub fn tick(&mut self, now_ms: i64) -> bool {
        self.now_ms = now_ms;
        if self.closed {
            return false;
        }
        // FX25: the diff is SIGNED — a wall clock that steps back (NTP correcting a Pi with no RTC,
        // the reason `now_ms` is wall time at all) must not read as "idle for 56 years" and close
        // the console on its next tick.
        if now_ms.saturating_sub(self.last_input_ms).max(0) as u64 >= self.idle_ms {
            self.close();
            return true;
        }
        false
    }

    /// `closeCtrl` (`control-lifecycle.js:70`): the token is revoked only for `every_open`.
    ///
    /// FX50: closing also BUMPS the console's request lane, so a read or a write still in flight can
    /// never land on the next console the household opens.
    pub fn close(&mut self) {
        self.closed = true;
        crate::kiosk::apps::control_pages::ctl_lane::bump(self.port);
        if self.lock.timeout == "every_open" && self.auth.has_token() {
            self.revoke = Some(self.auth.clear_token());
        }
    }

    /// One digit / Clear / OK on the Control pad (`control-location-lock.js:326-330`).
    pub fn press_key(&mut self, key: Key, now_ms: i64) -> Act {
        self.note_input(now_ms);
        if key == Key::Ok {
            return self.submit_pin(now_ms);
        }
        if self.pad.press(key).is_some_and(|o| o == PadOutcome::Cancel) {
            return Act::Close;
        }
        self.pin_notice = self.pad.notice().to_string();
        Act::Rebuild
    }

    /// A press on a painted control, by the hit tag the painter emitted.
    pub fn tap(&mut self, tag: &str, now_ms: i64) -> Act {
        // FX50: the gate's answer is still out — the console does not know yet whether it is
        // locked, so nothing may be pressed (`openCtrl` awaits the gate before the panel is live).
        if self.closed || self.gate_pending {
            return Act::None;
        }
        if self.locked {
            if let Some(k) = tag.strip_prefix("pin:") {
                let key = match k {
                    "clear" => Key::Clear,
                    "ok" => Key::Ok,
                    d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => Key::Digit(d.as_bytes()[0] - b'0'),
                    _ => return Act::None,
                };
                return self.press_key(key, now_ms);
            }
            return Act::None;
        }
        self.note_input(now_ms);
        // The shell owns two tags; every page's controls route through the page table, so this file
        // never grows a per-page match arm again (see `control_pages/mod.rs`).
        if tag == "close" {
            self.close();
            return Act::Close;
        }
        if let Some(slug) = tag.strip_prefix("tab:") {
            return match Tab::from_slug(slug) {
                Some(tab) if tab != self.tab => {
                    // FX25: the port carries ONE `scrollTop` across pages, while 1.5.26 gives every
                    // `.ctrlpage` its own scroller (`scrollRootState(page,"control-page")`) — so the
                    // carried offset has to be clamped to the page being shown. Do it HERE, against
                    // the height that page had on its last build: the build then lands on its final
                    // offset and the console does NOT have to be rebuilt a second time to clamp.
                    self.scroll = self.page_max[tab.idx()].map_or(self.scroll, |m| self.scroll.min(m));
                    self.tab = tab;
                    if tab == Tab::Overview && self.status.is_none() {
                        self.load_overview();
                    }
                    // Page-owned first-show work (the Calendars page's `data-default-open` card).
                    crate::kiosk::apps::control_pages::on_switch(self, tab);
                    Act::Rebuild
                }
                _ => Act::None,
            };
        }
        crate::kiosk::apps::control_pages::tap(self, tag, now_ms).unwrap_or(Act::None)
    }

    /// One-shot: true once after a write that invalidates the dashboard's own data. The frame loop
    /// consumes it and re-runs the loader on the next frame (`refresh::Pickup`).
    pub fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload_calendars)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The live `CTRL_TOKEN` (`control-api.js:62`) — `None` while locked.
    pub fn token(&self) -> Option<String> { (!self.auth.token().is_empty()).then(|| self.auth.token().to_string()) }

    /// The `POST /api/lock/revoke` the close path owes, taken once.
    pub fn take_revoke(&mut self) -> Option<String> {
        self.revoke.take()
    }
}

impl Control {
    /// The LIVE feed: the dashboard loader's own freshness (`lastCalOK`/`lastWxOK`/`EVENTS`) and the
    /// boot settings document. Re-derives ONLY the three Data-freshness rows, so the card updates
    /// without a status re-read (`control-status-health.js:42-44`).
    pub fn set_live(&mut self, fresh: Fresh, now_ms: i64, settings: Option<&crate::data::model::Settings>) {
        self.fresh = fresh;
        self.now_ms = now_ms;
        if let Some(s) = settings {
            // Seed once: a card read or a save since then is newer than the boot document.
            if self.settings.raw.as_object().is_none_or(|m| m.is_empty()) {
                self.settings = s.clone();
            }
        }
        if let Some(st) = self.status.as_mut() {
            st.freshness = control_api::freshness_rows(&self.fresh, now_ms);
        }
    }
}
