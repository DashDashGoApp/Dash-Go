//! T5-dock — the LIVE dashboard Lists dock: tap seam, check-off write, app launch and the ticker's
//! marquee driver. 1.5.26 behaviour (`app/ui/js/lists-dock.js`, tag `v1.5.26`):
//!
//! * a tap on `.listsdock-ticker` or on the head's `View items`/`Collapse` action calls
//!   `dashboardListsDockSetExpanded` (`:223-229`) — the row grows IN PLACE to
//!   `--listsdock-expanded-h` and the whole app grid re-lays out (calendar column and sidebar each
//!   lose the extra row); the frame loop takes its full-rebuild path for exactly that reason;
//! * a tab calls `dashboardListsDockSetSlot(slot)` (`:230-238`): only an existing slot switches;
//! * a `.listsdock-check` calls `dashboardListsDockPatchTask` (`:239-263`): one
//!   `POST /api/todo/lists/<listId>/tasks/<taskId>` with `{status:"completed"|"notStarted"}` — the
//!   SAME request the To Do app's check button sends (`lists-actions.js:24`), then the summary is
//!   reloaded;
//! * a `.listsdock-task-title` or either toolbar action calls `dashboardListsDockOpenFullList`
//!   (`:217-222`) → `window.openListsApp(slot)` / `openListsAppWithAdd(slot)` — the native app at
//!   that slot (`app_route::Session::open_slot`);
//! * the ticker marquee: `.is-moving .listsdock-ticker-track{animation:listsdock-ticker-crawl
//!   var(--listsdock-ticker-seconds,42s) linear infinite}` (`lists-dock.css:52-56`), `-50%` of the
//!   two-copy track, duration `max(28,min(90,ceil(needed/26)))` s. The live loop samples
//!   [`crate::scene_build::listsdock_ticker::crawl_offset`] and repaints ONLY the ticker band.
//!
//! Owner keys, not coordinates, decide what a press means: the hit test reads the painted display
//! list (`Item::owner`), so a hit box can never drift from the picture — the rule
//! `app_route::close_box` and `overlay::card_at` already follow. The dock is an IN-FLOW grid row
//! (not an overlay), so it is resolved before `surfaces::tap_app` and before the dashboard action
//! table; a press outside it falls through untouched.
use std::sync::Arc;

use serde_json::Value;

use crate::data::todo_api::TaskCache;
use crate::data::todo_dock_ui::{active_slot, summary_slots};
use crate::data::DashboardData;
use crate::kiosk::app_route::Session;
pub use crate::kiosk::dock_lane::{adopt, adopt_raw, check_off, wait_adopt};
use crate::kiosk::overlay::OverlaySlot;
use crate::render::scene::{Item, Scene};
use crate::render::Replay;
use crate::scene_build::listsdock::{self, DockGeom};
use crate::scene_build::listsdock_ticker::{crawl_offset, is_moving};

/// Marquee repaint pace (30 fps). The CSS animation is compositor-driven; the native driver samples
/// the same linear position at this step and damages only the band.
pub const FRAME_MS: u64 = 33;
/// The owner prefix the animated band paints under (the static build paints the real head key;
/// the animated frame only needs a stable, disjoint seq space).
const BAND: &str = "t5-dock";

/// What a press on a dock owner key means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// A ticker press expands; the head action toggles.
    Expand(bool),
    /// A tab: the index into the summary's slots.
    Slot(usize),
    /// A check button: the index into the painted task rows.
    Check(usize),
    /// A task row or a toolbar action: open the To Do app (`add` = the `Add … Item` action).
    Open { add: bool },
    None,
}

/// The `[i]` index of the FIRST segment carrying `needle` (`article.listsdock-task[2]>…`).
fn seg_index(owner: &str, needle: &str) -> Option<usize> {
    let at = owner.find(needle)?;
    let rest = &owner[at..];
    let open = rest.find('[')?;
    let close = rest[open..].find(']')? + open;
    rest[open + 1..close].parse().ok()
}

