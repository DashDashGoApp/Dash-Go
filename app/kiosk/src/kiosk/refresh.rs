//! G2 — the partial-refresh path of the frame loop (hooked from `frame.rs`).
//!
//! On data arrival the loop used to rebuild the whole scene, both scroll layers and repaint +
//! present the full screen (~330 ms build + ~160 ms layers + full paint on the dev device). When the
//! scene source supports `SceneSource::refresh` (the live source does), this path instead:
//! swaps in the spliced scene (only the changed sections' items were rebuilt), re-detects the
//! interaction geometry (scroll offsets carried over), rebuilds ONLY the layers of regions whose
//! section changed, composes the live scene, repaints ONLY the union of the dirty sections'
//! rects, and presents that damage. A zero-damage refresh repaints nothing and rebuilds no
//! layer at all. If the source returns `None` (a static `--scene`), the caller does the old
//! full path unchanged.
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use crate::anim::clock::AnimDriver;
use crate::data::DashboardData;
use crate::render::{Item, Replay, Scene};
use crate::time::tz::Zone;

use super::display_modes::Modes;
use super::msgfade_layer::FadePainter;
use super::overlay::{self, OverlaySlot};
use super::scene::{Built, clock_text};
use super::host::{Fetched, Host, Loader, SceneSource};
use super::layers;
use super::msglane;
use super::regions;
use super::rotator::Rotator;
use super::summary::Summary;

/// Everything the partial path mutates for one refresh, in one bundle (keeps the frame.rs hook
/// to a handful of lines; every field is the loop's own live state, moved through by mutable
/// reference exactly where the full-paint branch touched it).
#[allow(clippy::type_complexity)]
pub struct Rfx<'a, H: Host> {
    /// F3d-a: the calendar's scroll offset before this frame's build (grid-rows.js prevScroll).
    pub cal_top0: Option<(f64, f64)>,
    pub src: &'a mut dyn SceneSource,
    pub b: &'a mut Built,
    pub r: &'a mut Replay,
    pub host: &'a mut H,
    pub sum: &'a mut Summary,
    pub lyr: &'a mut layers::Layers,
    pub cur: &'a mut Scene,
    /// F3g-trigger: the open surface. The refresh composes THROUGH it — a sectionwise refresh
    /// must never erase a popup the loop is showing.
    pub ov: &'a OverlaySlot,
    /// F3g-display: the resolved display modes — the refresh presents its own damage, so night dim
    /// and the burn-in shift must ride THIS present too, not only the loop's.
    pub dm: &'a mut Modes,
    pub painted: &'a mut Vec<f64>,
    pub data: &'a DashboardData,
    pub zone: &'a Zone,
    pub vpf: (f64, f64),
    pub tops: &'a [f64],
    pub now: u64,
    pub next_clock: &'a mut u64,
    pub text: &'a mut String,
    pub secs: &'a mut String,
    pub ap: &'a mut String,
    pub msg: &'a mut Vec<Arc<Item>>,
    pub rot: &'a mut Rotator,
    pub pending: &'a mut Option<Vec<Arc<Item>>>,
    pub anim: &'a mut AnimDriver,
    pub msg_due: &'a mut u64,
    /// FX7: the fade's painter — a refresh can change pixels under the lane box, so its cached
    /// background has to go with the scene it was rasterized from.
    pub fade: &'a mut FadePainter,
}

