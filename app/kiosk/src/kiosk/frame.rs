//! The frame loop: sleep until the next deadline, route input (taps + scroll), tick the
//! clock, pick up finished data fetches, repaint only the damage and present.
//!
//! Timers (all deadlines are absolute monotonic ms, so a slow frame cannot drift them):
//! * clock — the next whole second; each tick damages ONLY the clock rect (the text item is
//!   re-shaped when the minute changes, the rect is presented either way);
//! * scroll — 16 ms while any scroller is mid-drag/fling, else none;
//! * data — the 1.5.26 refresh intervals from settings (`refreshCalMinutes`,
//!   `refreshWxMinutes`) drive one background fetch each; frames never wait for HTTP.
//!
//! Scene lifecycle (S5b): the scene is BUILT by the [`SceneSource`] — live
//! `scene_build::build_dashboard` over the S1 `DashboardData`, or a captured `--scene` — once at
//! startup with empty data, on every data arrival, and at local midnight. A build is followed by
//! a FULL repaint; every other frame repaints damage only. Between builds the loop edits the
//! built list in place: the scroll regions are a canvas translate and the clock is one live
//! `Value` item.
//!
//! No busy loop: every iteration blocks in `Host::wait_input` until the nearest deadline
//! (or input, whichever comes first). An idle kiosk wakes once a second.
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use super::actions::{self, Date, TapRouter};
use super::alertbar;
use super::evmap;
use super::msgfade_layer; use super::msgopts;
use super::display_modes::Modes;
use super::surfaces;
use super::lifecycle;
use super::host::{Host, Loader, SceneSource, fonts_dir, spawn_fetch, Fetched};
use super::fgeom::{next_tick, point};
use super::app_route;
use super::frame_clock;
use super::frame_compose::{self, TickCache};
use super::frame_damage;
use super::frame_events;
use super::frame_msg;
use super::dock;
use super::frame_step; use super::panic_guard; use super::frame_dock;
use super::{layers, surfpaint};
use super::msglane;
use super::overlay;
use super::regions;
use super::refresh;
use super::rotator;
use super::snapback;
use super::idle_return::IdleReturn;
use super::dsleep_wire::Wire;
use super::scene;
use crate::anim::clock::{AnimDriver, ManualClock};
use crate::anim::message::LITE_STEP_MS;
use crate::render::Item;
use super::summary::Summary;
use crate::data::alerts::Alert;
use crate::data::DashboardData;
use crate::input::tap::{BindMode, TapMachine, TapOptions};
use crate::input::xevents::InputEvent;
use crate::render::{Replay, load_faces};
use crate::time::tz::Zone;

/// Frame pace while a scroll gesture/fling is live (60 fps).
const FRAME_MS: u64 = 16;
/// How often the loop looks for a finished background fetch (the wake that carries it).
const DATA_POLL_MS: u64 = 100;

pub struct RunOpts {
    /// Control-server port for the S1 client (None = no data worker: the scene alone drives
    /// the loop). The loop only starts fetching when a loader is handed to it.
    pub port: Option<u16>,
    /// Stop after this many ms (None = run until killed).
    pub seconds: Option<u64>,
    /// `--scene FILE`: a captured display list instead of the live builder.
    pub scene: Option<String>,
    /// `--png FILE`: save the final frame there at exit (evidence for the Xvfb run).
    pub png: Option<String>,
    /// G6b `--messages FILE` (shots mode): a synthetic compliment payload file feeds the lane
    /// instead of the control-server fetch (privacy: evidence runs never read the device's messages).
    pub messages: Option<String>,
}

/// Rebuild the presented scene from the base list: region translates, then the clock.
/// F3g: the body lives in `overlay::compose` (this file is at its hard 400-line cap); the name is
/// re-exported so `refresh` and the loop below keep calling `compose` unchanged.
pub(crate) use super::overlay::compose;

pub fn run<H: Host>(host: &mut H, opts: &RunOpts, src: &mut dyn SceneSource, loader: Option<Loader>) -> Summary {
    run_with_alerts(host, opts, src, loader, Vec::new())
}

