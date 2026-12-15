//! F3g-surface — the frame loop's ONE `ACTION` seam for the surfaces the slot can hold.
//!
//! `frame.rs` calls exactly one `dispatch` per resolved action; this module is it. It owns the
//! routing, not the painting:
//! * [`Action::DayPopup`] is handed whole to `daypop::dispatch` (that chunk owns the day model,
//!   the payload selection and the `#pop` panel read-back) — behaviour, arguments and the
//!   `ACTION ... (emitted)` fallback are exactly what they were before this module existed;
//! * [`Action::AppLauncher`] — a tap on `button.cb-launch#cblaunch` (`actions.rs` module table) —
//!   builds the launcher surface and opens it in the overlay slot here;
//! * [`Action::WeatherDayPopup`] — a tap on a forecast cell `div.wxday[k]` of the DASHBOARD
//!   (`actions.rs:14,345`; `weather-now.js:24-35` binds the strip's delegated tap) — is handed to
//!   [`wxpop::open`], which builds `#pop.weatherpop` for that forecast day and REPLACES the slot's
//!   contents. It is a base-frame trigger, not an in-overlay one: `#scrim` covers the strip while
//!   any popup is up, so the cell cannot be tapped then (`surfaces::tap` consumes inside taps).
//!
//! Launcher geometry is `scene_build::build_launcher_overlay`, i.e. the C1 layout already gated
//! against the WebKit captures; this module never computes a box. The payload is `Value::Null`
//! on purpose: `apps_from_payload` then falls back to the frozen 1.5.26 registry
//! (`app-launcher.js:108-199`), so the surface is correct with or without a live app list.
//!
//! The slot rect is read back off the built items — the `section.app-launcher-panel` box for the
//! tap-outside test and the `button.app-launcher-close#applauncherclose` box for the dismiss
//! control — the same read-back `daypop` uses for `#pop`/`#popclose`, so the hit geometry can
//! never drift from the picture.
//!
//! Close behaviour mirrors `app-launcher.js:362-370` (`bindAppLauncherShell`):
//! `bindTap(close, …closeAppLauncher())`, `bindTap(root, e => if (e.target === root) close…)`
//! (a tap on the scrim, i.e. OUTSIDE the panel, closes) and the `Escape` keydown handler. All
//! three live in `overlay::{on_tap, on_key}` against the rects built here — this module only
//! declares which box is which.
//!
//! F3g-eventtrig — [`tap`] is the frame loop's TAP seam (it replaced the bare `overlay::on_tap`
//! call in `frame.rs`). It is `overlay::on_tap` plus ONE rule: a tap INSIDE an open day popup that
//! lands on one of its event cards opens the EVENT popup in the same slot.
//! 1.5.26 does exactly this — `showDayPopup`'s delegated `click` handler
//! (`day-popup.js:167-172`) reads `card.dataset.dtEvid` and calls `showEventPopup(ev)`, which is a
//! `popupOpenTransaction` (`event-popup.js:69`). That transaction REPLACES `#pop`'s mode, title,
//! `#popwhen` and `#popbody` (the day popup's own nodes are `replaceChildren`-ed away), so there
//! is no stack and no "back to the day popup": closing the event popup returns to the DASHBOARD,
//! exactly as this slot does. The day popup's cards, facts and panel are gone with its items, so
//! the slot holds only the event popup — the faithful behaviour, not an approximation of one.
//!
//! C3/C5 (t5-evtaps) — [`dispatch`] owns two more rows of the action table: a dashboard AGENDA
//! ROW (`div.agev`) and a calendar CHIP / all-day bar (`div.ev`) each open the detail popup of the
//! event they were painted from (`calendar-agenda.js:9-15`, `calendar-grid-rows.js:120`/`:64`).
//! The event is resolved by the `uid` its owner key carries (`kiosk::evtap`), never by the row or
//! slot index, and the surface is the same `build_popup_event` the day-popup card tap opens — one
//! event popup for three triggers. `+N more` (`div.more`) keeps bubbling to its day cell.
//!
//! A tap inside the panel that is NOT on a card, a view toggle or the dismiss control is still
//! consumed with no behaviour change (`overlay::on_tap`), and a tap outside / `Escape` still
//! dismisses. With no style table the deterministic `--scene` path cannot theme the event popup,
//! so the tap stays a plain inside tap (the surface is left exactly as it was) — the same posture
//! `daypop::dispatch` takes for a popup it cannot build.
use crate::data::DashboardData;
use crate::render::{Replay, Scene};
use crate::scene_build::build_popup_event_map;
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::actions::{self, Action, Date};
use super::app_route;
use super::apps;
use super::osk_host::TapOut;
use super::daypop;
use super::calwrite_tap;
use super::evtap;
use super::msgopts;
use super::simplepop;
use super::evmap;
use super::evmap_tap;
use crate::scene_build::simplepop_dates::Day;
use crate::scene_build::simplepop_managed;
use super::overlay::{self, OverlayKind, OverlaySlot};
use super::radar_route;
use super::map_route;
use super::wxpop;
use super::regions::Region;

