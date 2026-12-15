//! R7-alertbar trigger — the `#alertbar`/`#alerttab` TAP seam. The popup itself is
//! [`crate::kiosk::alertpop`]; this module owns the two surfaces that reach it and the small state
//! the device keeps between paints (`ALERTS`, `ALERT_IDX`, `SETTINGS.alertsDocked*`).
//!
//! ## What the JS does with a press (`settings-alerts.js:102-127`)
//! * BAR mode: `.abtxt`'s `click` listener calls `showAlertPopup(a)` (`:118`) — the popup for the
//!   alert the bar is currently showing (`ALERTS[ALERT_IDX%len]`). `.abdock` ("HIDE") stops
//!   propagation and sets `SETTINGS.alertsDocked=true; alertsDockedRank=max(rank)` (`:119-125`),
//!   i.e. the bar folds into the tab and stays folded until a HIGHER-severity alert arrives.
//!   The bar's own `onclick` is `null` (`:126`), so a press on the bar's background does nothing.
//! * DOCKED mode: the tab's `click` calls `SETTINGS.alertsDocked=false` + `renderAlerts()` (`:106`)
//!   — it UN-docks (it does not open the popup). That is the only way back to the bar.
//! * Neither surface has a specified double/triple gesture; both are plain single taps.
//!
//! ## Why there is no `Action`
//! `actions::resolve` maps an owner key + gesture to an [`Action`](super::actions::Action) row, and
//! `surfaces::dispatch` executes it. Neither the ACTION table nor the dispatch seam knows these two
//! owner keys, and the table is keyed on the DASHBOARD's own elements — a new row means a new
//! `Action` variant (actions.rs) plus a frame.rs call site, which this chunk is not allowed to
//! edit. So the seam is a self-contained holder the loop can call, and the parent gets the three
//! wiring lines (see the module's final section in the chunk report):
//!
//! ```text
//! // 1. next to `let mut ov = overlay::OverlaySlot::new();` (frame.rs:136):
//! let mut alerts = alertbar::AlertBar::default();   // empty => Hidden => the scene is untouched
//! // 2. after BOTH `scene::build(...)` sites (frame.rs:92 and :313), before `compose`/paint:
//! alertbar::mount_in(&mut alerts, &mut b.scene, src.styles(), host.epoch_ms(), &zone, &mut r);
//! // 3. in the press branch, BEFORE `surfaces::tap` (frame.rs:177):
//! if press && point(ev).is_some_and(|(x, y)| alerts.tap(&mut ov, x, y, now, &zone, src.styles(), &b.scene, &mut r)) { recompose = true; continue; }
//! ```
//!
//! [`AlertBar::mounted`] returns `None` while the mode is Hidden or no alert list is loaded, so the
//! default (no alerts) scene stays byte-identical — the identity gate in
//! `tests/alertbar_capture.rs` proves it.
use crate::data::alerts::{sev_rank, Alert};
use serde_json::Value;
use std::sync::Arc;

use crate::render::{Item, Replay, Scene};
use crate::scene_build::alertbar::{build_alert_banner, display_mode, AlertBanner, AlertDisplay, Mode};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::alertbar_demo::{span, union};
use super::alertpop;
use super::overlay::OverlaySlot;

/// `setInterval(..., 8000)` (`settings-alerts.js:80-94`): the multi-alert rotation period.
pub const ROTATE_MS: u64 = 8_000;

/// What one [`AlertBar::pulse`] changed, i.e. how the frame loop must repaint.
pub enum Pulse {
    /// Nothing moved: the loop paints nothing.
    Idle,
    /// The banner text swapped in place: repaint ONLY this canvas rect (the bar/tab box,
    /// `[x0, y0, x1, y1]` in canvas px — the shape `regions::rect_damage` takes).
    Damage([f32; 4]),
    /// The list emptied or changed shape: the loop takes the full rebuild + repaint path.
    Full,
}

pub use super::alertbar_preview::PREVIEW_EVENT; // the test alert's own `event` string (`:131`)