impl<'a, H: Host> Rfx<'a, H> {
    /// True = the frame was handled (presented, or provably nothing to present). False = the
    /// source declined the refresh; the caller runs the full build + full paint instead.
    pub fn apply(self) -> bool {
        let epoch = self.host.epoch_ms();
        let Some(rf) = self.src.refresh(self.data, epoch) else { return false };
        self.sum.builds.push(rf.ms);
        self.sum.rebuilds += 1;

        // Swap in the spliced scene + re-derive interaction geometry (scrollers carried over).
        self.b.ms = rf.ms;
        self.b.scene = rf.scene;
        self.b.regs = regions::detect_scene(&self.b.scene, &self.b.regs);
        self.b.clock = regions::Clock::detect_scene(&self.b.scene);
        let tier = crate::visual::feed_calendar::sb_fit(self.vpf.0, self.vpf.1);
        // FX7: the lane a fade was started on, before the re-detect moves it.
        let old_lane = self.b.lane.as_ref().map(|l| l.idxs.clone());
        self.b.lane = msglane::Lane::detect_scene(&self.b.scene, &tier);
        // F3d-a: the (re)built grid re-opens at the current week iff it was at home (grid-rows.js:150-167).
        super::snapback::restore_home(&mut self.b.regs, &self.b.scene, self.cal_top0);

        let names: Vec<&str> = rf.dirty.iter().map(|(n, _)| *n).collect();
        let (h24, show_secs) = (self.data.settings.clock24, self.data.settings.show_seconds);
        if self.b.clock.is_some() {
            (*self.text, *self.secs, *self.ap) = clock_text(self.zone, epoch, h24, show_secs);
        }
        *self.next_clock = (*self.next_clock).min(super::fgeom::next_tick(self.now, show_secs));

        // The message lane: only a rebuilt `lane` run invalidates the painted rotation state.
        if names.contains(&"lane") {
            self.msg.clear();
            if let Some(l) = self.b.lane.as_ref()
                && let Some(items) = self.rot.paint_current(self.r, l, self.data) { *self.msg = items; }
            *self.pending = None;
            self.anim.clear();
            let dwell_text = self.rot.current.as_ref().map(|c| c.text.clone())
                .or_else(|| self.data.messages.compliment_texts.first().cloned());
            *self.msg_due = match (&self.b.lane, dwell_text) {
                (Some(_), Some(t)) => now_dwell(t, self.data, self.now, show_secs),
                _ => 0,
            };
        } else {
            // FX7: a rebuilt scene (nothing named "lane") can still have moved the lane — sections
            // BEFORE it changed their item count. The live fade follows it; a fade that cannot be
            // retargeted is settled to its end state exactly as the fade-end path does.
            let new_lane = self.b.lane.as_ref().map(|l| l.idxs.clone());
            if !refollow(old_lane.as_deref(), new_lane.as_deref(), self.anim) {
                self.anim.clear();
                if let Some(n) = self.pending.take() { *self.msg = n; }
            }
        }
        // The fade's cache is the lane region as it was rasterized for the PREVIOUS scene: any
        // rebuilt section may have changed pixels inside it, so it must go with the old scene.
        if !rf.dirty.is_empty() { self.fade.invalidate(); }

        // F3g-trigger: compose through the slot (`overlay::compose_refreshed`) — the old
        // `compose(...)` here bypassed it and an open surface vanished on every refresh.
        *self.cur = overlay::compose_refreshed(&self.b.scene, &self.b.regs, self.b.clock.as_ref(), self.text, self.secs, self.ap, self.msg, self.b.lane.as_ref(), self.ov);

        // Scroll layers: rebuild ONLY the regions whose section changed; move the rest through.
        if !rf.dirty.is_empty() {
            // Region names != section names for the forecast strip (`wx14` region, `weather`
            // section) — `regions::layer_flags` owns that mapping; a raw `names.contains(region)`
            // would never re-rasterize the strip (frozen-forecast bug, dev device 2026-12-05).
            let flags: Vec<bool> = regions::layer_flags(&names, &self.b.regs);
            let old = std::mem::replace(self.lyr, layers::Layers { v: Vec::new() });
            *self.lyr = layers::rebuild_partial(&self.b.scene, &self.b.regs, old, &flags, self.r);
            // F3d-c: a region that FIRST appears at a refresh (the strip has no rows — no
            // #wx14 — in the pre-data capture) has no `painted` slot yet; without one, the
            // zip in frame.rs never notices it move and paint_damage never learns its top.
            // Grow the vector; f64::MAX marks it "never painted", so the next paint blits it.
            if self.painted.len() < self.b.regs.len() { self.painted.resize(self.b.regs.len(), f64::MAX); }
        }

        // Damage = the dirty sections' rects (old run ∪ new run), clamped to the viewport.
        let (fw, fh) = (self.r.pm.width() as i32, self.r.pm.height() as i32);
        let mut damage: Vec<[i32; 4]> = Vec::new();
        for (_, rc) in &rf.dirty {
            let r = [rc[0].floor().max(0.0) as i32, rc[1].floor().max(0.0) as i32, rc[2].ceil().min(fw as f32) as i32, rc[3].ceil().min(fh as f32) as i32];
            if r[2] > r[0] && r[3] > r[1] { damage.push(r); }
        }
        let w0 = Instant::now();
        let dmg = layers::paint_damage(self.r, self.cur, self.lyr, &self.b.regs, self.painted, damage, self.tops, self.ov.moved().map(|m| m.region));
        overlay::repaint_over(self.r, self.cur, self.ov, &dmg); // F3g-blitclip: the blit must not paint over an open surface
        if !dmg.is_empty() { self.dm.present(self.host, &mut self.r.pm, &dmg, self.cur.bg_bytes()); }
        self.sum.frame_ms.push(w0.elapsed().as_secs_f64() * 1e3);
        self.sum.frames += 1;
        // FX31b: `items` is the SPLICED scene (every section, ~1131 on the live document) and says
        // nothing about what this refresh rebuilt — `rebuilt` does, one entry per dirty section.
        let rebuilt: Vec<String> = crate::scene_build::secwatch::last().into_iter()
            .filter(|(n, k)| *k > 0 && names.contains(n)).map(|(n, k)| format!("{n}={k}")).collect();
        println!("SCENE refresh #{} {:.2}ms items={} rebuilt=[{}] dirty=[{}] damage={} (partial)",
            self.sum.rebuilds, self.b.ms, self.b.scene.items.len(), rebuilt.join(","),
            names.join(","), dmg.len());
        true
    }
}