pub use super::launcher_route::open;

/// The fact index of the day-popup CARD under `(x, y)`, if an open day popup painted one there and
/// the point is not on the surface's own controls. `None` ⇒ the tap is not a card tap and
/// `overlay::on_tap` keeps its exact old behaviour.
fn card_fact(slot: &OverlaySlot, x: f64, y: f64) -> Option<usize> {
    let o = slot.active()?;
    if o.kind() != OverlayKind::DayPopup || !o.hit(x, y) || o.on_close(x, y) || o.toggle_at(x, y).is_some() {
        return None;
    }
    o.card_at(x, y)
}

/// The app id under `(x, y)` when the slot holds the LAUNCHER: the nine tiles are painted surfaces
/// (`button.app-launcher-tile[i]`) and a press on one is the tile's own `bindTap`
/// (`appLauncherTile`, `app-launcher.js:311`) — without this read-back every inside tap was
/// swallowed by `overlay::on_tap` and all nine tiles were inert.
fn launcher_tile(slot: &OverlaySlot, x: f64, y: f64) -> Option<&'static str> {
    let o = slot.active()?;
    if o.kind() != OverlayKind::Launcher || !o.hit(x, y) || o.on_close(x, y) {
        return None;
    }
    apps::tile_at(o.items(), x, y)
}