/// The banner/tab state the device keeps: the active alert list (sorted, `activeAlerts`), the
/// rotation index and the docked settings. `Default` is the no-alerts device.
#[derive(Default)]
pub struct AlertBar {
    pub alerts: Vec<Alert>,
    pub display: AlertDisplay,
    /// `ALERT_IDX` — which alert the bar is showing.
    pub idx: usize,
    /// The last build's rects (the hit boxes). Cleared by [`AlertBar::mounted`]'s Hidden path.
    last: Option<AlertBanner>,
    /// How many items this bar appended to the scene tail it last mounted into — a re-mount
    /// (`pulse`) strips exactly those before appending the rotated banner.
    mounted_n: usize,
    /// `ALERT_ROTATE_TIMER`'s next tick (monotonic loop ms); `None` = disarmed — `armAlertRotation(false)` (`:82-86`).
    next_rot: Option<u64>,
    /// `SETTINGS.alertsDocked*` were seeded from the first accepted settings payload (boot).
    pub seeded: bool,
    /// F7: `demoMode` (html.demo-mode moves the bar/tab to top 44/36, `weather-alerts.css:43-44`).
    pub demo: bool,
    /// `previewAlertBanner()`'s 15 s removal timer (`settings-alerts.js:139`), epoch ms.
    pub(crate) preview_until: Option<i64>,
}

impl AlertBar {
    /// A bar over a live list: `ALERTS = activeAlerts(...)`, `ALERT_IDX = 0` (`settings-alerts.js:49-50`).
    pub fn with_alerts(alerts: Vec<Alert>) -> AlertBar {
        AlertBar { alerts, idx: 0, ..AlertBar::default() }
    }


    /// The ONE data inlet: the parent sets the active list (`activeAlerts`) and `ALERT_IDX`
    /// re-seeds exactly as the JS's first `renderAlerts()` does (`settings-alerts.js:49-50`). The
    /// live loop seeds it at startup ([`super::frame::run_with_alerts`]) and the refresh path
    /// feeds every accepted `/api/weather` payload through [`AlertBar::set_active`] (D45).
    pub fn set(&mut self, alerts: Vec<Alert>) {
        self.alerts = alerts;
        self.idx = 0;
    }

    /// The FEED: `loadAlerts`'s `ALERTS=activeAlerts(...); ALERT_IDX=0` (`:49-50`) without a
    /// repaint when the list is the one already loaded (`bar._key` unchanged, `:112`). True = the
    /// list moved, so the caller must rebuild + repaint once.
    pub fn set_active(&mut self, alerts: Vec<Alert>, now: u64) -> bool {
        let same = self.alerts.len() == alerts.len()
            && self.alerts.iter().zip(alerts.iter()).all(|(a, b)| {
                a.event == b.event && a.severity == b.severity && a.ends_ms == b.ends_ms
            });
        if same {
            return false;
        }
        self.alerts = alerts;
        self.idx = 0;
        self.arm(now);
        true
    }

    /// Arm `ALERT_ROTATE_TIMER` at `now` + 8 s when there is more than one alert to rotate
    /// (`armAlertRotation(active)`, `:80-86`), disarm it otherwise. Called the moment the list
    /// lands: the loop's deadline must already carry the tick, or the first rotation would wait
    /// for whatever other timer wakes the frame.
    pub fn arm(&mut self, now: u64) {
        self.next_rot = (self.alerts.len() > 1).then(|| now + ROTATE_MS);
    }

    /// The boot seed: `SETTINGS` carries `alertsDocked`/`alertsDockedRank`/`alertsMutedUntil`
    /// (`settings-runtime.js:226-227` lists them among the ALERTS-impact keys) and 1.5.26 reads
    /// them back through `alertDisplayMode` on the first paint (`:72-78`). Applied ONCE, on the
    /// first accepted payload: a later data refresh must not undo a user's HIDE.
    pub fn seed_dock(&mut self, settings_raw: &Value) {
        // `{}` is not a settings payload (`Settings::default()`): wait for one that carries keys.
        if self.seeded || !settings_raw.as_object().is_some_and(|m| !m.is_empty()) {
            return;
        }
        self.display = dock_seed(settings_raw);
        self.seeded = true;
    }

    /// True while banner/tab items of THIS bar sit in the scene the loop paints. The refresh
    /// gate uses it: the sectionwise splice would drop them, so the loop must take the full path.
    pub fn painted(&self) -> bool {
        self.mounted_n > 0
    }

