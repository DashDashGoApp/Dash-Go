//! F22a — the Dashboard Control console's LIVE-LOOP seams, split out of `app_route.rs` so that
//! file stays inside the 400-line guard. The `Session` FIELDS live there; the console's open /
//! rebuild / tap / tick / escape / wheel methods live here, the state machine is
//! `kiosk::apps::control`, and the painter `scene_build::control` (+ `control_overview`).
//!
//! 1.5.26 lifecycle quoted: `openDashboardControlFromLauncher` (`app-launcher.js:272`) and
//! `bindTripleTap(moonButton, openCtrl, 650)` (`boot.js:79`) both land in `openCtrl`
//! (`control-lifecycle.js:29`); `switchCtrlPage` (`control-navigation.js:190`) owns a tab press;
//! `closeCtrl` (`:70`) closes the surface; the shared overlay idle timer closes it after 3 minutes
//! without input (`popup-overlays.js:2,33-40`). 1.5.26 binds no Escape key to `#ctrl` — the native
//! slot's Escape closes the surface (a native-shell affordance, see the quirks doc).
use crate::kiosk::app_route::Session;
use crate::data::control_api::Fresh;
use crate::kiosk::apps::{self, control::Control};
use crate::kiosk::osk_host::{OskHost, TapOut};
use crate::render::Replay;
use crate::scene_build::control::{self, ControlSpec};
use crate::scene_build::hit::Hit;

// FX14: the live feed split out for the 400-line guard (call sites keep `control_route::live()`).
pub use super::control_feed::*;
// FX26f: the console build counter (per THREAD since FX26p) lives with the console's scroll lane
// (the 400-line guard keeps this file's surface small); re-exported so callers keep `builds()`.
pub use super::control_scroll::{builds, note_build};

/// FX50: the console's per-frame lane step and its two test seams (split for the 400-line guard).
#[path = "control_route_lane.rs"]
mod lane;
pub use lane::SETTLE_MS;

impl Session {
    /// `openCtrl` (`control-lifecycle.js:29`) as a live session. `None` when there is no control
    /// server (the F8 placeholder shell stays up) — never a console with no data.
    pub fn open_control(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, rp: &mut Replay) -> Option<Session> {
        // FX50: the LIVE open never waits — the console paints its frame at once and fills itself in
        // as the gate and the Overview answer on the lane (1.5.26 paints `.show` + its loading shell
        // BEFORE `openCtrl`'s own await, `control-lazy-loader.js:10-22`). Only the deterministic
        // [`Self::open_control_at`] door settles.
        let l = live().unwrap_or_default();
        let mut s = Session::mount_control(id, port, vp, profile, l.fresh.clone(), now_ms())?;
        if let Some(c) = s.control.as_mut() {
            c.set_live(l.fresh, c.now_ms, l.settings.as_ref());
        }
        s.rebuild_control(rp); // ONE build: what the lane has answered so far (nothing, at open)
        Some(s)
    }

    /// The deterministic form the tests drive: an injected clock, a freshness record — and a console
    /// whose request lane is already SETTLED, so the state a live console reaches one frame after its
    /// gate and Overview answers is the state a test starts from (FX50; the live
    /// [`Self::open_control`] never waits).
    pub fn open_control_at(
        id: &str,
        port: Option<u16>,
        vp: (f64, f64),
        profile: &str,
        fresh: Fresh,
        now: i64,
        rp: &mut Replay,
    ) -> Option<Session> {
        let mut s = Session::mount_control(id, port, vp, profile, fresh, now)?;
        // The lane is quiesced BEFORE the one build, so the console a test starts from is the state
        // the live loop reaches a frame or two after its gate and Overview answers — and the open
        // still costs exactly ONE build (the FX26p table).
        if let Some(c) = s.control.as_mut() {
            c.settle(SETTLE_MS);
        }
        s.rebuild_control(rp);
        Some(s)
    }

