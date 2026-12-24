//! F8-app-registry — the nine launcher tiles as an APP TABLE, and the `AppOpen(id)` dispatch that
//! turns a tile tap into a mounted app shell.
//!
//! 1.5.26 source of truth (`app/ui/js/app-launcher.js` at tag v1.5.26):
//!
//! * the registry is CODE-OWNED — `const DASHBOARD_APPS = Object.freeze([...])` (`:108-199`), nine
//!   entries with `{id, order, title, description, ariaLabel, icon, available, launch}`;
//!   `availableDashboardApps()` (`:204`) returns them SORTED BY `order`, nothing else.
//! * the tile is `button.app-launcher-tile[data-app-id=…]` bound to `launchDashboardApp(app.id)`
//!   (`appLauncherTile`, `:295-313`); the grid is `apps.map(appLauncherTile)` (`:314`).
//! * `launchDashboardApp(id)` (`:373-379`) is the whole dispatch:
//!   `const app = availableDashboardApps().find(c => c.id===id); if(!app){…}` →
//!   `closeAppLauncher()` → `try{ await app.launch(); } catch { openAppLauncher();
//!   setAppLauncherStatus("Unable to open " + app.title + ". Try again."); }`.
//!   So a tile CLOSES the launcher first and then opens the app — never both at once — and a
//!   failed launch reopens the launcher with a status line. Our shell is built synchronously, so
//!   the only failure left is an unknown id, which keeps the same arrow: the launcher stays open.
//!
//! HIDDEN RULE (the whole answer for 1.5.26): every one of the nine entries declares
//! `available: () => true` (`:112-198`, one per entry), and `availableDashboardApps()` does not
//! filter on settings, profile, tier or device state — it only sorts. The ONE hide path in the
//! release is the payload the server may hand the dashboard: `apps_from_payload`
//! (`scene_build::launcher`) drops an entry whose `available` is `false`, which is the same
//! `available()` filter the tile list applies. So on a stock 1.5.26 install NOTHING is hidden, and
//! the only way a tile disappears is a live payload entry marked unavailable. [`hidden`] is that
//! rule as code (and a test pins the stock answer: empty).
//!
//! Every entry also carries the DOM identity of the app's own root, panel, head, close button and
//! body, read out of `app/index.html` (the static shell every app mounts into) so the shell's owner
//! keys are the real ones — `#maintenance` is `div[15]` of body, `#listsapp` `div[12]`, etc.
use serde_json::Value;
use std::sync::Arc;

use crate::render::scene::Item;
use crate::render::Replay;

// F9: the TEST-ONLY app body (one input + one textarea) the live-keyboard tests drive. Never in
// `APPS`, so it is not a launcher tile.
pub mod demo;
// F12: the native lists app (`openListsApp("todo")`) — state machine + backend actions.
pub mod lists;
// F14: the Chore Wheel app state machine (tap / frame / write) the live loop drives.
pub mod chorewheel;
pub mod family;
pub mod chalk;
// F16: the Maintenance Tracker state machine.
pub mod maint;
// F16: the Routines state machine.
pub mod routines;
// F22a: the Dashboard Control console state machine (PIN gate, tabs, Overview, idle relock).
pub mod control;
// F22-hotspot: the console's six pages, one module each (taps + lazy reads + painter entry).
pub mod control_pages;
// F22d: the Display page's lazy card writes (kept out of `control.rs` line budget).
pub mod control_content;
pub mod control_content_form;
// FX67-1: the Messages page's live OSK seam (every `oskInput` field on `#ctrlpage-content`).
pub mod control_content_osk;
pub mod control_content_write;
pub mod control_display;
// F27c: the Theme card's three writes (`POST /api/theme`, `/api/seasonal`, `/api/theme/base`).
pub mod control_theme_acts;
pub mod control_tabs;
pub mod control_confirm;
pub mod control_locmap;
pub mod control_ui;
// F13: the Grocery slot's Quick add layer and the responsibility layer both slots share.
pub mod lists_grocery;
pub mod lists_people;
// F27f: the 80 ms checkbox PATCH BATCH (`queueTaskStatusPatch` → `/tasks/batch`).
pub mod lists_batch;
// FX40: the Lists app's request lane (load / SSE reload / writes off the frame thread).
pub mod lists_lane;