/// Resolve one painted owner key to the press it stands for.
pub fn resolve(owner: &str, expanded: bool) -> Act {
    if !owner.contains("listsdock") {
        return Act::None;
    }
    if owner.contains("listsdock-ticker") {
        return Act::Expand(true);
    }
    if owner.contains("listsdock-head") && owner.contains("listsdock-action") {
        return Act::Expand(!expanded);
    }
    if owner.contains("listsdock-add") {
        return Act::Open { add: true };
    }
    // The expanded body's second toolbar button: `dashboardListsDockButton("Open full list",
    // "listsdock-action", () => dashboardListsDockOpenFullList(false))` (`lists-dock.js:346`). Without
    // this row it resolved to `None` — the button was dead on the device.
    if owner.contains("button.listsdock-action") {
        return Act::Open { add: false };
    }
    // `button.listsdock-tab[1]` — the needle carries the TAG so the `nav.listsdock-tabs[0]`
    // container cannot answer for its first button.
    if owner.contains("button.listsdock-tab") {
        return seg_index(owner, "button.listsdock-tab").map_or(Act::None, Act::Slot);
    }
    if let Some(i) = seg_index(owner, "article.listsdock-task")
        && (owner.contains("listsdock-check") || owner.contains("listsdock-task-title")) {
            return if owner.contains("listsdock-check") { Act::Check(i) } else { Act::Open { add: false } };
        }
    Act::None
}

/// The deepest painted dock box under `(x, y)` and what it means. A press on a row's padding hits
/// the article (no action) and is consumed by nothing — `resolve` returns `None` for it.
pub fn hit(items: &[Arc<Item>], x: f64, y: f64, expanded: bool) -> Act {
    let mut cands: Vec<(&str, Act)> = Vec::new();
    for it in items {
        let Some(o) = it.owner.as_deref() else { continue };
        if !o.contains("listsdock") {
            continue;
        }
        let [x0, y0, x1, y1] = it.bbox;
        if x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64 {
            let a = resolve(o, expanded);
            if a != Act::None {
                cands.push((o, a));
            }
        }
    }
    cands.sort_by_key(|(o, _)| std::cmp::Reverse(o.len()));
    cands.first().map(|(_, a)| *a).unwrap_or(Act::None)
}

/// The dock summary the painter sees (`data::todo_dock_ui::annotate`) plus its ticker text.
fn summary(d: &DashboardData) -> (Value, String) {
    let ann = d.dock_ui.apply(&d.todo_dock.raw);
    let text = crate::scene_build::listsdock_ticker::text(&ann);
    (ann, text)
}

/// The dock's current geometry at `vp` (annotated summary in hand).
pub fn geom(d: &DashboardData, vp: (f64, f64), rp: &mut Replay) -> DockGeom {
    let (ann, text) = summary(d);
    listsdock::geom(vp.0, vp.1, listsdock::row_h_at(&ann, vp.0, vp.1), &ann, &text, rp)
}

/// `dashboardListsDockSettingEnabled` + `dashboardListsDockHasOpenItems`: is the row painted at all?
pub fn visible(d: &DashboardData) -> bool {
    let on = d.settings.raw.get("todo").and_then(|t| t.get("dashboardDock")).and_then(Value::as_bool) == Some(true);
    on && listsdock::has_open_items(&d.todo_dock.raw)
}

/// Would a press at `(x, y)` land on the dock at all? The 1.5.26 dock is a plain in-flow row bound
/// on the RELEASE (`tap.js:110-172`), so the press only ARMS: the seam records the point and the
/// release decides. `true` = the press belongs to the dock (the seam then arms its press machine).
pub fn arm(d: &DashboardData, scene: &Scene, x: f64, y: f64) -> bool {
    visible(d) && hit(&scene.items, x, y, d.dock_ui.expanded) != Act::None
}