/// R7: the same loop with the active alert list seeded (the live inlet
/// [`AlertBar::set`](alertbar::AlertBar::set) takes the same list once `/api/weather` carries
/// `alerts`). [`run`] is this with an EMPTY list — an empty list mounts nothing, so a device with no
/// alerts paints exactly the scene it painted before the bar was wired.
pub fn run_with_alerts<H: Host>(host: &mut H, opts: &RunOpts, src: &mut dyn SceneSource, loader: Option<Loader>, initial: Vec<Alert>) -> Summary {
    let zone = Zone::load_default();
    let mut alerts = alertbar::AlertBar::default();
    alerts.set(initial);
    alerts.arm(host.now_ms()); // F1: the rotation's first tick is on the loop's deadline
    // T6-C5: the real seam — signals, the beat file under the rotator's state dir, seq continued.
    let mut life = lifecycle::Lifecycle::open(host.epoch_ms(), host.now_ms(), &rotator::state_dir());
    // R1b: the 5 s HANG beacon (tmpfs, one small write) — the launcher's watchdog reads its mtime.
    let mut alive = super::alive::Alive::open(host.now_ms());
    // T6-wire: display sleep (60 s check, wake-on-touch, suspend/resume) — only with a control
    // port: with no server there is no screen to tell anything to.
    let mut ds = Wire::new(host.now_ms(), opts.port);
    // T6-C7: `/api/todo/stream` on its own thread; SUSPEND/RESUME reach it as a hook participant.
    let (listsync, ls_handle) = match opts.port { Some(p) => { let (s, h) = super::listsync::ListSync::spawn(p); (Some(s), Some(h)) } None => (None, None) };
    if let Some(h) = ls_handle { life.add(Box::new(h)); }
    // F19: `/api/oauth-display` long poll on its own thread; SUSPEND stops it, RESUME polls again.
    let (mut oauth, oq_handle) = match opts.port { Some(p) => { let (o, h) = super::oauthqr::OauthQr::spawn(p); (o, Some(h)) } None => (super::oauthqr::OauthQr::offline(), None) };
    if let Some(h) = oq_handle { life.add(Box::new(h)); }
    let mut r = Replay::new(load_faces(&fonts_dir()));
    let mut sum = Summary::default();
    sum.cpu_start_ms = host.cpu_ms();
    let mut data = DashboardData::default();
    // F3g-display: both display modes resolve ONCE per build (D41); neither enters a fingerprint.
    let mut dm = Modes::from_settings(&data.settings, &zone.local(host.epoch_ms()));
    let vpf = (r.pm.width() as f64, r.pm.height() as f64);
    let mut b = scene::build(src, &data, host.epoch_ms(), &[], vpf, &mut sum);
    sum.rebuilds = 1;
    // R7-alertbar: mount the banner/tab over the dashboard (no-op with no alert: the default
    // scene stays byte-identical).
    alertbar::mount_in(&mut alerts, &mut b.scene, src.styles(), host.epoch_ms(), &zone, &mut r);
    snapback::restore_home(&mut b.regs, &b.scene, None); // F3d-a: grid opens at the week (grid-rows.js:162)
    // F3d-b: the idle auto-return, one lane per scroll region (settings-idle-scroll.js:130-139).
    let mut idle = IdleReturn::new(&b.scene, &b.regs);
    let mut idle_cfg = crate::data::idletype::IdleType::from_settings(&data.settings); // F3e1: once per settings payload
    let mut h24 = data.settings.clock24;
    let mut show_secs = data.settings.show_seconds;
    let (mut text, mut secs, mut ap) = b.clock.as_ref().map(|_| scene::clock_text(&zone, host.epoch_ms(), h24, show_secs)).unwrap_or_default();
    // Message rotation state (S5c): the lane's current items (`msg` empty = the built ones),
    // the fade driver, the pending swap and the next dwell deadline. G6b: the picker state,
    // the seeded draw stream, the fit gate and the persisted documents live in `rotator`.
    let mut msg: Vec<Arc<Item>> = Vec::new();
    let mut rot = rotator::Rotator::new(host.epoch_ms()); life.add(Box::new(rot.flusher())); // FX42-4: flush queued rotation documents before the final beat
    evmap::use_port(opts.port); msgopts::use_port(opts.port); crate::data::radar::use_port(opts.port); crate::data::map::use_port(opts.port); crate::data::map::use_enabled(crate::data::map::resolve_enabled(&data.settings)); evmap::use_style(&data.settings.raw); // F20 // F27: the event map's opening style (`mapImageStyle`) // F4/F5/F21: the loopback reads these surfaces make
    let mut msg_due = 0u64;
    let mut pending: Option<Vec<Arc<Item>>> = None;
    let mclock = ManualClock::new(0);
    let mut anim = AnimDriver::new(LITE_STEP_MS as i64, mclock.time_fn());
    let mut fadepaint = msgfade_layer::FadePainter::new(); // P2.1: lane background cached per fade
    let mut tc = TickCache::default(); // FX11: clock-tick compose cache
    let mut fdmg = frame_damage::Tracker::default(); let mut panics = panic_guard::Guarded::new(); // FX22: presented-scene damage for a surface change // FX28: a step that panics is logged once and the loop runs on
    let mut cur = compose(&b.scene, &b.regs, b.clock.as_ref(), &text, &secs, &ap, &msg, b.lane.as_ref());
    // F2a: one content layer per scroll region, painted once per build (never per scroll step).
    let mut lyr = layers::build(&b.scene, &b.regs, &mut r);

    let mut painted: Vec<f64> = b.regs.iter().map(|g| g.scroller.top()).collect();
    layers::report("startup", &lyr);
    let bare = super::snapback::bare_button(&cur, Vec::new(), &b.regs); // OT10: one painter for #snapback
    r.paint(&bare.0);
    let tops0 = painted.clone();
    layers::settle(&mut lyr, &b.scene, &b.regs, &tops0, &mut r); // FX95: a sliced region holds one viewport
    layers::blit_all(&mut lyr, &b.regs, &mut painted, &tops0, &mut r.pm, None); // boot: the slot is empty
    let (fw, fh) = (r.pm.width() as i32, r.pm.height() as i32);
    let full = [[0, 0, fw, fh]];
    let vp = [fw, fh];
    layers::paint_fades(&mut r, &cur, &full, if bare.2.is_empty() { &full } else { &bare.2 }); // B12: fades last
    let t0 = Instant::now();
    dm.present(host, &mut r.pm, &full, cur.bg_bytes());
    sum.frame_ms.push(t0.elapsed().as_secs_f64() * 1e3);
    sum.frames = 1; fdmg.resync(&cur); // FX22: the boot frame IS on the glass — the first surface diff starts from it
    println!("SCENE build #1 {:.2}ms items={} regions={:?} clock={}", b.ms, b.scene.items.len(), b.regs.iter().map(|g| g.name).collect::<Vec<_>>(), b.clock.is_some());
    let d0 = zone.local(host.epoch_ms());
    let mut day = (d0.year, d0.month, d0.day);

    let mut ov = overlay::OverlaySlot::new(); let mut pause_gate = super::pause::Gate::new(); // F3g: the surface above the dashboard — F27b: the pauseWhileOpen latch
    let mut app: Option<app_route::Session> = None; // F12: the live app behind an open shell
    let mut dk = dock::Dock::default(); let mut router = TapRouter::new(); // T5-dock: marquee state
    let mut tap_ptr = TapMachine::new(TapOptions { mode: BindMode::Pointer, ..TapOptions::bind_tap(None, None, None, None) });
    let mut tap_touch = TapMachine::new(TapOptions { mode: BindMode::Touch, ..TapOptions::bind_tap(None, None, None, None) });
    let mut scroll_active: Option<usize> = None;
    let mut sb_away = false; let mut cal_top0: Option<(f64, f64)>; // F3d-a (assigned before every read)
    let mut next_clock = next_tick(host.now_ms(), show_secs);
    let mut next_cal = 0u64; let mut next_wx = 0u64; // due immediately: the first snapshot arrives after frame 1
    let mut def = super::chalk_defer::Latch::new(); // F27b-3: the chalkboard's parked dashboard work
    // The first fetch is armed BEFORE the first wait: a 1 s clock deadline must not delay it.
    let mut fetch: Option<Receiver<Fetched>> = loader.as_ref().map(spawn_fetch);
    let end = opts.seconds;

    loop {
        let now = host.now_ms();
        if end.is_some_and(|e| now >= e) { break; }
        mclock.set(now as i64);
        // The wake deadline (F1 8 s rotation, F3d-b idle return — never while suspended — T6 60 s
        // display-sleep check, F14 the open app's 33 ms spin cadence) lives in `frame_step`.
        let deadline = frame_step::deadline(frame_step::Wake { now, next_clock, moving: b.regs.iter().any(|g| g.scroller.is_moving()).then(|| now + FRAME_MS), fetching: fetch.is_some().then(|| now + DATA_POLL_MS), msg_due, alerts: alerts.next_wake(now, host.epoch_ms()), anim: anim.next_wake(), end, suspended: life.suspended(), idle: idle.next_due(), ds: ds.next_tick(), app: app.as_ref().and_then(|s| s.wake_step_ms_at(now)).or_else(|| crate::kiosk::radar_route::wake_step_ms(&ov)), map: crate::kiosk::map_route::wake_at(now), mapfetch: crate::kiosk::evmap::wake_at(now), surf: ov.idle_wake(now), alive: alive.next_wake(now) });
        let deadline = dk.next_wake().map_or(deadline, |d| deadline.min(d)); // F2: one band frame while the marquee moves
        let events = host.wait_input(Some(deadline.saturating_sub(now)));
        let now = host.now_ms();
        let _ = life.wake(now, host.epoch_ms()); // T6-C5: once per WAKE — one beat per 10 min at most
        alive.beat(now); crate::kiosk::warm::tick(&mut r, now, !ov.is_open() && app.is_none(), vpf, &data.settings.profile); // R1b: the beat; FX100: the Control halo's layer, built once in idle time (both self-gated)
        if life.stopping() || !host.alive() || panics.lost() { break; } // SIGTERM/SIGINT, a dead X connection, or an FX28 panic storm
        let mut damage: Vec<[i32; 4]> = Vec::new();
        let mut recompose = false; let mut clock_only; // FX11 (assigned before every read)
        let mut full_paint = false;

        // F19: adopt a finished OAuth display poll (raise/dismiss/countdown) before input is routed.
        if super::oauthqr::step(&mut oauth, &mut ov, host.epoch_ms(), vpf, &data.settings.profile, src.styles(), &mut r) { recompose = true; damage.push(full[0]); }
        let ov_before = ov.stamp(); // F3g: a dismissal or a VIEW SWITCH repaints the frame
        for ev in &events { let _ = panics.step("input", now, || {
            // T6-wire: the capture-phase wake listeners (settings-display-sleep.js:97-104) run
            // before every other handler and are `passive` — the event is NOT consumed, so the
            // touch that wakes the screen also reaches the dashboard (the JS rule).
            if matches!(ev, InputEvent::PointerDown { .. } | InputEvent::TouchBegin { .. } | InputEvent::Key { .. }) { ds.interact(host.epoch_ms(), &zone); }
            // F3g-overlay: an open surface owns its PRESS — inside the panel it is swallowed, outside
            // it closes the surface (the matching release then reaches no press, so no tap fires);
            // Escape closes it too. A closed slot ⇒ neither fires and the loop is untouched.
            let press = matches!(ev, InputEvent::PointerDown { .. } | InputEvent::TouchBegin { .. });
            // F19: `#oauthdisplay` is a fixed full-screen scrim with no handler (`oauth-display.css:2`),
            // so while it is up a press lands on IT — the dashboard beneath never sees a tap.
            if press && oauth.visible() { return; } // FX28: `return` leaves this event's handlers (the loop's `continue`)
            // R7-alertbar: the bar/tab own their press (`settings-alerts.js:106,118,120-126`) only
            // while NO surface is open — 1.5.26's `#scrim` (z 110, `popups-alerts-maps.css:3-8`) covers
            // the z-15 bar, so under a surface that press is the scrim's. FX8e/B.
            if press && !ov.is_open() && point(ev).is_some_and(|(x, y)| {
                let mode0 = alerts.mode(host.epoch_ms());
                let hit = alerts.tap(&mut ov, x, y, host.epoch_ms(), &zone, src.styles(), &b.scene, &mut r);
                if hit && alerts.mode(host.epoch_ms()) != mode0 { full_paint = true; }
                hit
            }) { recompose = true; return; }
            // T5-dock/F3g/F17: the OWNING surface routes the press. The dock only acts while NO
            // surface is open (1.5.26's scrim covers it), an open surface ARMS a release-based tap
            // (`tap.js:251`) — or hands the press to an app that draws under it
            // (`chalkboard.js:56-57`) — and no motion reaches the dashboard meanwhile.
            {
                let mut seam = super::input_route::Seam { ov: &mut ov, app: &mut app, d: &mut data, scene: &b.scene, zone: &zone, table: src.styles(), vp: vpf, rp: &mut r, port: opts.port };
                if let Some((x, y)) = point(ev) { let t = seam.press(ev, x, y, host.now_ms(), &mut damage); if t.redraw() { full_paint = true; } if t.took() { return; } }
                if seam.motion(ev, host.now_ms(), &mut damage) { return; }
            }
            // S5d: the dashboard action table (owner key + gesture -> Action). Executed rows
            // change the scroll; screen rows print `ACTION <variant> <args> (emitted)`.
            for (key, g) in router.feed(ev, &cur, &b.regs) {
                let today = Date::new(day.0 as i32, day.1 as u8, day.2 as u8);
                if let Some(a) = actions::resolve(&cur, today, &key, g) {
                    // F3g-trigger: the seam — run it, open a surface, or print the emitted line.
                    let line = surfaces::dispatch_app(&a, &mut ov, &data, &zone, today, src.styles(), &b.scene, &cur, vpf, &mut b.regs, &mut r, &mut app, opts.port);
                    if !line.is_empty() { println!("{line}"); }
                }
            }
            // F3d-b: 1.5.26's input path cancels the idle timer (:65 via :179-181); pointer/touch
            // also land in `suspended` at the pump below, wheel/key cancel-and-re-arm here.
            match ev {
                InputEvent::Wheel { .. } | InputEvent::Key { .. } => idle.on_event(ev, &b.regs, now),
                _ => { sum.last_input_ms = Some(now); sum.cpu_input_ms = host.cpu_ms(); idle.on_event(ev, &b.regs, now); }
            }
            sum.log_taps(&cur, &b.regs, ev, &mut tap_ptr, &mut tap_touch); // S5d/FX19
            // F3d-c: a wheel notch scrolls the region under the pointer; a press opens the drag in
            // it (F1: the block moved to `refresh::scroll_feed`, this file is at its 400-line cap).
            refresh::scroll_feed(ev, &mut b.regs, &mut scroll_active);
        }); }

        // FX39/F15: EVERY step between input and the paint is contained. `ds.step`, `frame_pause::hold`,
        // `frame_msg::rotate`, `frame_step::step`, `refresh::Pickup::apply`, `alerts.pulse` and
        // `adopt_listsync` ran outside FX28's guards, so a panic on any of them still killed the process
        // (a `crash` strike) instead of costing one frame — and they run every frame. Two blocks, split at
        // the clock tick (its own guard, and `ct` is read again after it). A panicking block leaves its
        // half-done locals: the frame loses its damage, the next wake rebuilds as usual.
        let mut scrolled = false; let mut tops: Vec<f64> = Vec::new();
        let held = panics.step("frame", now, || {
        if ov.stamp() != ov_before { recompose = true; } // FX22: the recompose below diffs the damage
        if !ov.is_open() { app = crate::kiosk::control_route::release_app(app.take(), &mut alerts, host.epoch_ms()); } // F12: no surface, no live app (a pending alert preview is handed to the bar)

        // T6-wire: the 60 s check (boot.js:125), the machine -> AppState/lifecycle mirror, the
        // idle-lane visibility rebase and the wake reconcile (settings-display-sleep.js:19-31).
        ds.sync(&data.settings);
        if ds.step(&mut life, &mut sum, now, host.epoch_ms(), &zone, &mut idle, &b.regs).full_paint {
            full_paint = true; next_wx = 0; damage.push(full[0]);
        }

        // F27b-2 `pauseWhileOpen` (`clock.js:26`): while a surface is up only the clock TEXT and the rotation are held; an in-flight fade is settled here.
        super::frame_pause::hold(&mut pause_gate, super::frame_pause::Hold { defer: &mut def, now, enabled: data.pause_while_open, vp, ov: &ov, app: &app, next_clock: &mut next_clock, msg_due: &mut msg_due, anim: &mut anim, pending: &mut pending, base: &mut msg, rot: &mut rot, lane: b.lane.as_ref(), damage: &mut damage, recompose: &mut recompose })
        }).unwrap_or(false); // a panic in the block above = "not held": the clock and the paint still run
        // clock: one frame per second, damage = the clock rect only (F12: `frame_clock`).
        // FX28: the once-a-second step is contained too (`Out::default()` on a panic: no recompose, no damage).
        let ct = panics.step("clock", now, || frame_clock::tick(frame_clock::Tick {
            now,
            next_clock: &mut next_clock,
            sum: &mut sum,
            zone: &zone,
            epoch_ms: host.epoch_ms(),
            dm: &mut dm,
            day: &mut day,
            show_secs,
            h24,
            vp,
            clock: b.clock.as_ref(), text_held: held, defer: &mut def,
            text: &mut text,
            secs: &mut secs,
            ap: &mut ap,
        })).unwrap_or_default();
        clock_only = ct.recompose && !recompose; // FX11: the tick alone may take the fast path
        recompose |= ct.recompose; full_paint |= ct.full_paint;
        damage.extend(ct.damage);

        let _ = panics.step("frame", now, || {
        // message rotation (G6b): the block lives in `frame_msg` (this file is at its line cap).
        if !held && (msgopts::take_skip() || (msg_due > 0 && now >= msg_due)) {
            frame_msg::rotate(b.lane.as_ref(), &mut rot, &data, now, show_secs, host.epoch_ms(), &mut r, &cur, &mut anim, &mut sum, &mut pending, &mut msg_due);
        }

        // scroll physics, idle pump, region adoption, the away flag (F12: moved to `frame_step`).
        let st = frame_step::step(frame_step::Step { now, regs: &mut b.regs, scene: &b.scene, idle: &mut idle, cfg: &idle_cfg, suspended: life.suspended(), painted: &painted, vp, away: &mut sb_away, app: &mut app, ov: &mut ov, rp: &mut r, now_ms: now as i64, table: src.styles() });
        tops = st.tops; scrolled = st.scrolled;
        if st.recompose { recompose = true; clock_only = false; }
        damage.extend(st.damage);

        // data: pick up a finished fetch, or start the next due one (T6-C1: body in `refresh`)
        refresh::Pickup { defer: &mut def, fetch: &mut fetch, loader: loader.as_ref(), sum: &mut sum, now, next_cal: &mut next_cal, next_wx: &mut next_wx, show_secs: &mut show_secs, next_clock: &mut next_clock, data: &mut data, alerts: &mut alerts, app: &mut app, epoch_ms: host.epoch_ms(), idle_cfg: &mut idle_cfg, dm: &mut dm, full_paint: &mut full_paint }.apply();

        // F1: expiry + the 8 s multi-alert rotation (`armAlertRotation`, settings-alerts.js:80-94).
        // A rotation damages ONLY the banner rect (the text swap, `:130-142`); a list that emptied
        // takes the full path so the bar UNMOUNTS (its items are the scene tail `mount_in` added).
        if !full_paint {
            match alerts.pulse(now, host.epoch_ms(), &zone, src.styles(), &mut b.scene, &mut r) {
                alertbar::Pulse::Idle => {}
                alertbar::Pulse::Damage(rc) => { recompose = true; clock_only = false; damage.extend(regions::rect_damage(rc, vp)); }
                alertbar::Pulse::Full => { full_paint = true; }
            }
        }

        // T6-C7/FX44: adopt a debounced dock refetch AND the dock's write lane (moved to `frame_events`: this file is at its cap).
        if frame_events::adopt_frame(&listsync, &mut data, &mut ov, &mut app, &mut r) { full_paint = true; }
        });
        cal_top0 = snapback::home_state(&b.regs, &b.scene);
        // FX28: build + paint + present CONTAINED — a panic costs this frame, not the process.
        let _ = panics.step("paint", now, || {
        if full_paint {
            // G2: when the source can rebuild SECTIONWISE, do that + a damage-limited paint;
            // `apply()` returning false means "no — fall back to the full path".
            // R7-alertbar: with a bar up the refresh takes the FULL path (`Rfx::apply` would drop it).
            let handled = !(alerts.live(host.epoch_ms()) || alerts.painted()) && refresh::Rfx { cal_top0, src, b: &mut b, r: &mut r, host, sum: &mut sum, lyr: &mut lyr, cur: &mut cur, painted: &mut painted, data: &data, zone: &zone, vpf, tops: &tops, now, next_clock: &mut next_clock, text: &mut text, secs: &mut secs, ap: &mut ap, msg: &mut msg, rot: &mut rot, pending: &mut pending, anim: &mut anim, msg_due: &mut msg_due, fade: &mut fadepaint, ov: &ov, dm: &mut dm }.apply();
            // F3d-a: `apply()` composed `cur` already — recompose + damage only if the button flipped.
            if snapback::set_away(&mut sb_away, &b.scene, &b.regs) { cur = overlay::compose_over(&compose(&b.scene, &b.regs, b.clock.as_ref(), &text, &secs, &ap, &msg, b.lane.as_ref()), &ov); damage.extend(snapback::damage(&b.scene, &b.regs, vp)); } tc.note_compose(&cur, &b.scene, &ov);
            // Clock settings follow the data on BOTH paths (the tick below reads these locals).
            h24 = data.settings.clock24;
            show_secs = data.settings.show_seconds;
            if !handled {
            b = scene::build(src, &data, host.epoch_ms(), &b.regs, vpf, &mut sum);
            sum.rebuilds += 1;
            // R7-alertbar: re-mount on every rebuild (data arrival or a HIDE/tab flip).
            alertbar::mount_in(&mut alerts, &mut b.scene, src.styles(), host.epoch_ms(), &zone, &mut r);
            snapback::restore_home(&mut b.regs, &b.scene, cal_top0); // grid-rows.js:150-167
            next_clock = next_tick(now, show_secs);
            (text, secs, ap) = b.clock.as_ref().map(|_| scene::clock_text(&zone, host.epoch_ms(), h24, show_secs)).unwrap_or_default();
            // A rebuild repaints the message the lane shows (persisted); no rotation yet = the first loaded one.
            msg.clear();
            if let Some(l) = b.lane.as_ref()
                && let Some(items) = rot.paint_current(&mut r, l, &data) { msg = items; }
            pending = None;
            anim.clear();
            let dwell_text = rot.current.as_ref().map(|c| c.text.clone())
                .or_else(|| data.messages.compliment_texts.first().cloned());
            msg_due = match (&b.lane, dwell_text) {
                (Some(_), Some(t)) => now + msglane::dwell_ms(&t, &data.settings, now as i64, show_secs),
                _ => 0,
            };
            cur = overlay::compose_over(&compose(&b.scene, &b.regs, b.clock.as_ref(), &text, &secs, &ap, &msg, b.lane.as_ref()), &ov); // F3g: a held surface paints over the base
            tc.note_compose(&cur, &b.scene, &ov); lyr = layers::build(&b.scene, &b.regs, &mut r);
            layers::report("rebuild", &lyr);
            let w0 = Instant::now();
            // FX17: the tops must be the NEW regions' (a rebuild can change the region set).
            let tops: Vec<f64> = b.regs.iter().map(|g| g.scroller.top()).collect();
            surfpaint::full_paint(&mut r, &cur, &ov, &mut lyr, &b.regs, &mut painted, &tops, &full);
            dm.present(host, &mut r.pm, &full, cur.bg_bytes());
            sum.frame_ms.push(w0.elapsed().as_secs_f64() * 1e3);
            sum.frames += 1;
            println!("SCENE build #{} {:.2}ms items={} regions={:?} (full repaint)",
                sum.rebuilds, b.ms, b.scene.items.len(), b.regs.iter().map(|g| g.name).collect::<Vec<_>>());
            }
        } else {
            if recompose { let fast = clock_only && frame_compose::clock_tick(&mut tc, &mut cur, &b.scene, b.clock.as_ref(), &text, &secs, &ap, &msg, b.lane.as_ref(), &ov);
                if !fast { cur = overlay::compose_over(&compose(&b.scene, &b.regs, b.clock.as_ref(), &text, &secs, &ap, &msg, b.lane.as_ref()), &ov); tc.note_compose(&cur, &b.scene, &ov); } }
            if recompose && !clock_only { damage.extend(fdmg.diff(&cur)); } // FX22: damage what the recompose changed, not the frame (a clock tick already damaged its boxes)
            if !damage.is_empty() || scrolled || ct.present_full {
                let w0 = Instant::now();
                // repaint the damage, then blit every moved/touched scroll region over its rect
                let dmg = surfpaint::step_paint(&mut r, &cur, &ov, &mut lyr, &b.regs, &mut painted, damage, &tops); // FX23: the surface paints once, below
                // A minute pass that only moved the pixel shift presents the frame as it stands.
                let rects: &[[i32; 4]] = if ct.present_full { &full } else { &dmg };
                if !rects.is_empty() {
                    dm.present(host, &mut r.pm, rects, cur.bg_bytes());
                    sum.frame_ms.push(w0.elapsed().as_secs_f64() * 1e3);
                    sum.frames += 1;
                    sum.present_only += usize::from(ct.present_full);
                }
            }
            frame_msg::fade_frame(frame_msg::Fade { fadepaint: &mut fadepaint, anim: &mut anim, mclock: &mclock, pending: &mut pending, msg: &mut msg, r: &mut r, cur: &mut cur, base: &b.scene, regs: &b.regs, clock: b.clock.as_ref(), text: &text, secs: &secs, ap: &ap, lane: b.lane.as_ref(), ov: &ov, dm: &mut dm, host, sum: &mut sum, tc: &mut tc });
        }
        frame_dock::marquee(&mut dk, &data, vpf, now, &mut r, host, &mut dm, &mut sum, cur.bg_bytes()); // T5-dock: the band only (moved out for the line cap)
        });
        if panics.lost() { break; } // FX28: a panic storm is a broken binary — leave so the launcher sees a non-zero rc
        fdmg.resync(&cur); // FX22: what is on the glass is `cur` again
    }

    super::frame_end::finish(host, opts, &mut sum, &cur, &mut r, &mut life, &b.regs);
    sum.panics = panics.total(); sum.panic_limit = panics.lost(); sum.panic_lines = panics.lines().to_vec(); // FX28: the honest ledger, clean run or not
    sum
}