    /// The shared body of the two doors: mount the console UNPAINTED (the caller paints it once,
    /// with whatever its request lane has already answered).
    fn mount_control(
        id: &str,
        port: Option<u16>,
        vp: (f64, f64),
        profile: &str,
        fresh: Fresh,
        now: i64,
    ) -> Option<Session> {
        let app = apps::by_id(id)?;
        let port = port?;
        let ctl = Control::open(Some(port), fresh, now)?;
        let lists = apps::lists::ListsApp::new("todo", Box::new(crate::data::todo_api::HttpTodo::new(port)))?;
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let panel = [0.0, 0.0, vp.0, vp.1];
        let s = Session {
            app, lists, wheel: None, wheel_body: None, family: None, family_body: None, chalk: None,
            maint: None, maint_body: None, routines: None, routines_body: None, auth: None,
            port: Some(port), host, items: Vec::new(), builds: 0, field_sig: String::new(), panel,
            drag: Default::default(), control: Some(ctl), control_build: None, theme: String::new(),
        };
        Some(s)
    }

    /// Recompose the console: painter out, panel + page port in, hits kept for the press router.
    ///
    /// The page's `scrollTop` is CLAMPED to the new `scrollHeight` here: collapsing a card shrinks
    /// the page, and WebKit clamps the scroller's offset on the same layout pass (`#ctrlmain
    /// .ctrlpage.show` is the scroller, `layout.css:62-78`). Without the clamp the port kept an
    /// offset past the content and painted the whole page shifted up out of the viewport.
    ///
    /// FX26r: the clamp is a RE-PLACE, not a second build — [`Self::clamp_page`] moves the page the
    /// build just painted by the delta the offset lost, so a shrink costs the one build that changed
    /// the state (FX26p's Q56: the last two-build console interaction).
    pub(crate) fn rebuild_control(&mut self, rp: &mut Replay) {
        self.rebuild_control_once(rp);
        let max = self.control_build.as_ref().map(|b| b.max_scroll()).unwrap_or(0.0);
        self.clamp_page(max);
        // FX83: the OPEN page's offset — WebKit's scroll anchoring pins an open first card that
        // does not fit to the port (`control_focus::anchor_open_page`).
        self.anchor_open_page();
    }