/// Apply one RESOLVED dock tap (`tap.js:125-172`: the release stayed inside `moveTol`/`holdMax`).
/// Returns true when the picture must be rebuilt (the caller takes the full path: an expanded row
/// re-lays the whole app grid and a check-off removes a row).
#[allow(clippy::too_many_arguments)]
pub fn release(
    d: &mut DashboardData,
    act: Act,
    x: f64,
    y: f64,
    port: Option<u16>,
    vp: (f64, f64),
    rp: &mut Replay,
    app: &mut Option<Session>,
    ov: &mut OverlaySlot,
    now: i64,
) -> bool {
    if !visible(d) {
        return false;
    }
    let profile = d.settings.profile.clone();
    let _ = x; // the release POINT is the tap; the dock resolves by the ARMED action (the press)
    let _ = y;
    match act {
        Act::None => false,
        Act::Expand(v) => {
            if d.dock_ui.expanded == v {
                return false;
            }
            d.dock_ui.set_expanded(v);
            true
        }
        Act::Slot(i) => {
            let slots = summary_slots(&d.todo_dock.raw);
            let Some(slot) = slots.get(i).and_then(|s| s.get("slot")).and_then(Value::as_str) else { return false };
            d.dock_ui.set_slot(&d.todo_dock.raw, slot)
        }
        Act::Check(i) => {
            let g = geom(d, vp, rp);
            let Some(body) = g.body else { return false };
            let Some(row) = body.rows.get(i) else { return false };
            let list = body.active.2.clone();
            let status = d.todo_dock.raw["slots"]
                .as_array()
                .and_then(|a| a.iter().find(|s| s.get("listId").and_then(Value::as_str) == Some(list.as_str())))
                .and_then(|s| s.get("items"))
                .and_then(Value::as_array)
                .and_then(|a| a.iter().find(|t| t.get("id").and_then(Value::as_str) == Some(row.id.as_str())))
                .and_then(|t| t.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("notStarted")
                .to_string();
            check_off(&mut d.todo_dock.raw, &list, &row.id, &status, port, &row.title)
        }
        Act::Open { add } => {
            let slot = active_slot(&d.todo_dock.raw, &d.dock_ui.slot).0;
            let slot = if slot.is_empty() { "todo".to_string() } else { slot };
            // `openListsApp(slot)` / `openListsAppWithAdd(slot)`: the app opens on that slot; the
            // `add` variant lands on the compose card (`lists-actions.js:315-330`).
            let Some(mut s) = Session::open_slot(&slot, port, vp, &profile, rp) else { return false };
            // F25-5: the dock-opened app paints the dashboard's active theme (body + keyboard).
            let theme = d.theme.clone();
            s.set_theme(&theme, rp);
            if add {
                s.lists.tap("add");
                s.rebuild(rp);
                s.host.focus_field(0, now, rp); // the compose card's field, as `Act::Focus(0)` does
                s.rebuild(rp);
            }
            ov.open(s.overlay());
            *app = Some(s);
            true
        }
    }
}


/// Fold a fresh `TaskCache` into the dock summary: statuses/titles by task id, then the counts
/// (`openCount` per slot, `totalOpenCount`) recomputed exactly as the server's summary would.
pub fn apply_cache(raw: &mut Value, list: &str, cache: &TaskCache) {
    let Some(slots) = raw.get_mut("slots").and_then(Value::as_array_mut) else { return };
    let mut total = 0i64;
    for slot in slots.iter_mut() {
        if slot.get("listId").and_then(Value::as_str) != Some(list) {
            if let Some(n) = slot.get("openCount").and_then(Value::as_i64) {
                total += n.max(0);
            }
            continue;
        }
        if let Some(items) = slot.get_mut("items").and_then(Value::as_array_mut) {
            for t in items.iter_mut() {
                let id = t.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                if let Some(fresh) = cache.tasks.iter().find(|c| c.id == id) {
                    t["status"] = Value::from(fresh.status.clone());
                    if !fresh.title.is_empty() {
                        t["title"] = Value::from(fresh.title.clone());
                    }
                }
            }
        }
        let open = slot
            .get("items")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter(|t| t.get("status").and_then(Value::as_str) != Some("completed")).count())
            .unwrap_or(0) as i64;
        slot["openCount"] = Value::from(open);
        total += open;
    }
    if let Some(o) = raw.as_object_mut() {
        o.insert("totalOpenCount".into(), Value::from(total));
        // An expanded dock whose last item closed collapses (`dashboardListsDockSetVisible`:
        // `if(!visible)DASH_LIST_DOCK.expanded=false`).
        if total <= 0 {
            o.insert("expanded".into(), Value::from(false));
        }
    }
}