/// The frame loop's TAP seam (`frame.rs`, one resolved press): a LAUNCHER TILE dispatches
/// `AppOpen(id)` (closing the launcher, then opening the app's shell — `launchDashboardApp`,
/// `app-launcher.js:373-379`); otherwise open the EVENT popup when the press lands on a day-popup
/// card, else fall through to the slot's own rules. True = consumed.
///
/// F12: while an APP is open its live session owns every press — the body's painted hits, its
/// fields (which raise `#osk`) and its submit all route through [`app_route::Session::tap`]. A
/// press outside the panel is the slot's dismiss (the session is dropped with the surface).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
pub fn tap_app(slot: &mut OverlaySlot, x: f64, y: f64, zone: &Zone, table: Option<&StyleTable>, base: &Scene, vp: (f64, f64), profile: &str, theme: &str, clock24: bool, rp: &mut Replay, app: &mut Option<app_route::Session>, port: Option<u16>, now_ms: u64) -> bool {
    // A press the surface owns may become a BODY DRAG (`#popbody{touch-action:pan-y}`): arm the
    // gesture here, where presses arrive, without changing what the press itself does.
    overlay::drag_begin(slot, x, y);
    // F18: a writeback surface (the event form / the delete confirmation) owns every press while
    // it is up — its fields raise `#osk`, its buttons act, and a press outside it dismisses.
    if calwrite_tap::is_open()
        && let Some(table) = table
            && calwrite_tap::tap(slot, x, y, now_ms as i64, zone, table, base, rp) {
                return true;
            }
    // F18: the event popup's own Manage/Delete buttons (`calendarWritebackEventActions`), then the
    // day popup's `+ Add event` row (`calendarWritebackMountDayAdd`).
    if let Some(table) = table
        && calwrite_tap::overlay_action(slot, x, y, now_ms as i64, zone, table, base, rp) {
            return true;
        }
    if !slot.is_open() {
        *app = None; // the surface was dismissed elsewhere: no app can outlive it
    }
    if let Some(s) = app.as_mut()
        && slot.active().is_some_and(|o| o.kind() == OverlayKind::App) {
            let t = s.clock(now_ms as i64); // the console's own (wall) clock — see `Session::clock`
            if s.tap(x, y, t, rp) == TapOut::Outside {
                *app = None;
                slot.close();
            } else {
                slot.open(s.overlay()); // the app repainted: the slot's stamp moves with it
            }
            return true;
        }
    if let Some(id) = launcher_tile(slot, x, y) {
        // F20: the radar tile opens the live overlay (`openRadar()`), not the F8 placeholder.
        if id == "radar" && radar_route::open_at(slot, vp, profile, clock24, now_ms as i64, rp) {
            *app = None;
            return true;
        }
        apps::dispatch(&apps::AppOpen::new(id), slot, vp, profile, theme, rp);
        // F12: an app WITH a native body mounts its live session over the shell it just opened;
        // every other app keeps the F8 placeholder.
        // F25-4's `theme` is the ONE source: `Session::open` seeds the session + its keyboard.
        if let Some(s) = app_route::Session::open(id, port, vp, profile, theme, rp) {
            slot.open(s.overlay());
            *app = Some(s);
        }
        return true;
    }
    // F21: the open interactive map owns every press (pan, presets, keys, close) before the rest.
    if map_route::tap(slot, x, y, now_ms as i64, rp) {
        return true;
    }
    // F21: the event popup's `.locbtn` opens it (`event-popup.js:39-42` `openInteractiveMap`),
    // gated on `showInteractiveMaps` by the builder that painted the button.
    if let Some(q) = evmap_tap::locbtn_at(slot, x, y)
        && map_route::open_at(slot, vp, &q, now_ms as i64, rp) {
            *app = None;
            return true;
        }
    // F20: the open radar owns its controls (play/step/scrub/close) before the slot's rules.
    if radar_route::tap(slot, x, y, now_ms as i64, rp) {
        return true;
    }
    // F4 follow-up: a press on the open event popup's `.mapstyle`/`.mapzoom` reloads the tile.
    if evmap_tap::tap(slot, x, y, table, base, rp) {
        return true;
    }
    // F6: a shared small-modal popup owns every press while it is up — its buttons are the
    // caller's hit table, and a press outside it (or on `#popclose`) closes it.
    if simplepop::tap(slot, x, y, zone, now_ms as i64, table, base, rp) {
        // FX62-4: a `managedScheduleOpenControl()` press mounts the console here (Household Schedules owed).
        crate::kiosk::managed_control::open(slot, app, vp, profile, theme, port, rp);
        return true;
    }
    if let (Some(fact), Some(table)) = (card_fact(slot, x, y), table) {
        let facts = slot.active().and_then(|o| o.facts().get(fact)).cloned();
        if let Some(facts) = facts {
            // F4 follow-up: a card's event reaches the map too, so it is armed the same way
            // (FX10: worker task + skeleton, the answer lands on the frame step's `pickup`;
            // FX24: a cached location paints its map in this press frame).
            let (seq, map) = evmap::open_start(&facts.location);
            let ev = build_popup_event_map(&facts, &map, zone, table, base, rp);
            evmap_tap::arm(&ev, &facts, zone, &map, table, seq);
            // FX58: the card's event popup owes the writeback section exactly like a chip/agenda
            // tap's (`calendarWritebackEventActions`, `calendar-writeback.js:106-112`): the first
            // frame paints without it, `calcap` adds it when the registry answers.
            super::calcap::arm_event(&facts, zone);
            evtap::mount(slot, ev, None);
            // FX24: a cached map is already IN this popup (no `pickup` will follow), so the
            // profiler's timeline closes on the first present, exactly like a worker's answer.
            if matches!(&map, crate::scene_build::event_map::MapState::Ready(r) if r.img.is_some()) {
                super::evmap_prof::mark(super::evmap_prof::Mark::Popup);
            }
            return true;
        }
    }
    // F23-3: a press on a row of the OPEN fit dock sheet is handled in `kiosk::sheet_route`
    // (`input_route::Seam`, which is the only seam with the dashboard data those rows open
    // popups from). Everything else here is unchanged.
    // F5/F27b-2: the message popup's own four buttons fire from the panel's PAINTED keys
    // (`messages-options.js:142-145` binds them with `bindTap`); `on_tap` would swallow the press
    // first, which is why they were dead on the device before this read-back existed.
    if let Some(a) = msgopts::button_at(slot, x, y) {
        msgopts::act(&a, slot);
        return true;
    }
    overlay::on_tap(slot, x, y)
}