use super::overlay::{Overlay, OverlayKind, OverlaySlot};
use super::popscroll::ScrollBox;
use crate::scene_build::appshell::{self, AppShellSpec, Tier};

/// One launcher tile and the surface it opens.
pub struct App {
    /// `data-app-id` / `launchDashboardApp(id)`.
    pub id: &'static str,
    /// `order` — the sort key `availableDashboardApps()` applies.
    pub order: u32,
    /// The launcher tile's title (`DASHBOARD_APPS[].title`).
    pub title: &'static str,
    pub description: &'static str,
    /// The 1.5.26 function `launch` calls.
    pub launch: &'static str,
    /// The h2 the app's own shell paints once open (equal to `title` except where 1.5.26 differs:
    /// the radar bar says "Weather radar" and the shared Lists panel is re-titled per slot).
    pub shell_title: &'static str,
    pub tier: Tier,
    pub root_id: &'static str,
    pub root_classes: &'static [&'static str],
    pub root_idx: usize,
    pub panel_tag: &'static str,
    pub panel_class: &'static str,
    pub head_tag: &'static str,
    pub head_class: &'static str,
    pub close_tag: &'static str,
    pub close_classes: &'static [&'static str],
    pub close_id: &'static str,
    pub body_tag: &'static str,
    pub body_class: &'static str,
    pub title_id: &'static str,
    pub status_id: Option<&'static str>,
}

/// The body line every not-yet-built app paints (beta notice — `Dash-Go_2.0.0_Quirks.md`).
pub const NOT_BUILT: &str = "Not available in this build yet";