/// The live marquee: re-arms on a summary/viewport change and hands back ONE band repaint per
/// `FRAME_MS` while the track overflows.
#[derive(Default)]
pub struct Dock {
    sig: String,
    band: Option<Band>,
    last: u64,
    armed_at: u64,
}

struct Band {
    rect: [f64; 4],
    copy_w: f64,
    seconds: f64,
}

impl Dock {
    /// The next frame the marquee wants (None while resting).
    pub fn next_wake(&self) -> Option<u64> {
        self.band.as_ref().map(|_| self.last + FRAME_MS)
    }

    /// True while the painted band is animating.
    pub fn moving(&self) -> bool { self.band.is_some() }

    /// Sample the marquee at `now`; `Some((scene, damage))` = repaint this band only.
    pub fn frame(&mut self, d: &DashboardData, vp: (f64, f64), now: u64, rp: &mut Replay) -> Option<(Scene, [i32; 4])> {
        if !visible(d) {
            self.band = None;
            self.sig.clear();
            return None;
        }
        let (ann, text) = summary(d);
        let sig = format!("{}/{}/{}/{}", vp.0, vp.1, d.dock_ui.expanded, serde_json::to_string(&ann).unwrap_or_default());
        if sig != self.sig {
            self.sig = sig;
            let g = listsdock::geom(vp.0, vp.1, listsdock::row_h_at(&ann, vp.0, vp.1), &ann, &text, rp);
            let needed = g.copy0[2].ceil() + 48.0;
            let client = g.ticker[2] - 2.0;
            self.band = is_moving(g.copy0[2], client).then(|| Band {
                rect: g.ticker,
                copy_w: g.copy0[2],
                // `--listsdock-ticker-seconds`: max(28, min(90, ceil(needed/26))) (`lists-dock.js:301`)
                seconds: (needed / 26.0).ceil().clamp(28.0, 90.0),
            });
            self.armed_at = now;
            // Arm one step in the past so the arming call paints immediately (the loop already
            // spent this wake on the rebuild that moved the summary).
            self.last = now.saturating_sub(FRAME_MS);
        }
        let b = self.band.as_ref()?;
        if now < self.last + FRAME_MS {
            return None;
        }
        self.last = now;
        let t = (now.saturating_sub(self.armed_at)) as f64 / 1000.0;
        let dx = crawl_offset(2.0 * b.copy_w, b.seconds, t);
        let g = listsdock::geom(vp.0, vp.1, listsdock::row_h_at(&ann, vp.0, vp.1), &ann, &text, rp);
        let mut build = crate::scene_build::Builder::new(vp.0, vp.1);
        // F25-5: a marquee frame repaints the SAME themed band (`DashboardData::theme`).
        let ink = crate::visual::theme_ink::Ink::of(&d.theme).dock();
        listsdock::build_band(&mut build, BAND, &g, dx, &text, &ink, rp);
        let scene = build.finish(&ink.bg);
        let [x, y, w, h] = b.rect;
        let dmg = [x.floor() as i32, y.floor() as i32, (x + w).ceil() as i32, (y + h).ceil() as i32];
        Some((scene, dmg))
    }
}