    /// One build of the console at the current state (see [`Self::rebuild_control`]).
    fn rebuild_control_once(&mut self, rp: &mut Replay) {
        // FX26f: the console paints the HOST's profile, not a literal. A lite install's console is
        // `body.ctrl-lite`/`html.profile-lite` in 1.5.26 (`openCtrl` writes the class with
        // `ctrlLiteProfile()`, `control-lifecycle.js:43`), and the device's own profile name reaches
        // the console through the tap that opened it (`OskHost::over`'s `profile`,
        // `input_route.rs:127` reads `SETTINGS.profile`). The hardcoded `"full"` made every install
        // claim the full tier: the shell's owner keys, the tier the painter places against.
        let profile = self.host.profile.clone();
        let Some(c) = self.control.as_ref() else { return };
        let stamp = fmt_stamp(c.doctor.as_ref(), c.now_ms);
        let disp = c.display.as_ref().map(|m| m.spec(&c.settings));
        let cont = c.content.as_ref().map(|m| m.model());
        let sys = c.system.as_ref().map(|m| m.view());
        // F22m: the Settings page's live field — what its `input.oskfield` paints instead of the
        // placeholder (`showOSKFor`'s target, `control-content-osk.js:97-98`).
        let oskf = c.settingspage.as_ref().and_then(|s| {
            let t = s.osk.target.as_ref()?;
            s.osk.is_open().then(|| crate::scene_build::control_set::OskField {
                tag: t.hit_tag(),
                text: s.osk.value(),
                caret: s.osk.caret(),
            })
        });
        // F22n: the Household Schedules rule editor's form (its draft + the keyboard's live field).
        let hsc_osk = c.hsc_edit.as_ref().and_then(|e| e.osk_field());
        let hsc_layers: &[(String, String)] = c.cal_sched.as_ref().map(|s| s.holiday_layers.as_slice()).unwrap_or(&[]);
        let hscv = c.hsc_edit.as_ref().map(|e| crate::scene_build::control_hscedit::EditorView {
            title: e.title(),
            draft: &e.draft,
            layers: hsc_layers,
            osk: hsc_osk.as_ref(),
        });
        let sp = c.settingspage.as_ref().map(|s| crate::scene_build::control_set::SettingsView {
            open: s.open,
            security: s.security.as_ref(),
            location: s.location.as_ref(),
            geo: s.geo.as_ref(),
            people: s.people.as_ref(),
            todo: s.todo.as_ref(),
            armed: s.armed.as_ref().map(|(t, _)| t.as_str()),
            confirm: s.confirm.as_ref().map(|(k, id)| (k.as_str(), id.as_str())),
            rename: s.rename.as_ref(),
            pin_form: s.pin_form.as_ref(),
            loc_editing: s.loc_editing,
            osk: oskf.as_ref(),
            owed: s.owed,
        });
        // F25-2: the theme the DASHBOARD last painted (the app is opened from a tap handler that has
        // no `DashboardData` in scope, so the accepted load is read back exactly like freshness).
        let theme = live().map(|l| l.theme).unwrap_or_else(|| "basic".to_string());
        let spec = ControlSpec {
            theme: &theme,
            tab: c.tab,
            locked: c.locked,
            status: c.status.as_ref(),
            doctor: c.doctor.as_ref(),
            msg: &c.msg,
            pin_notice: &c.pin_notice,
            pad_display: &c.pad.display(),
            status_open: c.status_open,
            more_open: c.more_open,
            mapcache_details_open: c.mapcache_details_open,
            health_open: c.health_open,
            qa_open: c.qa_open,
            doctor_stamp: &stamp,
            profile: &profile,
            display_open: c.display_open,
            display: disp.as_ref(),
            content_open: c.content_open,
            content: cont.as_ref(),
            cal_open: c.cal_open,
            cal: c.cal.as_ref(),
            cal_moon: c.cal_moon.as_ref(),
            cal_cache: c.cal_cache.as_ref(),
            cal_sched: c.cal_sched.as_ref(),
            cal_health: c.cal_health.as_ref(),
            calvis: c.calvis.as_ref(),
            system_open: c.system_open,
            system: sys.as_ref(),
            scroll: c.scroll,
            now_ms: c.now_ms,
            vp: (self.panel[2], self.panel[3]),
            weather: c.weather.as_ref(),
            maps: c.maps.as_ref(),
            settings: Some(&c.settings),
            muted_label: &c.muted_label,
            time_edit: c.time_edit.as_deref(),
            time_value: &c.time_value,
            settings_page: sp.as_ref(),
            hsc_edit: hscv.as_ref(),
        };
        let vp = (self.panel[2], self.panel[3]);
        // F25-5: the console's live `#osk` panel paints the same theme the console shell does
        // (`spec.theme` is the resolved dashboard theme).
        let osk_theme = spec.theme.to_string();
        let mut built = control::build(&spec, vp, &profile, rp);
        // F22m/F22n/FX67-1: whichever surface's live keyboard is up (`#osk{position:fixed;
        // bottom:0;z-index:10020}` sits OVER the console, so its items are appended after the
        // console's and its caps join the hit table — a press on a key is the same `tap_control`
        // → hit → `osk:key:<token>` route a button takes).
        crate::kiosk::control_route_osk::append_keyboards(&mut built, vp, c, &osk_theme, rp);
        // FX26a/FX26f: a press in flight survives a rebuild (the tap's own repaint): the pressed box is
        // re-painted onto the FRESH build, found by its hit tag — so a control that moved under a
        // relayout is painted where it now is, and a control that is gone (page switch) is not.
        //
        // The paint goes onto `self.items` ONLY: `control_build.items` stays the RESTING display list,
        // which is what lets the 120 ms clear undo the recolour in place instead of rebuilding the
        // console (the resting items ARE the pixels a rebuild would paint, so the clear is exact).
        let mut items = built.items.clone();
        if let Some(p) = c.press.as_ref() {
            super::control_press::paint(&mut items, &built.hits, p);
        }
        // `Session::panel` stays the VIEWPORT (the console's own panel is `built.panel`); rebuilding
        // must not shrink the viewport it lays out against.
        self.host.panel = built.panel;
        self.items = items;
        self.control_build = Some(built);
        self.builds += 1;
        super::control_route::note_build();
    }

