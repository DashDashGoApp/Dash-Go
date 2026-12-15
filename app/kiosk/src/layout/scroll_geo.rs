//! `scroll_geo` — T3(C6c) port of the CONTROL geometry preview anchor math + deferred commit
//! (app/ui/js/settings-calendar-geometry.js, T3a #23), replayed decision-exact by
//! `tests/layout_scroll_policy.rs` against fixtures/layout/scroll_geo.json.
//!
//! The anchor object is the policy payload: `home` (inside the 8 px band around today — or while
//! today's top is unknown), `week {weekOffset, ratio}` (which week row the top sat in + how far
//! down it, clamped [0,1]; non-finite ratio -> 0), or `raw {top}` when the row set cannot answer
//! (no currentweek row, or no rows at all). Restore recomputes the target from the CURRENT row
//! geometry: the clamped requested row `max(0, rowTop + rowHeight * ratio)` for `week`, the home
//! top for `home`/missing anchors, else `max(0, Number(anchor.fallbackTop)||0)` — note the 1.5.26
//! quirks pinned by fixtures: a `raw` anchor restores fallbackTop (undefined on a freshly captured
//! raw anchor -> 0), NOT its captured `top`; and when currentweek is missing but rows exist, the
//! week restore still lands on the clamped row (requested = -1 + weekOffset). The transaction
//! machine (pending/committing/serial guard, double-rAF deferral, render+afterFit continuation) is
//! ported 1:1; calendarSetWeekCullReady's cull-side effect belongs to the C6a cull module (here it
//! is only the emitted `cullReady` decision).
use serde_json::{json, Value};

use crate::layout::scroll_policy::{js_num, js_round};