    /// Drop an expired alert WITHOUT a refetch: the end instant is `ends`/`expires` (`:17`) and
    /// is re-evaluated every tick, so a warning that ends at 18:00 leaves the bar at 18:00:00.
    /// True = the list changed.
    pub fn prune(&mut self, now_ms: i64) -> bool {
        let n0 = self.alerts.len();
        self.alerts.retain(|a| a.ends_ms.is_none_or(|e| e > now_ms));
        if self.alerts.len() == n0 {
            return false;
        }
        if self.alerts.is_empty() || self.idx >= self.alerts.len() {
            self.idx = 0;
        }
        true
    }

    /// The loop's next wake for the rotation timer (`None` = disarmed). `frame.rs` folds it into
    /// its deadline so the bar advances at 8 s even when every other timer is idle.
    pub fn next_wake(&self, now: u64, epoch_ms: i64) -> Option<u64> {
        let p = self.preview_until.map(|t| now + t.saturating_sub(epoch_ms).max(0) as u64);
        match (self.next_rot, p) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// One frame of bar housekeeping: expiry + the 8 s rotation (`armAlertRotation`, `:80-94`).
    /// The rotation is armed ONLY while the BAR mode paints more than one alert (the JS arms it
    /// with `mode==="bar" && ALERTS.length>1` and disarms it otherwise); a tick advances
    /// `ALERT_IDX=(ALERT_IDX+1)%ALERTS.length` and re-renders, i.e. the text box only.
    /// `now` is the loop's monotonic ms (the interval), `epoch_ms` the wall clock (expiry).
    pub fn pulse(&mut self, now: u64, epoch_ms: i64, z: &Zone, table: Option<&StyleTable>, scene: &mut Scene, rp: &mut Replay) -> Pulse {
        let expired = self.prune(epoch_ms);
        let armed = matches!(self.mode(epoch_ms), Mode::Bar) && self.alerts.len() > 1;
        let was_armed = self.next_rot.is_some();
        self.next_rot = match (armed, was_armed) {
            (false, _) => None,
            (true, true) => self.next_rot,          // keep the interval, a late frame does not push it
            (true, false) => Some(now + ROTATE_MS), // arming on the first frame that can paint it
        };
        let mut advanced = false;
        if armed && self.next_rot.is_some_and(|d| now >= d) {
            self.idx = (self.idx + 1) % self.alerts.len();
            self.next_rot = Some(now + ROTATE_MS);
            advanced = true;
        }
        if !expired && !advanced {
            return Pulse::Idle;
        }
        if self.alerts.is_empty() {
            return Pulse::Full; // unmount: the caller rebuilds without a banner
        }
        let Some(table) = table else { return Pulse::Idle };
        let old = self.surface_rect();
        self.remount(scene, epoch_ms, z, table, rp); // the text swap, in place
        match (old, self.surface_rect()) {
            (Some(a), Some(b)) => Pulse::Damage(union(span(a), span(b)).map(|v| v as f32)),
            (None, Some(b)) => Pulse::Damage(span(b).map(|v| v as f32)),
            _ => Pulse::Full,
        }
    }

    /// The visible surface's box (the bar in Bar mode, the tab in Docked mode).
    fn surface_rect(&self) -> Option<[f64; 4]> {
        self.last.as_ref().and_then(|b| b.bar.or(b.tab))
    }

    /// Strip this bar's items off the scene tail, then append the current banner — the in-place
    /// path the 8 s rotation uses (`renderAlerts` rewrites only `#alertbar`'s children, `:130-142`).
    fn remount(&mut self, scene: &mut Scene, now_ms: i64, z: &Zone, table: &StyleTable, rp: &mut Replay) {
        self.unmount(scene);
        let b = self.build(scene, now_ms, z, table, rp);
        if !b.is_empty() {
            self.mounted_n = b.items.len();
            scene.items.extend(b.items);
        }
    }

    /// Remove this bar's items from a scene it is currently mounted in.
    pub fn unmount(&mut self, scene: &mut Scene) {
        if self.mounted_n > 0 {
            let n = scene.items.len().saturating_sub(self.mounted_n);
            scene.items.truncate(n);
            self.mounted_n = 0;
        }
    }

    /// True while the banner or the corner tab PAINTS (alert list loaded, mode not Hidden). The loop
    /// uses it to keep the default scene untouched and to route the full repaint path while a bar
    /// is up (the spliced refresh would drop the mounted banner).
    pub fn live(&self, now_ms: i64) -> bool {
        !self.alerts.is_empty() && !matches!(self.mode(now_ms), Mode::Hidden)
    }

    /// `alertDisplayMode(ALERTS, SETTINGS)` (`:72-78`). No preview alerts exist natively, so
    /// `hasPreview` is always false (the port still models it — `scene_build::alertbar::display_mode`).
    pub fn mode(&self, now_ms: i64) -> Mode {
        display_mode(&self.alerts, &self.display, false, now_ms)
    }

    /// Build this frame's banner/tab over `base`'s viewport and body root.
    pub fn build(&mut self, base: &Scene, now_ms: i64, z: &Zone, table: &StyleTable, rp: &mut Replay) -> AlertBanner {
        self.expire_preview(now_ms); // the preview's own 15 s timer (`settings-alerts.js:139`)
        let (vw, _vh, body) = crate::scene_build::popup_alert::frame_of(base, table);
        let mode = self.mode(now_ms);
        let b = build_alert_banner(&self.alerts, self.idx, mode, &profile_of(base), vw, &body, now_ms, z, rp, self.demo);
        self.last = Some(AlertBanner { mode, items: Vec::new(), bar: b.bar, dock: b.dock, tab: b.tab, text: b.text });
        b
    }

    /// The dashboard with the banner mounted, or `None` when nothing paints (Hidden / no alerts) —
    /// the caller then keeps its own scene untouched, which is what keeps the default byte-identical.
    pub fn mounted(&mut self, base: &Scene, now_ms: i64, z: &Zone, table: &StyleTable, rp: &mut Replay) -> Option<Scene> {
        let b = self.build(base, now_ms, z, table, rp);
        if b.is_empty() {
            self.mounted_n = 0;
            return None;
        }
        let n = b.items.len();
        let s = base.with_items(merged(base, b.items));
        self.mounted_n = n;
        Some(s)
    }

    /// The banner's text box (`.abtxt`) — the popup trigger, or the tab's own label box.
    pub fn text_box(&self) -> Option<[f64; 4]> { self.last.as_ref().and_then(|b| b.text) }
    /// The HIDE button's box in BAR mode.
    pub fn dock_box(&self) -> Option<[f64; 4]> { self.last.as_ref().and_then(|b| b.dock) }
    /// The corner tab's box in DOCKED mode.
    pub fn tab_box(&self) -> Option<[f64; 4]> { self.last.as_ref().and_then(|b| b.tab) }

    /// The frame loop's press seam. True = the press was one of ours and the loop must
    /// RECOMPOSE (a popup opened, or the docked flag flipped so the banner/tab changed shape).
    #[allow(clippy::too_many_arguments)]
    pub fn tap(&mut self, slot: &mut OverlaySlot, x: f64, y: f64, now_ms: i64, z: &Zone, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
        let Some(last) = self.last.as_ref() else { return false };
        let inside = |r: &Option<[f64; 4]>| r.is_some_and(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]);
        match last.mode {
            Mode::Bar => {
                if inside(&last.dock) {
                    // HIDE: `alertsDocked=true; alertsDockedRank=Math.max(...rank)` (`:119-125`).
                    self.display.docked = true;
                    self.display.docked_rank = self.alerts.iter().map(|a| sev_rank(&a.severity)).max().unwrap_or(0);
                    return true;
                }
                if inside(&last.text) && !self.alerts.is_empty() {
                    let a = self.alerts[self.idx % self.alerts.len()].clone();
                    return alertpop::open(slot, &a, now_ms, z, table, base, rp);
                }
            }
            Mode::Docked => {
                if inside(&last.tab) {
                    // The tab UN-docks (`:106`): back to the full banner, no popup.
                    self.display.docked = false;
                    return true;
                }
            }
            Mode::Hidden => {}
        }
        false
    }
}

