//! S1 data client: the dashboard's local control-server loads.
//!
//! `http` is a tiny blocking HTTP/1.1 GET client dialing only `127.0.0.1:<port>` (D27: no TLS,
//! no egress, no resolver); `model` holds the typed payloads (only the fields the layout
//! reads are typed; raw JSON is kept per section); `load` is the one-call loader with
//! per-source errors kept but never fatal.
pub mod caltype;
// F22g: the Calendars page's Calendar Manager model + every write route it issues.
pub mod calendars_api;
// FX16: the Go server's calendar-source identity (the Calendar Manager's join key).
pub mod calsource;
pub mod calendarmodel;
// F22g: the Moon and Event-cache card models on the Calendars page.
pub mod calstatus;
// F22k: `GET /api/calendars` for the Quick-visibility popup's chips.
pub mod calvis;
// F22g-d: the Household Schedules card model + its whole-document writes.
pub mod hsc;
// F22n: the Household Schedules rule EDITOR's draft model (`hscEditRule`).
pub mod hsc_edit;
pub mod hsc_next;
// F22g-e: the Calendar source health card (summary + the 4-column table).
pub mod calhealth;
// F14: the Chore Wheel schedule/fairness/payload core (1.5.26 chore-wheel-core.js).
pub mod chores_api;
// F22a: the Dashboard Control console's data layer (GETs, lock status, exact write routes).
pub mod control_api;
pub mod control_pin;
pub mod system_api;
// F22m: the update-progress document (`GET /api/update/progress`), split out for the size guard.
pub mod system_progress;
pub mod display_api;
pub mod family_api;
// FX75 (Q24): the family-board footer's urgent-count clamp (negative -> 0, footer hidden).
pub mod famcount;
pub mod maint_api;
pub mod routines_api;
// F16: the Chore Wheel's write contract (exact POST bodies + the 409/failed classification).
pub mod chores_mut;
pub mod alerts;
// F10: the in-memory control token + authenticated write helpers (1.5.26 control-api.js).
pub mod auth;
pub mod decortype;

/// The 248-entry 1.5.26 default rotating-message catalog (`tools/gen_default_builtins.mjs`).
pub mod default_builtins;
// T6-wire: the `displaySleep*` preferences, resolved once per settings payload.
pub mod dsleeptype;
pub mod displaytype;
pub mod geomtype;
pub mod http;
// FX85c: the radar tiles' compressed-byte cache + the server's per-provider request budget.
pub mod radar_clock;
pub mod radar_tiles;
mod httpframe; // FX39: chunked de-framing (checked size arithmetic) + the shared byte search.
pub mod json_body;
// F21: the interactive map's loopback reads (`/api/event-map`, `/api/map/tile`) + the gate.
pub mod map;
// F10: the status-preserving write sender (`X-Dashboard-Token` + non-2xx status kept).
pub mod http_auth;
pub mod idletype;
pub mod themeconfig;
pub mod load;
pub mod lsdb;
pub mod model;
// F19: the OAuth display QR overlay's loopback long poll + presentation metadata.
pub mod oauthqr;
// F22d/F22e: 1.5.26's settings write path (`postSettings`/`applySettings`, settings-runtime.js).
pub mod settings_post;
// F22j: the Settings page's five card reads + exact write routes.
pub mod settings_page;
// F4b: the SVG-composite reader (`/api/event-map-img` answers image/svg+xml) and its painter.
pub mod svgmap;
pub mod svgmap_paint;
pub mod sse;
pub mod todo;
// F12: the To Do list payload model + the task write calls (public routes in 1.5.26).
pub mod todo_api;
// T5-dock: the dashboard Lists dock's interaction state (expanded + selected slot).
pub mod todo_dock_ui;
pub mod typography;
pub mod wxdetail;
pub mod birthdays;
pub mod calstale;
pub mod sunfmt;
pub mod clockfmt;
pub mod radar;
// T6-alertsrv: the `alerts` array the server folds into `/api/weather`.
pub mod weather_alerts;

pub use birthdays::Birthday;
pub use load::{DashboardData, SourceError, load_dashboard, summary_lines};
