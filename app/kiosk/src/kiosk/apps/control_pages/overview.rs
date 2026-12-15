//! Control page: OVERVIEW — the Device-status / More / Health-check / Quick-actions cards and the
//! page's action buttons. Moved verbatim out of `apps/control.rs` (hotspot split); the painter lives
//! in `scene_build/control_overview.rs` and is entered through this module's `paint`.
//!
//! Every arm answers the tag its painted control emitted; `None` hands the press to the next page
//! in the table (`control_pages::PAGES`), so a page never sees another page's tags.

use super::super::control::{Act, Control};
use crate::data::control_api;
use crate::kiosk::apps::control_tabs::Tab;
use crate::render::scene::Item;
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::Rect;

/// One press on the Overview page. `None` = not this page's tag.
pub(crate) fn tap(c: &mut Control, tag: &str, _now_ms: i64) -> Option<Act> {
    let act = match tag {
            // `details` disclosures. `#ctrlpage-overview` IS `data-accordion` (`index.html:92`) and
            // the accordion only closes its `details.ctrlsec[data-lazy]` siblings
            // (`control-navigation.js:274-276`), so Device status (`data-lazy="status"`) and Health
            // check (`data-lazy="health"`) are mutually exclusive while Quick actions (no
            // `data-lazy`, `index.html:95`) is independent.
            "sec:status" => {
                c.status_open = !c.status_open;
                if c.status_open {
                    c.health_open = false;
                }
                Act::Rebuild
            }
            "sec:more" => {
                c.more_open = !c.more_open;
                Act::Rebuild
            }
            "sec:health" => {
                c.health_open = !c.health_open;
                if c.health_open {
                    c.status_open = false;
                }
                if c.health_open {
                    c.load_doctor();
                }
                Act::Rebuild
            }
            "sec:qa" => {
                c.qa_open = !c.qa_open;
                Act::Rebuild
            }
            "act:sync" => c.run("Pulling calendars from the web\u{2026} (can take up to a minute)", control_api::sync_calendars),
            "act:restart" => c.run("Restarting browser\u{2026}", control_api::restart_browser),
            // `Refresh data` re-runs the dashboard's own GETs (`discoverCalendars/loadWeather/loadAlerts`,
            // `control-system-actions.js:113-116`); the console re-reads its own status card.
            "act:refresh" => {
                c.load_overview();
                c.msg = "Everything refreshed.".into();
                Act::Rebuild
            }
            // `caction("Calendar visibility", …, ()=>ctrlOpenCalendarVisibilityShortcut())`
            // (`control-system-actions.js:104-107`): the shortcut raises the `#pop.calendarconfirm`
            // popup ITSELF (`control-calendars.js:307-312`) — it does not switch pages, and the
            // popup paints over whatever page is showing. FX16: this used to only switch to the
            // Calendars tab, which left the household on a page with no steps to take.
            "act:visibility" => super::calvis_acts::open(c),
            // `POST /api/display/off {}` then `closeCtrl()` (`control-system-actions.js:123-125`).
            // FX57: the POST is submitted BEFORE the close — the close bumps the lane, which drops
            // only the answer; the request is already on the worker and still reaches the server.
            "act:screenoff" => {
                c.screen_off();
                c.close();
                Act::Close
            }
            // `runFullHealthCheck(false,"full",false,false)` (`control-status-health.js:118`): the
            // intro line is painted FIRST (`:116`), the POST and the summary re-read follow on the
            // request lane (FX50/FX57 — FX61 found this arm still on the frame-thread blocking call,
            // which froze the console for the length of the check and skipped 1.5.26's intro line).
            "act:doctor" => {
                c.run_doctor(false, false);
                Act::Rebuild
            }
            // `caction("Open Diagnostics", …, ()=>ctrlOpenSection("system","diagnostics"))`
            // (`control-status-health.js:157`): `ctrlOpenSection` is `switchCtrlPage(page,
            // {openLazy})` (`control-navigation.js:231-239`), so the press must land on the System
            // page WITH the Diagnostics card (`details.ctrlsec[4]`) expanded and loaded — FX16: it
            // used to stop after the tab switch, leaving the household on a collapsed page.
            "act:diagnostics" => {
                c.tab = Tab::System;
                if c.system_open != Some(4) {
                    c.system_open = Some(4);
                    // The card's first open runs its own read (`renderCtrlDiagnostics` reads the
                    // saved doctor summary); `system::reload` no-ops when the model is already held.
                    super::system::load(c, 4);
                }
                Act::Rebuild
            }
        _ => return None,
    };
    Some(act)
}

/// The page body (`#ctrlpage-overview`), painted by `scene_build/control_overview.rs`.
pub(crate) fn paint(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    crate::scene_build::control_overview::overview(p, spec, page, cursor, root)
}

/// Unused-import guard for the builder type the shared card helpers take.
#[allow(dead_code)]
fn _unused(_i: &Item) {}
