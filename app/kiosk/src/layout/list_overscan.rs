//! T3(C6a): agenda / 14-day-weather LIST OVERSCAN — 1:1 port of
//! `app/ui/js/calendar-list-overscan.js:6-113`. Which list items stay live (dataset
//! `listCullNear`) for a scroll position, viewport and direction. Item metrics are an input seam:
//! the module captures them from `getBoundingClientRect()` deltas against the root rect plus
//! scrollTop (js:99-103) — the same rect math is replayed here from the recorded seam, op for op,
//! including the float summation order. The per-root STATE (a WeakMap value, js:11) is this struct;
//! the recorder drives one root.
//!
//! Deliberate deltas from the week cull (both gated by fixture): a zero-delta scroll event here
//! STILL clears the warm window and re-arms the frame (no `!moved && !raf` early return), the
//! at-rest window stays direction-agnostic (before/after both BEHIND_ROWS), and enable with zero
//! items creates NO state at all (js:98).
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const IDLE_ROWS: f64 = 1.0; // DASHBOARD_LIST_OVERSCAN_IDLE_ROWS (js:6; unused by the JS too — the target() below starts from BEHIND)
pub const BEHIND_ROWS: f64 = 1.0; // js:7
pub const AHEAD_ROWS: f64 = 2.0; // js:8
pub const SCROLL_EPSILON: f64 = 1.0; // js:10

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metric {
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum TimerKind {
    Idle, // idleTimer -> settle (js:75)
    Warm, // warmTimer -> releaseWarm (js:70)
}

/// JS `Number(x) || alt` falsy semantics (0 and NaN take the alternative).
fn num_or0(v: f64) -> f64 {
    if v == 0.0 || v.is_nan() {
        0.0
    } else {
        v
    }
}

/// Mirror of one DASHBOARD_LIST_OVERSCAN_STATE entry (js:103) plus the root DOM seam.
#[derive(Default)]
pub struct ListOverscan {
    // ---- state (all fields default while no state exists for the root) ----
    enabled: bool, // WeakMap has()
    items_len: usize,
    metrics: Vec<Metric>,
    viewport_height: f64,
    last_scroll_top: f64,
    direction: i64,
    active: BTreeSet<usize>,
    live: BTreeSet<usize>, // item.dataset.listCullNear == "1"
    warm: BTreeSet<usize>,
    raf: bool,
    idle_timer: u64,
    warm_timer: u64,
    timers: Vec<(u64, TimerKind)>,
    tid: u64,
    // ---- DOM seam ----
    dom_scroll_top: f64,
    dom_client_height: f64,
    dom_items: Vec<[f64; 2]>, // recorded item rect [top, height] (viewport-relative)
    root_rect_top: f64, // root.getBoundingClientRect().top
}

impl ListOverscan {
    /// dashboardListOverscanVisibleRange (js:30-39). NB: viewportHeight is NOT re-clamped here.
    fn visible_range(&self) -> (i64, i64) {
        let count = self.metrics.len() as i64;
        if count == 0 {
            return (0, -1);
        }
        let top = 0.0f64.max(num_or0(self.dom_scroll_top));
        let bottom = top + self.viewport_height;
        let mut first: i64 = 0;
        while first < count && self.metrics[first as usize].bottom <= top {
            first += 1;
        }
        let mut last = count - 1;
        while last >= first && self.metrics[last as usize].top >= bottom {
            last -= 1;
        }
        if first >= count {
            first = count - 1;
        }
        if last < first {
            last = first;
        }
        (first, last)
    }

    /// dashboardListOverscanTarget (js:40-49): at rest both sides are BEHIND_ROWS; only the
    /// travel direction grows the AHEAD side (unlike the week cull's symmetric idle window).
    fn target(&self, include_warm: bool) -> BTreeSet<usize> {
        let (first, last) = self.visible_range();
        let (mut before, mut after) = (BEHIND_ROWS, BEHIND_ROWS);
        if self.direction > 0 {
            after = AHEAD_ROWS;
        } else if self.direction < 0 {
            before = AHEAD_ROWS;
        }
        let lo = 0.0f64.max(first as f64 - before);
        let hi = (self.items_len as f64 - 1.0).min(last as f64 + after);
        let mut target = BTreeSet::new();
        let mut i = lo;
        while i <= hi {
            target.insert(i as usize);
            i += 1.0;
        }
        if include_warm {
            target.extend(self.warm.iter());
        }
        target
    }

    /// dashboardListOverscanApply (js:50-60): write only on membership change.
    pub fn apply(&mut self, include_warm: bool) {
        if self.items_len == 0 {
            return;
        }
        let target = self.target(include_warm);
        let stale: Vec<usize> = self.active.iter().copied().filter(|i| !target.contains(i)).collect();
        let add: Vec<usize> = target.iter().copied().filter(|i| !self.active.contains(i)).collect();
        for i in stale {
            self.live.remove(&i);
        }
        for i in add {
            self.live.insert(i);
        }
        self.active = target;
    }

    fn arm(&mut self, kind: TimerKind) -> u64 {
        self.tid += 1;
        self.timers.push((self.tid, kind));
        self.tid
    }
    /// clearTimeout for a live id; returns 0 so the slot assignment mirrors
    /// `if(state[name])clearTimeout(state[name]); state[name]=0` (js cancelTimer).
    fn cancel(&mut self, id: u64) -> u64 {
        if id != 0 {
            self.timers.retain(|(t, _)| *t != id);
        }
        0
    }

    /// dashboardListOverscanReleaseWarm (js:61-64).
    fn release_warm(&mut self) {
        self.warm_timer = 0;
        self.warm.clear();
        self.apply(false);
    }
    /// dashboardListOverscanSettle (js:65-71).
    fn settle(&mut self) {
        self.idle_timer = 0;
        self.warm = self.active.clone();
        self.direction = 0;
        self.apply(true);
        self.warm_timer = self.cancel(self.warm_timer);
        self.warm_timer = self.arm(TimerKind::Warm);
    }
    /// dashboardListOverscanScheduleSettle (js:72-76).
    fn schedule_settle(&mut self) {
        self.idle_timer = self.cancel(self.idle_timer);
        self.idle_timer = self.arm(TimerKind::Idle);
    }
    /// dashboardListOverscanOnScroll (js:77-90): NO `!moved && !raf` early return — every event,
    /// sub-pixel or not, clears the warm window and guarantees a settle re-arm via the frame.
    fn on_scroll(&mut self) {
        let next = 0.0f64.max(num_or0(self.dom_scroll_top));
        let delta = next - self.last_scroll_top;
        if delta.abs() >= SCROLL_EPSILON {
            self.direction = if delta > 0.0 { 1 } else { -1 };
        }
        self.last_scroll_top = next;
        self.warm_timer = self.cancel(self.warm_timer);
        self.warm.clear();
        if !self.raf {
            self.raf = true;
        }
    }

    /// dashboardListOverscanClear (js:19-29): a no-op when no state exists for the root.
    fn clear(&mut self) {
        if !self.enabled {
            return;
        }
        self.raf = false; // cancelAnimationFrame(state.raf)
        self.idle_timer = self.cancel(self.idle_timer);
        self.warm_timer = self.cancel(self.warm_timer);
        self.live.clear(); // dashboardListOverscanClearMarkers(state.items)
        self.enabled = false;
        self.items_len = 0;
        self.metrics.clear();
        self.viewport_height = 0.0;
        self.last_scroll_top = 0.0;
        self.direction = 0;
        self.active.clear();
        self.warm.clear();
    }

    /// dashboardListOverscanEnable (js:94-108): clear old state, capture one geometry snapshot,
    /// zero items -> no state at all. The rect->metric chain replays the JS float order exactly.
    pub fn enable(&mut self, root_top: f64) {
        self.root_rect_top = root_top;
        self.clear();
        if self.dom_items.is_empty() {
            return;
        }
        let st = num_or0(self.dom_scroll_top);
        self.metrics = self
            .dom_items
            .iter()
            .map(|[t, h]| {
                let rect_top = (t - st) + self.root_rect_top; // recorder seam: viewport-relative rect
                let top = (rect_top - self.root_rect_top) + st; // js:101 exactly
                Metric {
                    top,
                    bottom: top + 1.0f64.max(*h), // js:102 Math.max(1, rect.height)
                }
            })
            .collect();
        self.items_len = self.dom_items.len();
        self.viewport_height = 0.0f64.max(num_or0(self.dom_client_height));
        self.last_scroll_top = 0.0f64.max(num_or0(self.dom_scroll_top));
        self.direction = 0;
        self.enabled = true;
        self.apply(false);
    }

    /// Deterministic timer action (FIFO drain; see the week cull for the semantics).
    pub fn fire_timers(&mut self) {
        let due: Vec<(u64, TimerKind)> = std::mem::take(&mut self.timers);
        for (_, kind) in due {
            match kind {
                TimerKind::Idle => self.settle(),
                TimerKind::Warm => self.release_warm(),
            }
        }
    }
    /// The coalesced rAF callback (js:86-89) — it re-reads the WeakMap and bails if the state is
    /// gone; in replay the queue/listener bookkeeping already prevents that, so mirror the guard.
    pub fn fire_frame(&mut self) {
        if !self.raf {
            return;
        }
        self.raf = false;
        if !self.enabled {
            return;
        }
        self.apply(false);
        self.schedule_settle();
    }
    /// Scroll event: seam scrollTop then the listener iff a state exists for the root.
    pub fn scroll_event(&mut self, top: f64) {
        self.dom_scroll_top = top;
        if self.enabled {
            self.on_scroll();
        }
    }

    pub fn snapshot(&self) -> Value {
        json!({
            "live": self.live.iter().copied().map(|i| i as u64).collect::<Vec<u64>>(),
            "dir": self.direction,
            "warm": self.warm.len() as i64,
            "raf": self.raf as i64,
            "st": self.enabled as i64,
        })
    }

    /// Sequence bootstrap recorded by the caller: DOM seam then dashboardListOverscanEnable.
    pub fn apply_enable_input(&mut self, inp: &Value) {
        self.dom_items = items_from(&inp["items"]);
        self.dom_client_height = inp["vh"].as_f64().unwrap();
        self.dom_scroll_top = inp["scrollTop"].as_f64().unwrap();
        self.enable(inp["rootTop"].as_f64().unwrap());
    }

    /// Apply one recorded step (list_overscan_cases.mjs step vocabulary) and snapshot it.
    pub fn run_step(&mut self, st: &Value) -> Value {
        let a = st["a"].as_str().unwrap_or("");
        match a {
            "scroll" => self.scroll_event(st["top"].as_f64().unwrap()),
            "frame" => self.fire_frame(),
            "timers" => self.fire_timers(),
            "ready" => {
                if st["ready"].as_bool().unwrap() {
                    self.dom_items = items_from(&st["items"]);
                    self.dom_client_height = st["vh"].as_f64().unwrap();
                    self.dom_scroll_top = st["scrollTop"].as_f64().unwrap();
                    self.enable(st.get("rootTop").and_then(Value::as_f64).unwrap_or(self.root_rect_top));
                } else {
                    self.clear();
                }
            }
            other => panic!("list overscan replay: unknown step {other}"),
        }
        self.snapshot()
    }
}

fn items_from(v: &Value) -> Vec<[f64; 2]> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| [r[0].as_f64().unwrap(), r[1].as_f64().unwrap()])
        .collect()
}