/// One-call mount for the frame loop's rebuild sites: replaces `*scene` with the dashboard plus the
/// banner, and does nothing at all (leaving the scene untouched) when there is nothing to paint or no
/// style table. This is the whole wiring the loop needs beyond the hit-test call:
/// `alertbar::mount_in(&mut alerts, &mut b.scene, src.styles(), now, &zone, &mut r);`
pub fn mount_in(bar: &mut AlertBar, scene: &mut Scene, table: Option<&StyleTable>, now_ms: i64, z: &Zone, rp: &mut Replay) {
    bar.mounted_n = 0; // the caller hands a freshly BUILT scene; nothing of ours is in it
    let Some(table) = table else { return };
    if let Some(s) = bar.mounted(scene, now_ms, z, table, rp) {
        *scene = s;
    }
}

/// The painted list with the banner items appended on TOP — the bar/tab are `z-index:15` body
/// children painted after `#app` (`weather-alerts.css:5,27`), and `Scene::with_items` replaces the
/// list, so the dashboard's own items are carried over explicitly.
fn merged(base: &Scene, extra: Vec<Arc<Item>>) -> Vec<Arc<Item>> {
    let mut items = base.items.clone();
    items.extend(extra);
    items
}

/// The layout profile the build was made for, recovered from the body owner prefix the capture and
/// the builder both carry (`html.profile-lite[0]>body[0]`). A scene without it is the base tier.
fn profile_of(base: &Scene) -> String {
    for it in &base.items {
        if let Some(o) = it.owner.as_deref()
            && o.ends_with(">body[0]")
                && let Some(i) = o.find(".profile-") {
                    let rest = &o[i + 9..];
                    let end = rest.find(['[', '>', '.']).unwrap_or(rest.len());
                    return rest[..end].to_string();
                }
    }
    "base".to_string()
}