/// T6-C1: the fetch-pickup block, moved out of `frame.rs` (which sat exactly at the 400-line
/// cap) with no logic change. The loop calls [`Pickup::apply`] once per frame, where the block
/// used to sit: after the idle reconcile and before the `full_paint` branch.
///
/// One finished background fetch is adopted (and the next refresh deadlines re-armed off the
/// ACCEPTED settings) or, when none is due, the next interval's fetch is started. Every field
/// is the loop's own live state, passed through by mutable reference exactly as before.
#[allow(clippy::type_complexity)]
pub struct Pickup<'a> {
    pub fetch: &'a mut Option<Receiver<Fetched>>,
    pub loader: Option<&'a Loader>,
    pub sum: &'a mut Summary,
    pub now: u64,
    pub next_cal: &'a mut u64,
    pub next_wx: &'a mut u64,
    pub show_secs: &'a mut bool,
    pub next_clock: &'a mut u64,
    pub data: &'a mut DashboardData,
    /// F1: the live alert bar — every ACCEPTED payload re-derives its list from the same
    /// document (`/api/weather` carries `alerts`, D45).
    pub alerts: &'a mut super::alertbar::AlertBar,
    /// The open surface: an accepted load is also the console's own freshness feed (`lastCalOK` /
    /// `lastWxOK` / `EVENTS`, `control-status-health.js:42-44`).
    pub app: &'a mut Option<super::app_route::Session>,
    /// Wall clock for `activeAlerts`' expiry test (`settings-alerts.js:17`).
    pub epoch_ms: i64,
    pub idle_cfg: &'a mut crate::data::idletype::IdleType,
    pub dm: &'a mut Modes,
    /// Set when an ACCEPTED payload landed: the caller then runs the full-paint branch.
    pub full_paint: &'a mut bool,
    /// F27b-3: the chalkboard latch (`deferDashboardWork`). While it holds, the refresh deadline is
    /// held — no fetch starts and a finished one is not adopted — so the close starts ONE.
    pub defer: &'a mut super::chalk_defer::Latch,
}