/// The nine apps, in `availableDashboardApps()` order (`order` ascending).
pub const APPS: [App; 9] = [
    App {
        id: "chalkboard", order: 10, title: "Chalkboard", description: "Draw notes and quick sketches.",
        launch: "openChalkboard()", shell_title: "Chalkboard", tier: Tier::Full,
        // `chalkboard.js:42,55` creates the root in JS and appends it to body (no static markup):
        // the 18th body div, class-less until `.show`.
        root_id: "chalkboard", root_classes: &["show"], root_idx: 17,
        panel_tag: "section", panel_class: "cb-panel", head_tag: "div", head_class: "cb-head",
        close_tag: "button", close_classes: &["cb-btn", "cb-close"], close_id: "chalkboard-close",
        body_tag: "div", body_class: "cb-board", title_id: "chalkboard-title", status_id: Some("cbstatus"),
    },
    App {
        id: "radar", order: 20, title: "Weather Radar", description: "View local radar and recent motion.",
        launch: "openRadar()", shell_title: "Weather radar", tier: Tier::Map,
        // `index.html:167` `#radarfull` (div 9 of body), `#radarbar`/`#radartitle`/`#radarclose`.
        root_id: "radarfull", root_classes: &["show"], root_idx: 9,
        panel_tag: "div", panel_class: "radarstage", head_tag: "div", head_class: "", close_tag: "button",
        close_classes: &["cbtn"], close_id: "radarclose", body_tag: "div", body_class: "radarstage",
        title_id: "radartitle", status_id: Some("radarprovider"),
    },
    App {
        id: "todo", order: 30, title: "To Do", description: "Your device-local task list.",
        launch: "openListsApp(\"todo\")", shell_title: "To Do", tier: Tier::Card,
        // `index.html:194` `#listsapp` (div 12); `lists-core.js` `LISTS_SLOT_LABELS` re-titles it.
        root_id: "listsapp", root_classes: &["lists-app", "osk-host", "show"], root_idx: 12,
        panel_tag: "section", panel_class: "lists-panel", head_tag: "header", head_class: "lists-head",
        close_tag: "button", close_classes: &["lists-close"], close_id: "listsapp-close",
        body_tag: "main", body_class: "lists-body", title_id: "listsapp-title", status_id: Some("listsapp-status"),
    },
    App {
        id: "grocery", order: 40, title: "Grocery", description: "Your device-local shopping list.",
        launch: "openListsApp(\"grocery\")", shell_title: "Grocery", tier: Tier::Card,
        root_id: "listsapp", root_classes: &["lists-app", "osk-host", "show"], root_idx: 12,
        panel_tag: "section", panel_class: "lists-panel", head_tag: "header", head_class: "lists-head",
        close_tag: "button", close_classes: &["lists-close"], close_id: "listsapp-close",
        body_tag: "main", body_class: "lists-body", title_id: "listsapp-title", status_id: Some("listsapp-status"),
    },
    App {
        id: "family-board", order: 45, title: "Family Message Board", description: "Short household notes and reminders.",
        launch: "openFamilyBoard()", shell_title: "Family Message Board", tier: Tier::Card,
        // `index.html:215` `#familyboard` (div 14).
        root_id: "familyboard", root_classes: &["family-board", "osk-host", "show"], root_idx: 14,
        panel_tag: "section", panel_class: "fb-panel", head_tag: "header", head_class: "fb-head",
        close_tag: "button", close_classes: &["fb-close"], close_id: "familyboard-close",
        // `app/index.html:215` — the body is a `main`, unlike the other card-tier apps.
        body_tag: "main", body_class: "fb-body", title_id: "familyboard-title", status_id: Some("familyboard-status"),
    },
    App {
        id: "chore-wheel", order: 50, title: "Chore Wheel", description: "Fair, calendar-backed chore rotations.",
        launch: "openChoreWheel()", shell_title: "Chore Wheel", tier: Tier::Wide,
        // `index.html:204` `#chorewheel` (div 13).
        root_id: "chorewheel", root_classes: &["chore-wheel", "osk-host", "show"], root_idx: 13,
        panel_tag: "section", panel_class: "cw-panel", head_tag: "header", head_class: "cw-head",
        close_tag: "button", close_classes: &["cw-close"], close_id: "chorewheel-close",
        body_tag: "div", body_class: "cw-body", title_id: "chorewheel-title", status_id: Some("chorewheel-status"),
    },
    App {
        id: "maintenance", order: 60, title: "Maintenance", description: "Recurring home and vehicle upkeep.",
        launch: "openMaintenance()", shell_title: "Maintenance", tier: Tier::Card,
        // `index.html:226` `#maintenance` (div 15) — the capture witness unit.
        root_id: "maintenance", root_classes: &["maintenance-app", "osk-host", "show"], root_idx: 15,
        panel_tag: "section", panel_class: "mt-panel", head_tag: "header", head_class: "mt-head",
        close_tag: "button", close_classes: &["mt-close"], close_id: "maintenance-close",
        body_tag: "main", body_class: "mt-body", title_id: "maintenance-title", status_id: Some("maintenance-status"),
    },
    App {
        id: "routines", order: 70, title: "Routines", description: "Person-centered scheduled checklists.",
        launch: "openRoutines()", shell_title: "Routines", tier: Tier::Card,
        // `index.html:236` `#routines` (div 16).
        root_id: "routines", root_classes: &["routines-app", "osk-host", "show"], root_idx: 16,
        panel_tag: "section", panel_class: "rt-panel", head_tag: "header", head_class: "rt-head",
        close_tag: "button", close_classes: &["rt-close"], close_id: "routines-close",
        body_tag: "div", body_class: "rt-body", title_id: "routines-title", status_id: Some("routines-status"),
    },
    App {
        id: "dashboard-control", order: 80, title: "Dashboard Control",
        description: "Display, calendar, system, and household settings.",
        launch: "openDashboardControlFromLauncher()", shell_title: "Dashboard Control", tier: Tier::Console,
        // `index.html:72` `#ctrl` (div 6, class `osk-host`) > `div#ctrlpanel` > `div.ctrlhead`.
        root_id: "ctrl", root_classes: &["osk-host", "show"], root_idx: 6,
        panel_tag: "div", panel_class: "ctrlpanel", head_tag: "div", head_class: "ctrlhead",
        close_tag: "button", close_classes: &[], close_id: "ctrlclose",
        body_tag: "div", body_class: "ctrlbody", title_id: "ctrl-title", status_id: Some("ctrl-status"),
    },
];