/// The boot seed of `SETTINGS`'s agent state: `alertsDocked` is tested for TRUTHINESS, the rank
/// goes through `||0` and is compared against `sevRank` (0..=4), the mute instant is epoch ms
/// (`:72-78`). Missing keys are the shipped defaults: not docked, rank 0, not muted.
pub fn dock_seed(settings_raw: &Value) -> AlertDisplay {
    let rank = settings_raw.get("alertsDockedRank").and_then(Value::as_f64).unwrap_or(0.0);
    AlertDisplay {
        docked: settings_raw.get("alertsDocked").is_some_and(truthy),
        docked_rank: rank.clamp(0.0, 4.0) as u8,
        muted_until_ms: settings_raw.get("alertsMutedUntil").and_then(Value::as_f64).unwrap_or(0.0) as i64,
    }
}

/// The JS `if(settings.alertsDocked)` test: `false`/`0`/`""`/`null` are falsy, everything else
/// (objects, non-empty strings, `true`) is truthy.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// Re-paint the banner/tab items over `rects` after a scroll-layer blit (`paint_damage` blits a
/// whole region rect, which can cover the bar's rows). Exactly the rule of
/// [`super::overlay::repaint_over`], for the bar instead of the open surface: only the banner
/// items are painted, only inside the damage, and with the same windowed repaint the frame uses.
pub fn repaint_over(r: &mut Replay, sc: &Scene, rects: &[[i32; 4]]) {
    let ix = super::scene_index::indices(sc, super::scene_index::BANNER); // FX100: memoised, no walk
    let keep: Vec<Arc<Item>> = ix.into_iter().map(|i| sc.items[i].clone()).collect();
    if keep.is_empty() || rects.is_empty() {
        return;
    }
    // Only the banner's OWN box goes back — never the whole damage rect: `repaint` lays the
    // scene background first, which outside the bar would erase the dashboard it sits on.
    let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for it in &keep {
        let b = it.bbox;
        u = [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])];
    }
    let clips: Vec<[i32; 4]> = rects.iter().filter_map(|d| {
        let c = [u[0].floor().max(d[0] as f32) as i32, u[1].floor().max(d[1] as f32) as i32,
                 u[2].ceil().min(d[2] as f32) as i32, u[3].ceil().min(d[3] as f32) as i32];
        (c[2] > c[0] && c[3] > c[1]).then_some(c)
    }).collect();
    if !clips.is_empty() {
        r.repaint(&sc.with_items(keep), &clips);
    }
}

/// `#alertbar`/`#alerttab` owner keys (`scene_build::alertbar::{BAR_IX,TAB_IX}`).
pub(crate) fn is_banner(it: &Item) -> bool {
    it.owner.as_deref().is_some_and(|o| o.contains("#alertbar[") || o.contains("#alerttab["))
}
