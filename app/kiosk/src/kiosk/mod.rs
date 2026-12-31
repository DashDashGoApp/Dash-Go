//! S5a: `dashgo-kiosk run` — the native kiosk's frame-loop skeleton.
//!
//! The loop is deliberately split from X: `frame::run` drives any [`Host`] (present +
//! input wait) with any [`Loader`] (one dashboard fetch), so the integration test runs
//! the real loop headless with a fake host and a fake loader. `xhost` is the only module
//! that touches the display.
//!
//! S5b scene sources: the LIVE builder (`scene`: `scene_build::build_dashboard` over the S1
//! `DashboardData`, rebuilt on every data arrival) and the `--scene FILE` capture override.
//! `regions` reads the interaction geometry (the two scrolling regions and the clock rect) from
//! whichever scene was built — the built one's own layout is the layout of record.
//!
//! `actions` (S5d) is the dashboard TAP ACTION TABLE (its recogniser router, `tap_route`, binds
//! the per-element gesture family) : owner key + gesture -> `Action` (1.5.26 JS
//! citations in the module docs). Scroll-home actions execute in the loop; screen-opening rows
//! print `ACTION <variant> <args> (emitted)`.
pub mod actions;
pub mod caldate;
pub mod calhome;
// F18: calendar writeback — the model (status/eligibility/payloads/writes) and its live router.
pub mod calwrite;
pub mod calwrite_form;
pub mod calwrite_write;
pub mod calwrite_press;
// FX62-2: the writeback form's paint spec (pure move out of `calwrite_tap`, the 400-line guard).
mod calwrite_spec;
pub mod calwrite_tap;
// FX51: calendar writeback's Save / Delete / Skip on the request lane.
pub mod calwrite_lane;
pub mod calwrite_manage;
/// FX62-2 — the PRESS-time registry read, on the request lane (`kiosk/calwrite_open.rs`).
pub mod calwrite_open;
/// FX62-4 — `managedScheduleOpenControl()`: the managed popup's route into Dashboard Control.
pub mod managed_control;
pub mod alertbar;
pub mod app_mount;
// R1b: the 5 s HANG beacon the launcher's out-of-process watchdog reads (tmpfs, one small write).
pub mod alive;
// F22e/F26: `previewAlertBanner()` (the test alert + its 15 s timer).
mod alertbar_preview;
mod alertbar_demo;
pub mod alertpop;
// F8: the nine launcher apps as a registry + the shared modal shell dispatch (`AppOpen(id)`).
pub mod app_input;
pub mod app_route;
mod app_route_act;
// FX51: the open app's request-lane adoption, one line in `app_route_act::tick`.
pub mod app_lanes;
mod app_route_seam;
mod chalk_route;
mod family_route;
// FX51: the family board's request lane (writes + the two-phase inbox unlock).
pub mod family_lane;
mod maint_route;
// FX51: the maintenance + routines request lanes (`mutate`, the day read).
pub mod maint_routines_lane;
mod routines_route;
mod wheel_route;
// FX51: the chore wheel's request lane (`saveChange` POST + the 409 reload).
pub mod wheel_lane;
pub mod bar_tap;
pub mod apps;
pub mod daypop;
#[cfg(test)]
mod daypop_tests;
// T5-dock: the dashboard Lists dock's live seam (tap -> expand/slot/check/open, ticker marquee).
pub mod dock;
// FX40: the dock check-off's write lane (one POST per release, off the frame thread).
pub mod dock_lane;
// F23-2: the `#app` grid (plain / fit-stack) -> `#calwrap` + `#calhead` rects.
pub mod grid;
pub mod dragscroll;
// T6-C6: the display-sleep v2 client (schedule + serial/override/pending machine, POST effects).
pub mod displaysleep;
pub mod display_modes;
pub mod display_shift;
// T6-wire: the display-sleep client + lifecycle wired into the live frame loop.
pub mod dsleep_wire;
// C3/C5: the event-detail tap (agenda row / chip / all-day bar) resolved by uid.
pub mod evmap;
// FX24: the event map's per-location meta + pixmap cache (D49-2) and its phase profiler.
pub mod evmap_cache;
pub mod evmap_prof;
pub mod evmap_probe;
pub mod evmap_wake;
pub mod msgfade;
pub mod msgfade_layer;
mod frame_pause;
pub mod pause;
pub mod msgopts;
pub mod evtap;
pub mod frame;
pub mod frame_events;
pub mod frame_clock;
pub mod warm; // FX100: the Control halo's layer, built in idle time
// F27b-3: the CHALKBOARD-only deferral (`deferDashboardWork`) — the latch, its kinds and the
// catch-up rule (`map-interactive.js:21-40`).
pub mod chalk_defer;
pub mod chalk_save;
pub mod frame_step;
pub mod frame_end;
// FX28: panic containment for the loop (catch_unwind + the storm policy) and the dock band step
// it moved out of `frame.rs` to stay under the line cap.
pub mod panic_guard;
pub mod frame_dock;
mod frame_msg;
pub mod frame_compose;
// FX22: damage from the presented-scene diff instead of the whole frame (a surface change).
pub mod frame_damage;
pub mod heartbeat;
pub mod hooks;
pub mod import;
// R1: where the 1.5.x store lives — its diagnostic status file and the bounded retry that reads it.
pub mod import_diag;
pub mod host;
pub mod idle_return;
pub mod fgeom;
pub mod input_route;
pub mod layers;
pub mod layers_slice;
// FX23: the open surface is painted ONCE per frame (the base pass hands it to the surface paint).
pub mod launcher_route;
pub mod sheet_route;
pub mod settings_watch;
pub mod surfpaint;
// T6-C5: signals, the real beat file and the suspend/resume entry points (plan:163, D10).
pub mod lifecycle;
// T6-C7: the SSE consumer for `/api/todo/stream` (own thread; results via channel).
pub mod listsync;
pub mod listsync_log;
pub mod msglane;
pub mod offscreen;
// F9: the native TEXT FIELD (value/caret/selection/maxlength/multi-line) and its four 1.5.26
// digit formatters.
pub mod textfield;
// F9: one field as paint items — box, value/placeholder run, selection wash, T2c caret.
pub mod textfield_paint;
// F9: the LIVE on-screen keyboard state machine (layers, shift/caps, edits, submit/hide).
pub mod osk_live;
// F9: app shell + painted fields + the keyboard panel, composed and tap-routed in 1.5.26's order.
pub mod osk_host;
pub mod overlay;
// F19: the slot (and its above-layer) — moved out of `overlay.rs` for the 400-line guard.
mod slot;
// F19: the OAuth display QR overlay's live half (adopt the poll, run the countdown).
pub mod oauthqr;
// F10: the PIN pad's state machine + the unlock call into `data::auth`.
pub mod pinpad;
mod overinput;
mod overpaint;
pub mod popscroll;
pub mod regions;
// FX40: the reusable REQUEST LANE — blocking loopback HTTP off the frame thread.
pub mod req_lane;
pub mod refresh;
pub mod msgfit;
pub mod msgstore;
pub mod rotator;
pub mod snapback;
// FX100: per-item owner classifications memoised across frames (no per-frame string walks).
pub mod scene_index;
pub mod scene;
// T7: the `--scene-name splash|safe-mode` status pages (plan D13).
pub mod status;
pub mod summary;
pub mod simplepop;
// FX51: the shared small popups' request lane (silence / override / a group row's write).
pub mod simplepop_lane;
// FX58: the calendar-writeback CAPABILITY check at popup open, on the request lane.
pub mod calcap;
// FX51: one frame-step seam that drains both popup lanes.
pub mod popup_lanes;
pub mod evmap_tap;
pub mod msgpin;
pub mod actions_gesture;
pub mod appdialog;
pub mod surfaces;
pub mod radar_pool;
pub mod radar_route;
// F21: the interactive map's live half (OSM tile pool, pan, zoom presets, OSK search, idle).
pub mod map_lane;
pub mod map_route;
// F21: the map's RUN state (state machine, search buffer, OSK state, bounded tile pool).
pub mod map_run;
pub mod radar_snapshot;
// F22a: the Dashboard Control console's Session methods (app_route keeps the fields).
pub mod control_route;
// FX67: the console's live `#osk` panel (append + the focused field's tag), split out for the
// 400-line guard.
pub mod control_route_osk;
pub mod control_scroll;
// FX14: `focusCtrlSection` — a card that opens is scrolled into the page port.

// FX14: the console's last accepted dashboard load (split out of control_route for the line cap).
pub mod control_feed;
// FX26a: the console's PRESSED paint (`:active` / `.tapdown` -> `--ctrl-accent-bg-strong`).
pub mod control_press;
pub mod tap_route;
// FX19: the scene a PRESS is hit-tested against (region items at their live scroll tops).
pub mod hitscene;
pub mod wxnotes;
pub mod wxpop;
pub mod xhost;

pub use frame::{RunOpts, run, run_with_alerts};
pub use overlay::{Overlay, OverlayKind, OverlaySlot};
pub use host::{Host, Loader, SceneSource, usable};
pub use scene::{LiveScene, StaticScene, seam_from};
pub use summary::Summary;