/// The registry in `availableDashboardApps()` order.
pub fn all() -> &'static [App] { &APPS }

/// `availableDashboardApps().find(c => c.id === id)` (`app-launcher.js:374`).
pub fn by_id(id: &str) -> Option<&'static App> { APPS.iter().find(|a| a.id == id) }

/// The ids the 1.5.26 hide rule removes for this payload: an `apps` entry with
/// `available:false` (`scene_build::launcher::apps_from_payload`, mirroring `available()` at
/// `app-launcher.js:204`). Stock (no payload / no entry) hides NOTHING.
pub fn hidden(payload: &Value) -> Vec<&'static str> {
    let Some(list) = payload.get("apps").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter(|e| e.get("available").and_then(Value::as_bool) == Some(false))
        .filter_map(|e| e.get("id").and_then(Value::as_str))
        .filter_map(|id| by_id(id).map(|a| a.id))
        .collect()
}

/// The `AppOpen(id)` the tile tap dispatches (`launchDashboardApp`'s argument).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppOpen {
    pub id: String,
}

impl AppOpen {
    pub fn new(id: &str) -> AppOpen { AppOpen { id: id.to_string() } }
    /// The loop's emitted line for an id the registry does not carry — 1.5.26's
    /// `"That app could not be opened. Try again."` path (`:375`), which leaves the launcher open.
    pub fn line(&self) -> String { format!("AppOpen {} (emitted)", self.id) }
}

/// What an app's own BODY contributes: the items to paint inside the shell's body port and the
/// content height the port scrolls over (`scrollHeight`). Every item an app builds must carry an
/// owner key PREFIXED by the `body_key` the shell hands its builder, so the shared
/// `popscroll::ScrollBox` translates and clips it like any other scrolled content.
pub struct AppBody {
    pub items: Vec<Arc<Item>>,
    pub content_h: f64,
}

/// An app's body builder. The shell hands it `(body_key, body_rect)` — the owner path to prefix
/// and the port the content is clipped to — and takes back the items + content height. This is the
/// extension point later chunks use instead of the placeholder:
///
/// ```ignore
/// let mut body = |key: &str, r: [f64; 4], rp: &mut Replay| AppBody {
///     items: scene_build::maintenance_body(key, r, &data, rp), content_h: 640.0,
/// };
/// apps::open_shell_with(&mut slot, app, vp, profile, Some(&mut body), rp);
/// ```
pub type BodyBuilder<'a> = &'a mut dyn FnMut(&str, [f64; 4], &mut Replay) -> AppBody;

/// Build `app`'s shell for `vp` and open it in `slot` (replacing whatever it held: 1.5.26 closes the
/// launcher first, `:376`). `body` is the app's own body builder, or `None` for the beta
/// placeholder ([`NOT_BUILT`]) until that app's chunk lands.
/// The shell spec for `app` (the registry entry → the F8 shell's owner keys). `body` says whether
/// the app brings its own body: the placeholder notice is only the stand-in.
pub fn shell_spec(app: &App, has_body: bool) -> AppShellSpec<'_> {
    AppShellSpec {
        id: app.root_id,
        root_classes: app.root_classes,
        root_idx: app.root_idx,
        panel_tag: app.panel_tag,
        panel_class: app.panel_class,
        head_tag: app.head_tag,
        head_class: app.head_class,
        close_tag: app.close_tag,
        close_classes: app.close_classes,
        close_id: app.close_id,
        body_tag: app.body_tag,
        body_class: app.body_class,
        title_id: app.title_id,
        status_id: app.status_id,
        title: app.shell_title,
        status: None, // no status until the app itself paints one
        // An app that brings its own body paints no placeholder: the notice is only the stand-in.
        body_line: if has_body { None } else { Some(NOT_BUILT) },
        // Maintenance and Routines paint a tab strip in the panel's second grid row (48 px pill +
        // 12 px padding under it); every other app's tabs are body content.
        tabs_h: if matches!(app.id, "maintenance" | "routines") { 48.0 } else { 0.0 },
        tier: app.tier,
    }
}