    /// A press inside the console. Hits are read back off the painted boxes (never re-derived);
    /// a press outside the panel is the slot's dismiss.
    pub fn tap_control(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        // FX66-2: the inbox-PIN keypad's `inset:0` scrim (appended to body, no handler) swallows every press but its own.
        if self.control.as_ref().and_then(|c| c.settingspage.as_ref()).and_then(|p| p.pin_form.as_ref()).is_some_and(|f| f.keypad.is_some())
            && !self.control_build.as_ref().and_then(|cb| hit_at(&cb.hits, x, y)).is_some_and(|h| h.tag.starts_with("pp:")) { return TapOut::None; }
        // FX63-2: a pointerdown ON THE PAGE is the epoch 1.5.26's `scrollRootState` counts
        // (`settings-scroll-lifecycle.js:15`), recorded before any toggle reads it (`:115`) — a press
        // outside the page port is not counted, exactly like the reference's page-root listener.
        self.mark_page_input(x, y);
        let Some(cb) = self.control_build.as_ref() else { return TapOut::Outside };
        let (px, py, pw, ph) = (cb.panel[0], cb.panel[1], cb.panel[2], cb.panel[3]);
        // F22m: the live keyboard is `position:fixed` OVER the console (`#osk`, `z-index:10020`), and
        // its panel reaches below the console panel's bottom edge — so every press on the keyboard
        // (panel or cap) is the keyboard's, and the outside-panel dismiss never sees one.
        let on_osk = hit_at(&cb.hits, x, y).is_some_and(|h| h.tag == "osk:panel" || h.tag.starts_with("osk:key:"));
        if !on_osk && (x < px || x >= px + pw || y < py || y >= py + ph) {
            // F22k: with the Quick-visibility popup up, 1.5.26's `#scrim` is the only surface a
            // press can reach — a tap outside BOTH the panel and the console closes the POPUP
            // (`closeScrim`), never the console underneath it.
            if let Some(c) = self.control.as_mut()
                && c.calvis.take().is_some() {
                    self.rebuild_control(rp);
                    return TapOut::Edited;
                }
            return TapOut::Outside;
        }
        let tag = hit_at(&cb.hits, x, y).map(|h| h.tag.clone());
        let Some(tag) = tag else { return TapOut::Hit(0) };
        // The card's frame BEFORE the press: `focusCtrlSection` needs the before/after heights to
        // tell an OPEN from a collapse (only an open is scrolled into view).
        let card_before = cb.cards.iter().find(|(t, _)| *t == tag).map(|(_, r)| *r);
        // The keyboard's own background: the press lands on `#osk` and does nothing.
        if tag == "osk:panel" {
            return TapOut::Hit(0);
        }
        let Some(c) = self.control.as_mut() else { return TapOut::Hit(0) };
        // FX26c: the Messages card that was open BEFORE this press — `keepMessagesAnchor` needs it
        // to know which body the accordion is about to take away.
        let prev_open = c.content_open;
        let act = c.tap(&tag, now_ms);
        // FX26a: a page switch clears the pressed paint on the tab that is no longer selected —
        // `setCtrlPageVisual` calls `markCtrlTabPressed(b,false)` for every other tab
        // (`control-navigation.js:147-150`), so the old tab never lingers in the strong fill.
        if let Some(to) = tag.strip_prefix("tab:") {
            super::control_press::clear_tab(c, to);
        }
        if let Some(tok) = c.take_revoke() {
            crate::kiosk::apps::control_pages::ctl_lane::revoke(c.port(), &tok);
        }
        match act {
            apps::control::Act::Close => TapOut::Outside,
            apps::control::Act::Rebuild => {
                // FX26c: the Messages page anchors the pressed summary (`keepMessagesAnchor`,
                // `control-navigation.js:136-142`) as a PRE-BUILD scroll change, so the anchor rides
                // in the ONE rebuild the toggle already pays for (FX25). Every other page keeps
                // `focusCtrlSection` below.
                self.anchor_messages_card(&tag, prev_open);
                self.rebuild_control(rp);
                // `focusCtrlSection` (`control-navigation.js:110-125`): a card that just OPENED and
                // does not fit the page port is scrolled into view (it returns early for Messages).
                if let Some(prev) = card_before {
                    self.focus_opened_card(&tag, prev, rp);
                }
                // F22m: `showOSKFor` ends with `input.scrollIntoView({block:"center"})`
                // (`shared-osk.js:207`) — the focused field is brought to the page's centre so it
                // stays visible above the keyboard (the keyboard is `position:fixed` at the bottom).
                self.centre_osk_field(rp);
                TapOut::Edited
            }
            apps::control::Act::None => TapOut::Hit(0),
        }
    }