/// [`tap_app`] without a live app — the seam as every earlier chunk knows it (no session can be
/// open, so the behaviour is byte-identical to the pre-F12 tap).
#[allow(clippy::too_many_arguments)]
pub fn tap(slot: &mut OverlaySlot, x: f64, y: f64, zone: &Zone, table: Option<&StyleTable>, base: &Scene, vp: (f64, f64), profile: &str, rp: &mut Replay) -> bool {
    // The shipped clock default (`CONFIG.clock24: true`); the live seam passes the setting.
    tap_app(slot, x, y, zone, table, base, vp, profile, "basic", true, rp, &mut None, None, 0)
}

/// The frame loop's action seam: execute, else open the surface this module owns, else return
/// the line to print. An empty string means "handled — print nothing".
///
/// This is the pre-F12 shape (no live session, no control-server port) so every existing caller
/// keeps its signature; [`dispatch_app`] is the frame loop's form, which may MOUNT an app.
#[allow(clippy::too_many_arguments)]
pub fn dispatch(
    a: &Action,
    slot: &mut OverlaySlot,
    data: &DashboardData,
    z: &Zone,
    today: Date,
    table: Option<&StyleTable>,
    base: &Scene,
    cur: &Scene,
    vp: (f64, f64),
    regs: &mut [Region],
    rp: &mut Replay,
) -> String {
    dispatch_app(a, slot, data, z, today, table, base, cur, vp, regs, rp, &mut None, None)
}