pub fn open_shell_with(slot: &mut OverlaySlot, app: &App, vp: (f64, f64), profile: &str, theme: &str, body: Option<BodyBuilder<'_>>, rp: &mut Replay) -> bool {
    let spec = shell_spec(app, body.is_some());
    // F25-4: the shell's ground/frame/text come from the ACTIVE theme.
    let built = appshell::build_themed(&spec, vp, profile, theme, rp);
    if built.items.is_empty() {
        return false;
    }
    let mut items = built.items;
    let (mut content_h, key) = (built.content_h, built.body_key);
    if let Some(build_body) = body {
        // The app's own body: items hang off the shell's body key so the port's clip + scroll
        // apply to them exactly as they do to the placeholder line.
        let b = build_body(&key, built.body, rp);
        content_h = b.content_h;
        items.extend(b.items);
    }
    // The body port is the shared overlay scroller (`popscroll::ScrollBox`): the panel clamps, the
    // body scrolls — the same contract the day popup's `#popbody` has.
    let scroll = ScrollBox { body: [built.body[0] as f32, built.body[1] as f32, built.body[2] as f32, built.body[3] as f32], content_h: content_h as f32, base: 0.0, offset: 0.0, key };
    let o = Overlay::new(OverlayKind::App, items, built.panel)
        .with_dismiss(Some(built.close))
        .with_body_scroll(scroll);
    slot.open(o);
    true
}

/// The placeholder path: `open_shell_with` with no body builder.
pub fn open_shell(slot: &mut OverlaySlot, app: &App, vp: (f64, f64), profile: &str, theme: &str, rp: &mut Replay) -> bool {
    open_shell_with(slot, app, vp, profile, theme, None, rp)
}

/// The dispatch seam: `AppOpen(id)` → the app's shell in the slot. Returns "" when handled, else
/// the emitted line (the launcher stays open, exactly as 1.5.26 leaves it on an unknown id).
pub fn dispatch(open: &AppOpen, slot: &mut OverlaySlot, vp: (f64, f64), profile: &str, theme: &str, rp: &mut Replay) -> String {
    let Some(app) = by_id(&open.id) else { return open.line() };
    slot.close(); // `closeAppLauncher()` before `await app.launch()` (`app-launcher.js:376`)
    if open_shell(slot, app, vp, profile, theme, rp) {
        return String::new();
    }
    open.line()
}

/// The app id a tap at `(x, y)` lands on inside an OPEN LAUNCHER, read off the painted tiles
/// (`button.app-launcher-tile[i]`, `scene_build::launcher`). `None` when the point is on no tile —
/// the launcher's own close/scrim rules then apply unchanged.
pub fn tile_at(items: &[Arc<Item>], x: f64, y: f64) -> Option<&'static str> {
    const PREFIX: &str = ">button.app-launcher-tile[";
    for it in items {
        let Some(o) = it.owner.as_deref() else { continue };
        let Some(rest) = o.find(PREFIX).map(|i| &o[i + PREFIX.len()..]) else { continue };
        let Some(idx) = rest.strip_suffix(']').and_then(|s| s.parse::<usize>().ok()) else { continue };
        let Some((r, _, _, _)) = it.box_geom() else { continue };
        let (x0, y0, x1, y1) = (r[0] as f64, r[1] as f64, (r[0] + r[2]) as f64, (r[1] + r[3]) as f64);
        if x >= x0 && x < x1 && y >= y0 && y < y1 {
            return all().get(idx).map(|a| a.id);
        }
    }
    None
}