    /// `showOSKFor(input)`'s `scrollIntoView({block:"center"})` (`shared-osk.js:207`): scroll the
    /// page so the focused field's centre is the page port's centre. True = the page moved —
    /// FX26n: a pure translation of the page body, so it costs NO console build (`repage`).
    fn centre_osk_field(&mut self, _rp: &mut Replay) -> bool {
        let (Some(c), Some(cb)) = (self.control.as_ref(), self.control_build.as_ref()) else { return false };
        // F22m/F22n/FX67-1: the Settings seam, the Household Schedules editor and every Messages
        // field open the SAME `#osk`.
        let Some(tag) = crate::kiosk::control_route_osk::focused_tag(c) else { return false };
        let Some(h) = cb.hits.iter().find(|h| h.tag == tag) else { return false };
        let page = cb.page;
        let content_y = h.rect[1] + c.scroll;
        let want = (content_y + h.rect[3] / 2.0 - page[1] - page[3] / 2.0).clamp(0.0, cb.max_scroll());
        if (want - c.scroll).abs() < 0.5 {
            return false;
        }
        let delta = want - c.scroll;
        if let Some(c) = self.control.as_mut() {
            c.scroll = want;
        }
        self.repage(-delta);
        true
    }
}

/// The tappable hit under `(x, y)`; the last painted (topmost) box wins.
fn hit_at(hits: &[Hit], x: f64, y: f64) -> Option<&Hit> {
    hits.iter().rev().find(|h| h.within(x, y))
}

/// `fmtDateTime(checkedAt*1000)`'s age form for the health card, or `Not run yet` when 1.5.26 has
/// no saved result (`control-status-health.js:143`).
fn fmt_stamp(d: Option<&crate::data::control_api::DoctorModel>, now_ms: i64) -> String {
    match d.and_then(|d| d.checked_at) {
        Some(ms) if ms > 0 => crate::data::control_api::fmt_age(now_ms - ms).chars().take(6).collect::<String>(),
        _ => "Not run yet".into(),
    }
}

/// The host wall clock in epoch ms (the console's idle window is wall-clock based).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The surface-closing seam: a console that asked for an alert preview (`previewAlertBanner`,
/// `settings-alerts.js:130-140`) hands it to the live bar as it closes. Keeps `frame.rs` at one line.
pub fn release_app(app: Option<Session>, alerts: &mut super::alertbar::AlertBar, epoch_ms: i64) -> Option<Session> {
    let mut s = app?;
    // FX50: the surface is going away — every console answer still in flight is stale, so the lane
    // is bumped HERE as well as in `Control::close` (a dismiss can tear the surface down without
    // the console's own close running).
    if let Some(c) = s.control.as_ref() {
        crate::kiosk::apps::control_pages::ctl_lane::bump(c.port());
    }
    if let Some(c) = s.control.as_mut()
        && c.preview.take().is_some() {
            alerts.preview(epoch_ms);
        }
    None
}

// FX67: the live `#osk` panel's append and its focused-field lookup moved to `control_route_osk`
// (the third keyboard owner, the Messages page) to keep this file inside the 400-line guard.