/// Same seam, plus the open-app slot and the control-server port: F22a's moon triple tap mounts
/// the Dashboard Control console through here (`bindTripleTap(moonButton, openCtrl, 650)`).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_app(
    a: &Action,
    slot: &mut OverlaySlot,
    data: &DashboardData,
    z: &Zone,
    today: Date,
    table: Option<&StyleTable>,
    base: &Scene,
    cur: &Scene,
    vp: (f64, f64),
    regs: &mut [Region],
    rp: &mut Replay,
    app: &mut Option<app_route::Session>,
    port: Option<u16>,
) -> String {
    if let Action::DayPopup { .. } = a {
        return daypop::dispatch(a, slot, data, z, today, table, base, cur, vp, regs, rp);
    }
    // C3/C5 (t5-evtaps): a dashboard agenda row (`div.agev`) or a calendar chip / all-day bar
    // (`div.ev`) opens that EVENT's detail popup. 1.5.26 hands `showEventPopup` the event OBJECT
    // (`calendar-agenda.js:9-15`; `calendar-grid-rows.js:120`, `:64`), and the owner key carries
    // the event's `uid` (`scene_build::evuid`), so the trigger is the event itself — never the
    // row/slot the finger landed in. `+N more` (`div.more`) carries no uid: it still bubbles to
    // the day cell and lands in the `DayPopup` arm above (`calendar-grid-rows.js:132`).
    if let Some(uid) = evtap::action_uid(a) {
        // F6: `showEventPopup` hands an event carrying valid `managedSchedule` metadata to the
        // managed-schedule popup FIRST (`event-popup.js:54-60`) — the title never gates it.
        if let (Some(table), Some(ev)) = (table, data.events.events.iter().find(|e| !uid.is_empty() && e.uid == uid))
            && let Some(info) = simplepop_managed::info(&ev.raw) {
                let when = crate::scene_build::simplepop_dates::when_label(z, ev.start_ms, ev.end_ms);
                if simplepop::open_managed(slot, info, &ev.title, &when, false, table, base, rp) {
                    return String::new();
                }
            }
        if evtap::open(slot, data, uid, z, table, base, rp) {
            return String::new();
        }
        // No cache row carries that uid (or there is no style table): the tap opens nothing and
        // the table's own `ACTION ... (emitted)` line stands.
        return a.line(actions::apply(a, cur, regs));
    }
    if let Action::WeatherDayPopup { index } = a {
        // `showWxDayPopup(index)` is a `popupOpenTransaction` (`popup-overlays.js:156-181`): one
        // `#pop` panel rewritten in place, so the slot REPLACES what it held. An unbuildable popup
        // (no style table, no such day) leaves the frame alone and the emitted line stands.
        if wxpop::open(slot, data, *index, z, table, base, rp) {
            return String::new();
        }
    }
    // F5: the message-options popup and its four buttons (`openMessageOptionsPopup`,
    // messages-options.js:180-193; the writes, :159-171). The popup REPLACES whatever the slot held
    // (`setPopupMode("messagepop")`), and each button closes it: Skip/Fewer/Remove also force the
    // next pick, which the frame loop's rotation block honours on this same wake.
    match a {
        Action::MessageOptions => {
            if msgopts::open(slot, &msgopts::first_text(data), table, base, rp) {
                return String::new();
            }
        }
        Action::MessagePopupSkip | Action::MessagePopupFewer | Action::MessagePopupRemove | Action::MessagePopupCancel => {
            if let Some(line) = msgopts::act(a, slot) {
                return line;
            }
        }
        _ => {}
    }
    // F6: the footer pill's triple tap (`bindTripleTap(#stale, …, 700)`) and the grouped
    // app-calendar chip both open one of the shared simple popups.
    match a {
        Action::HealthWarning => {
            if simplepop::open_health(slot, data, table, base, rp) {
                return String::new();
            }
        }
        Action::AppGroupPopup { date, group } => {
            // `group` = OWNER (`~g` mark) or LABEL (`--scene`); 1.5.26 routes on `rowData.owner` (grid-rows.js:106-116).
            let owner = crate::scene_build::simplepop_group::GROUPS.iter()
                .find(|(o, label, _)| *o == group || *label == group).map(|(o, _, _)| *o);
            if let (Some(owner), Some(table)) = (owner, table) {
                let day = Day::new(date.y as i64, date.m as i64, date.d as i64);
                let today = Day::new(today.y as i64, today.m as i64, today.d as i64);
                let titles = crate::scene_build::simplepop_group::event_titles(data, owner, day, z); // FX65 pending rows
                if simplepop::open_group(slot, owner, day, &titles, today, table, base, rp) {
                    return String::new();
                }
            }
        }
        _ => {}
    }
    let done = actions::apply(a, cur, regs);
    // F20: `bindTripleTap(wxPanel, openRadar, 650)` — boot.js:81 — opens the native overlay.
    if matches!(a, Action::Radar) && radar_route::open(slot, vp, &data.settings.profile, data.settings.clock24, rp) {
        return String::new();
    }
    if matches!(a, Action::AppLauncher) && open(slot, data, vp, rp) {
        return String::new();
    }
    // F23-3: the fit dock controls open the SHEET (`openDashboardFitSheet`, dashboard-fit.js:231);
    // `#fitdockclose` closes it. An unbuildable sheet (no style table) leaves the frame alone.
    if let Action::FitDockSheet { kind } = a
        && super::sheet_route::open(*kind, slot, regs, data, z, today, vp, table, base, rp) {
            return String::new();
        }
    if matches!(a, Action::FitDockSheetClose) && slot.is_open() {
        slot.close();
        return String::new();
    }
    // F22a: `bindTripleTap(moonButton, openCtrl, 650)` (`boot.js:79`) — the moon triple tap mounts
    // the console exactly as its launcher tile does (`launchDashboardApp("dashboard-control")`).
    if matches!(a, Action::Control) {
        super::app_mount::mount("dashboard-control", slot, data, vp, rp, app, port);
        return String::new();
    }
    // FX60: `#familyboardfooter` tap (`family-board-footer.js:50` `openFamilyBoard`) = its launcher tile.
    if matches!(a, Action::FamilyBoard) {
        super::app_mount::mount("family-board", slot, data, vp, rp, app, port);
        return String::new();
    }
    a.line(done)
}