impl<'a> Pickup<'a> {
    pub fn apply(self) {
        // A console write that changed /api/calendars (or the settings document) makes the
        // dashboard's own data stale: force the next fetch now instead of waiting for the timer
        // (`ctrlCalendarRefresh` re-runs `discoverCalendars();loadCalendars()` in 1.5.26).
        if let Some(c) = self.app.as_mut().and_then(|s| s.control.as_mut())
            && c.take_reload() {
                *self.next_cal = 0;
            }
        // F27d: the console's `every_open` keepalive — `ctrlRefreshEveryOpenHeartbeat`'s timer,
        // measured on the SAME monotonic clock this seam is handed (`self.now`).
        if let Some(c) = self.app.as_mut().and_then(|s| s.control.as_mut()) {
            super::heartbeat::step(c, self.now);
        }
        // F27b-3 — `runOrDeferDashboardWork("calendar-refresh"|"weather-refresh"|"alerts-refresh", …)`
        // (`boot.js:14-17`): while the CHALKBOARD is focus-active (`chalkboardFocusActive`,
        // `map-interactive.js:21-23`) no fetch STARTS and a finished one is not ADOPTED — 1.5.26
        // defers the paint the flush would trigger (`weather.js:63`, `event-cache.js:163`,
        // `settings-alerts.js:40`), and the native adoption IS that paint (it rebuilds the scene).
        // The deadlines are deliberately left where they are: they stay overdue, so the first frame
        // after the close starts exactly ONE fetch rather than a burst. The native loader is the
        // single combined snapshot (calendar + weather + alerts in one `DashboardData`), which is
        // why one key stands for three and `flushDeferredDashboardWork`'s `i*80` ms stagger
        // (`map-interactive.js:33-40`) has nothing left to stagger: the catch-up is one frame.
        if self.defer.holding() {
            if self.now >= (*self.next_cal).min(*self.next_wx) { self.defer.park(super::chalk_defer::DATA); }
            return;
        }
        if let Some(rx) = self.fetch.take() {
            match rx.try_recv() {
                Ok(mut f) => {
                    // Soak 2026-12-08 WATCH item: a failed source used to blank its whole section
                    // for one refresh interval (the adoption below replaced EVERYTHING). Each failed
                    // section now keeps the last accepted value, like the web UI's loaders do.
                    f.data.carry_forward(&self.data);
                    let s = &f.data.settings;
                    self.sum.data_loads += 1;
                    self.sum.data_errors = f.data.errors.len();
                    self.sum.first_data_ms.get_or_insert(self.now);
                    // Soak 2026-12-08 (P3): the count alone could not name the failing source,
                    // and a failed source blanks its whole section for one refresh interval.
                    // `err=` goes at the END so positional awk fields in the sampler stay put;
                    // detail is sanitized (control chars / newline / `[` `]` `,` -> space, 96 cap)
                    // so one source's text can never break the line shape.
                    let err_attr = if f.data.errors.is_empty() {
                        String::new()
                    } else {
                        let parts: Vec<String> = f.data.errors.iter().map(|e| {
                            let d: String = e.detail.chars()
                                .map(|c| if c.is_control() || matches!(c, '[' | ']' | ',') { ' ' } else { c })
                                .take(96)
                                .collect();
                            format!("{}:{}", e.source, d.trim())
                        }).collect();
                        format!(" err=[{}]", parts.join(","))
                    };
                    println!("DATA load={} ok={} errors={} in={}ms (cal {}m, wx {}m){err_attr}",
                        self.sum.data_loads, crate::data::load::SOURCES.len().saturating_sub(f.data.errors.len()), f.data.errors.len(), f.ms,
                        s.refresh_cal_minutes, s.refresh_wx_minutes);
                    *self.next_cal = self.now + s.refresh_cal_minutes.max(1) * 60_000;
                    *self.next_wx = self.now + s.refresh_wx_minutes.max(1) * 60_000;
                    // 1.5.26's `loadWeather` retries a failed weather fetch after 15 s × the retry
                    // count, capped at 2 min, and resets on success (`weather.js:67-90`). Without
                    // this the native loop waited a whole weather interval (30 min by default).
                    if f.data.errors.iter().any(|e| e.source == "weather") {
                        self.sum.wx_retry = (self.sum.wx_retry + 1).min(8);
                        *self.next_wx = (*self.next_wx).min(self.now + weather_retry_ms(self.sum.wx_retry));
                    } else {
                        self.sum.wx_retry = 0;
                    }
                    // showSeconds may have flipped: re-arm the clock deadline on the new cadence.
                    *self.show_secs = s.show_seconds;
                    *self.next_clock = (*self.next_clock).min(super::fgeom::next_tick(self.now, *self.show_secs));
                    if super::host::usable(&f.data) {
                        *self.data = f.data;
                        // F1: the feed. `CONFIG.weatherAlerts.minSeverity` + `activeAlerts` over
                        // the accepted document (`:12-31`), and the dock/mute state seeded from
                        // the FIRST settings payload only (a HIDE must survive a refresh).
                        self.alerts.seed_dock(&self.data.settings.raw);
                        self.alerts.set_demo(self.data.demo); // F7: `html.demo-mode` top offsets
                        // `weatherAlerts.enabled` gated (`data/weather_alerts.rs::gated_active`,
                        // `settings-alerts.js:35-41`): off paints an EMPTY list, so the bar and tab
                        // hide exactly as `renderAlerts`' `mode:"hidden"` branch does.
                        let list = crate::data::weather_alerts::gated_active(&self.data.settings.raw, &self.data.weather.raw, self.epoch_ms);
                        if self.alerts.set_active(list, self.now) { *self.full_paint = true; }
                        *self.idle_cfg = crate::data::idletype::IdleType::from_settings(&self.data.settings); // F3e1: the delay follows the ACCEPTED settings
                        self.dm.retarget(&self.data.settings); // F3g-display: both modes follow the ACCEPTED settings
                        // FX8a: `CONFIG.showInteractiveMaps` (`config-runtime.js:88-97`) is resolved from
                        // the SETTINGS — the frame loop's startup resolve runs before any payload exists,
                        // so without this the map's `.locbtn` and its route stay off on every live boot.
                        crate::data::map::use_enabled(crate::data::map::resolve_enabled(&self.data.settings));
                        super::control_route::seed_live(self.app, self.data, self.epoch_ms);
                        *self.full_paint = true;
                    } else {
                        // every source failed: keep the scene already on screen
                        self.sum.data_kept += 1;
                        println!("DATA kept the last scene (no usable section)");
                    }
                }
                Err(TryRecvError::Empty) => *self.fetch = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
        }
        // Only between fetches: adopting one re-arms `next_cal`, which would drop the request.
        if self.fetch.is_none() && super::settings_watch::changed(self.now) { *self.next_cal = 0; }
        if self.fetch.is_none() && self.now >= (*self.next_cal).min(*self.next_wx)
            && let Some(l) = self.loader {
                super::settings_watch::sync();
                *self.fetch = Some(super::host::spawn_fetch(l));
            }
    }
}

/// F1: the wheel/pointer -> scroll-region seam, MOVED out of `frame.rs` (which sat exactly at its
/// 400-line cap) with no logic change; the loop calls it once per event where the block used to
/// sit. A wheel notch scrolls the region under the pointer (WebKit scrolls the scrollable area the
/// cursor is over; a notch over no region only cancels/re-arms the idle treadmill). A press over a
/// region opens the drag IN it; the matching moves/end feed the region that owns the gesture.
pub fn scroll_feed(ev: &crate::input::xevents::InputEvent, regs: &mut [regions::Region], active: &mut Option<usize>) {
    if let crate::input::xevents::InputEvent::Wheel { x, y, .. } = ev
        && let Some(i) = regs.iter().position(|g| regions::contains(g.rect, *x, *y)) { regs[i].scroller.handle(ev); }
    let Some((x, y)) = super::fgeom::point(ev) else { return };
    match ev {
        crate::input::xevents::InputEvent::PointerDown { .. } | crate::input::xevents::InputEvent::TouchBegin { .. } => {
            if let Some(i) = regs.iter().position(|g| regions::contains(g.rect, x, y)) {
                *active = Some(i);
                regs[i].scroller.handle(ev);
            }
        }
        _ => {
            if let Some(i) = *active {
                regs[i].scroller.handle(ev);
                if super::fgeom::is_end(ev) { *active = None; }
            }
        }
    }
}

/// FX7: re-point the live fade at the lane's NEW indices after a sectionwise refresh. Returns
/// false when the fade cannot follow (the lane went away, or its line count changed) — the caller
/// then settles it. An empty driver (no fade in flight) always "succeeds" and does nothing.
fn refollow(old: Option<&[usize]>, new: Option<&[usize]>, anim: &mut AnimDriver) -> bool {
    match (old, new) {
        (_, None) => !anim.active(),          // the lane vanished: the fade has no target left
        (Some(o), Some(n)) if o == n => true, // the lane did not move: nothing to re-point
        (Some(o), Some(n)) => anim.retarget(o, n),
        (None, Some(_)) => !anim.active(),    // no lane when the fade began: nothing to follow
    }
}

/// The retry delay after `retry` consecutive failed weather loads: `min(15 s × retry, 2 min)`,
/// 1.5.26's `Math.min(15000*retryNo,120000)` with `retryNo` capped at 8 (`weather.js:68-69`).
pub fn weather_retry_ms(retry: u32) -> u64 {
    (15_000 * u64::from(retry.clamp(1, 8))).min(120_000)
}

/// The lane's next dwell deadline (same rule the full-paint branch applies after a rebuild).
fn now_dwell(text: String, data: &DashboardData, now: u64, show_secs: bool) -> u64 {
    now + msglane::dwell_ms(&text, &data.settings, now as i64, show_secs)
}