#[derive(Clone, Debug)]
pub struct Row {
    pub top: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeoHome {
    pub top: f64,
    pub ready: bool,
    pub suspended: bool,
}

impl Default for GeoHome {
    fn default() -> Self {
        GeoHome { top: 0.0, ready: false, suspended: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GeoAnchor {
    Home,
    Raw { top: f64 },
    Week { week_offset: f64, ratio: f64, fallback_top: f64 },
}

impl GeoAnchor {
    /// The recorded `geoAnchor` decision object (key-for-key with the fixture).
    pub fn to_decision(&self) -> Value {
        match self {
            GeoAnchor::Home => json!({"t": "geoAnchor", "kind": "home"}),
            GeoAnchor::Raw { top } => json!({"t": "geoAnchor", "kind": "raw", "top": top}),
            GeoAnchor::Week { week_offset, ratio, fallback_top } => {
                json!({"t": "geoAnchor", "kind": "week", "weekOffset": week_offset, "ratio": ratio, "fallbackTop": fallback_top})
            }
        }
    }
}

/// Parse a fixture/JSON anchor object (restore inputs travel as plain objects).
pub fn anchor_from(v: &Value) -> Option<GeoAnchor> {
    if v.is_null() {
        return None;
    }
    match v.get("kind").and_then(Value::as_str) {
        Some("home") => Some(GeoAnchor::Home),
        Some("raw") => Some(GeoAnchor::Raw { top: js_num(v.get("top").unwrap_or(&Value::Null)) }),
        Some("week") => Some(GeoAnchor::Week {
            week_offset: js_num(v.get("weekOffset").unwrap_or(&Value::Null)),
            ratio: js_num(v.get("ratio").unwrap_or(&Value::Null)),
            fallback_top: js_num(v.get("fallbackTop").unwrap_or(&Value::Null)),
        }),
        _ => Some(GeoAnchor::Home), // !anchor || kind==="home" branch
    }
}

/// `calendarGeometryClampRatio` (:11-14).
pub fn clamp_ratio(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `calendarGeometryCaptureAnchor` (:15-32). `cw` is the currentweek row index (-1 when absent).
pub fn capture_anchor(rows: &[Row], cw: i64, home: GeoHome, scroll_top: f64) -> GeoAnchor {
    let top = scroll_top.max(0.0); // Math.max(0, Number(target.scrollTop)||0)
    if !home.ready || (top - home.top).abs() < 8.0 {
        return GeoAnchor::Home;
    }
    let mut row_index: i64 = -1;
    for (i, r) in rows.iter().enumerate() {
        let start = if r.top.is_finite() { r.top } else { 0.0 }; // Number(row.offsetTop)||0
        let end = start + r.height.max(1.0); // Math.max(1, Number(offsetHeight)||1)
        if top >= start && top < end {
            row_index = i as i64;
            break;
        }
    }
    if row_index < 0 {
        // first row starting strictly below `top`, minus 1; none -> -2; clamped into range.
        let raw = match rows.iter().position(|r| r.top > top) {
            Some(i) => i as i64 - 1,
            None => -2,
        };
        row_index = if rows.is_empty() { 0 } else { raw.clamp(0, rows.len() as i64 - 1) };
    }
    match rows.get(row_index as usize) {
        Some(r) if cw >= 0 => GeoAnchor::Week {
            week_offset: (row_index - cw) as f64,
            ratio: clamp_ratio((top - r.top) / r.height.max(1.0)),
            fallback_top: top,
        },
        _ => GeoAnchor::Raw { top },
    }
}

/// `calendarGeometryRestoreAnchor` (:48-70). Emits the `home` set decision (setCalendarScrollHomeTop
/// runs for every restore) and the resulting scrollTop write decision. `home_top` is the CURRENT
/// #currentweek.offsetTop (max(0, Number()||0) applied by the caller's table).
pub fn restore_anchor(anchor: Option<&GeoAnchor>, rows: &[Row], cw: i64, home_top: f64, out: &mut Vec<Value>) {
    let home = home_top.max(0.0);
    out.push(json!({"t": "home", "top": home}));
    let st: f64 = match anchor {
        None | Some(GeoAnchor::Home) => home,
        Some(GeoAnchor::Week { week_offset, ratio, fallback_top }) => {
            let requested = cw + js_round(js_num(&json!(week_offset))) as i64; // Math.round half-up
            let row = if rows.is_empty() {
                None
            } else {
                rows.get(requested.clamp(0, rows.len() as i64 - 1) as usize)
            };
            match row {
                Some(r) => (r.top.max(0.0) + r.height.max(1.0) * clamp_ratio(*ratio)).max(0.0),
                None => fallback_top.max(0.0),
            }
        }
        // raw (and any unknown kind): fallbackTop only — absent on captured raw anchors -> 0.
        Some(GeoAnchor::Raw { .. }) => 0.0,
    };
    out.push(json!({"t": "st", "v": st}));
}

/// The transaction state (CALENDAR_GEOMETRY_TRANSACTION).
#[derive(Default)]
pub struct GeoTx {
    pub pending: bool,
    pub committing: bool,
    pub anchor: Option<GeoAnchor>,
    pub serial: u64,
}

/// `calendarGeometryCommitPending` (:8-10).
impl GeoTx {
    pub fn commit_pending(&self) -> bool {
        self.pending || self.committing
    }

    /// `calendarGeometryBeginPreview` (:37-46). `ctrl_show` = #ctrl has class show.
    pub fn begin_preview(&mut self, ctrl_show: bool, anchor: GeoAnchor, out: &mut Vec<Value>) -> bool {
        if self.commit_pending() {
            return true;
        }
        if !ctrl_show {
            return false;
        }
        self.anchor = Some(anchor);
        self.pending = true;
        self.serial += 1;
        out.push(json!({"t": "cullReady", "v": false}));
        out.push(json!({"t": "homeSusp", "v": true}));
        true
    }

    /// `calendarGeometryCommitAfterControlClose` (:81-98) synchronous part: arms the rAF chain.
    /// Returns Some(serial) when scheduled (caller queues the outer rAF job).
    pub fn commit_after_close(&mut self, out: &mut Vec<Value>) -> Option<u64> {
        if !self.pending || self.committing {
            return None;
        }
        let serial = self.serial;
        self.pending = false;
        self.committing = true;
        out.push(json!({"t": "rafArm"}));
        Some(serial)
    }

    /// The OUTER rAF callback body: guards the serial, then queues the inner frame (:86-96).
    pub fn raf_outer(&self, serial: u64, out: &mut Vec<Value>) -> Option<u64> {
        if serial != self.serial {
            return None;
        }
        out.push(json!({"t": "rafArm"}));
        Some(serial)
    }

    /// The INNER rAF callback body. With renderCalendar+calendarAfterLayoutFit present (the app
    /// state, `stubs` in the probe) it renders and waits for the fit callback; without them
    /// (typeof guards) finishCommit runs straight away: returns None and the caller finishes inline.
    pub fn raf_inner(&self, serial: u64, stubs: bool, out: &mut Vec<Value>) -> Option<u64> {
        if serial != self.serial {
            return None;
        }
        if stubs {
            out.push(json!({"t": "render", "force": true, "deferHome": true}));
            out.push(json!({"t": "afterFit", "serial": 0})); // calendarRenderSerial absent in the subset -> 0
            return Some(serial);
        }
        None
    }

    /// `calendarGeometryFinishCommit` (:71-80).
    pub fn finish_commit(&mut self, serial: u64, rows: &[Row], cw: i64, home_top: f64, out: &mut Vec<Value>) {
        if serial != self.serial {
            return;
        }
        let anchor = self.anchor.clone();
        restore_anchor(anchor.as_ref(), rows, cw, home_top, out);
        self.pending = false;
        self.committing = false;
        self.anchor = None;
        out.push(json!({"t": "homeSusp", "v": false}));
    }
}
