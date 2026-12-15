//! C7a: the dashboard DOCK/STACK decision and its apply step — a 1:1 port of
//! `js/dashboard-fit.js`: constants (`:14-15`), the measure seam (`:127-141`, output shape =
//! the input struct here), the decision `dashboardFitState` (`:143-156`), the controller apply
//! pass (`:74-88,115-126,178-209` — dock classes, dock buttons/tabs, the applied-signature gate
//! and the rAF queue), and the 14-day weather day limit (`:211-215`).
//! Replay gate: `fixtures/layout/fit_dock.json` (recorder preset `fit-dock`). The DOM reads are
//! the seam: every measured number arrives via `DockMeasure`; classes/buttons/applied/rAF-queue
//! are replayed as observed snapshots, so the applied gate and the controls memo must be exact.
use super::tier::{js_number, js_round};
use serde_json::{Value, json};

/// `DASHBOARD_FIT_MIN_CALENDAR_COLUMN` (dashboard-fit.js:14) — a calendar column below this
/// forces the stack (agenda/weather move into the dock sheet).
pub const MIN_CALENDAR_COLUMN: f64 = 96.0;
/// `DASHBOARD_FIT_EPSILON` (dashboard-fit.js:15) — slack for the sidebar-overflow compare.
pub const EPSILON: f64 = 4.0;
const THRESH_WEATHER: f64 = 62.0; // weatherHeight < currentWeatherHeight + 62
const THRESH_AGENDA: f64 = 78.0; // agendaHeight  < clockHeight       + 78
const THRESH_SIDEBAR: f64 = 116.0; // sidebarHeight < clockHeight + currentWeatherHeight + 116

/// `dashboardFitMeasure()`'s return shape (`:139-141`) with the element fields reduced to
/// presence booleans — the exact Rust input struct for the decision.
#[derive(Clone, Debug)]
pub struct DockMeasure {
    pub sidebar: bool,
    pub agenda: bool,
    pub weather: bool,
    pub clock: bool,
    pub wxnow: bool,
    pub column_width: f64,
    pub sidebar_height: f64,
    pub agenda_height: f64,
    pub weather_height: f64,
    pub clock_height: f64,
    pub current_weather_height: f64,
    pub sidebar_overflow: bool, // expectedSidebarOverflow
}

/// Replay the raw DOM reads exactly as `dashboardFitMeasure` derives them: missing element -> 0,
/// `columnWidth = Math.max(0,(calWidth-8)/7)`, and the epsilon overflow read on #sidebar.
pub fn measure_from_raw(inp: &Value) -> DockMeasure {
    let p = |k: &str| inp["pres"][k].as_bool().unwrap();
    let num = |k: &str| inp[k].as_f64().unwrap();
    let cal_width = if p("calwrap") { num("calWidth") } else { 0.0 };
    DockMeasure {
        sidebar: p("sidebar"),
        agenda: p("agenda"),
        weather: p("weather"),
        clock: p("clock"),
        wxnow: p("wxnow"),
        column_width: js_max(0.0, (cal_width - 8.0) / 7.0),
        sidebar_height: if p("sidebar") { num("sidebarClient") } else { 0.0 },
        agenda_height: if p("agenda") { num("agendaClient") } else { 0.0 },
        weather_height: if p("weather") { num("weatherClient") } else { 0.0 },
        clock_height: if p("clock") { num("clockScroll") } else { 0.0 },
        current_weather_height: if p("wxnow") { num("wxnowScroll") } else { 0.0 },
        sidebar_overflow: p("sidebar") && num("sidebarScroll") > num("sidebarClient") + EPSILON,
    }
}

/// `dashboardFitState()`'s return (`:143-156`).
#[derive(Clone, Debug)]
pub struct FitState {
    pub tier: String,
    pub dock_weather: bool,
    pub dock_sidebar: bool,
    pub stack: bool,
    pub calendar_too_narrow: bool,
    pub weather_too_short: bool,
    pub agenda_too_short: bool,
    pub sidebar_too_short: bool,
}

/// `dashboardFitState(tier, measure)` — the whole dock/stack decision, op for op.
pub fn fit_state(tier: &str, m: &DockMeasure) -> FitState {
    let dock_eligible = super::app_grid::dock_eligible(tier);
    let calendar_too_narrow = m.column_width > 0.0 && m.column_width < MIN_CALENDAR_COLUMN;
    let weather_too_short = m.weather && m.wxnow && m.weather_height < m.current_weather_height + THRESH_WEATHER;
    let agenda_too_short = m.agenda && m.clock && m.agenda_height < m.clock_height + THRESH_AGENDA;
    let sidebar_too_short = m.sidebar && m.sidebar_height < m.clock_height + m.current_weather_height + THRESH_SIDEBAR;
    let measured_overflow = dock_eligible && m.sidebar_overflow;
    let mut dock_weather = tier == "min" || (dock_eligible && weather_too_short) || measured_overflow;
    let stack = dock_eligible && calendar_too_narrow;
    let mut dock_sidebar = !stack && dock_weather && (agenda_too_short || sidebar_too_short || measured_overflow);
    if stack {
        dock_sidebar = true;
        dock_weather = true;
    }
    FitState {
        tier: tier.to_string(),
        dock_weather,
        dock_sidebar,
        stack,
        calendar_too_narrow,
        weather_too_short,
        agenda_too_short,
        sidebar_too_short,
    }
}

impl FitState {
    /// `dashboardFitBlankState(tier)` — the Lite/Zero fixed display.
    pub fn blank(tier: &str) -> FitState {
        FitState {
            tier: tier.to_string(),
            dock_weather: false,
            dock_sidebar: false,
            stack: false,
            calendar_too_narrow: false,
            weather_too_short: false,
            agenda_too_short: false,
            sidebar_too_short: false,
        }
    }
    /// `dashboardFitDockClassSignature` order: [fit-dock-weather, fit-dock-sidebar, fit-stack].
    pub fn class_sig(&self) -> String {
        format!("{}{}{}", b1(self.dock_weather), b1(self.dock_sidebar), b1(self.stack))
    }
}

fn b1(b: bool) -> u8 {
    if b {
        1
    } else {
        0
    }
}

/// `dashboardFitTier()` over the controller's coerced viewport (tier thresholds live in
/// `super::tier`, already fixture-proven by the fit-tier gates; C1 proved both copies agree).
pub fn tier_of(vw: f64, vh: f64) -> String {
    super::tier::fit_tier(&json!(vw), &json!(vh)).to_string()
}


fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.max(1, Math.round(Number(v) || rootClient || 0))` — the viewport read with a 0 client
/// fallback (the recorder's #documentElement.clientWidth is 0, so a falsy side lands on 1).
fn viewport_side(v: f64) -> f64 {
    let n = if v == 0.0 || v.is_nan() { 0.0 } else { v };
    js_max(1.0, js_round(n))
}

/// `dashboardFitSetButtonState` shape after a controls pass (a=null: attribute never set).
#[derive(Clone)]
struct Btn {
    h: bool,
    a: Value,
    ah: Value,
}
impl Btn {
    fn fresh() -> Btn {
        Btn { h: false, a: Value::Null, ah: Value::Null }
    }
    /// visible -> hidden=!visible, aria-expanded=String(!!false && visible) == "false".
    fn set(visible: bool) -> Btn {
        Btn { h: !visible, a: json!("false"), ah: Value::Null }
    }
}

/// The dock controller's observable state between passes (DASHBOARD_FIT.applied/.controls plus
/// the live DOM it wrote: #app dock classes, the five dock buttons/tabs, the tier dataset).
pub struct DockController {
    applied: String,
    controls_sig: String,
    controls_calls: i64, // dashboardFitControls invocation count (memo-observable)
    classes: [bool; 3],
    btn: [Btn; 5], // forecast, compact, tabs, agenda-tab, weather-tab
    fit: Option<String>,
    fit_dpr: Option<String>,
}

/// One controller pass's environment: everything `dashboardFitController` reads from the DOM.
pub struct DockEnv<'a> {
    pub profile: &'a str,
    pub sheet_open: bool, // dashboardFitSheetIsOpen()
    pub app_present: bool, // #app (controller bails without it)
    pub vw: f64,
    pub vh: f64,
    pub dpr: f64,
    pub measure: DockMeasure,
}

impl DockController {
    /// Start from the recorded initial dock class state on #app (e.g. a leftover `fit-stack`).
    pub fn new(initial: &[String]) -> DockController {
        DockController {
            applied: String::new(),
            controls_sig: String::new(),
            controls_calls: 0,
            classes: [
                initial.iter().any(|c| c == "fit-dock-weather"),
                initial.iter().any(|c| c == "fit-dock-sidebar"),
                initial.iter().any(|c| c == "fit-stack"),
            ],
            btn: [Btn::fresh(), Btn::fresh(), Btn::fresh(), Btn::fresh(), Btn::fresh()],
            fit: None,
            fit_dpr: None,
        }
    }

    /// `dashboardFitWeatherDayLimit` (`:211-215`): 3 when #app carries fit-dock-weather and no dock
    /// sheet is open; else 0 (D52: the kiosk is never the Lite blank state). The rule itself is
    /// `layout::sidebar_geom::Classes::weather_day_limit` — the scene path resolves it there, so the
    /// replay gate and the painted strip cannot drift.
    pub fn weather_day_limit(&self, sheet_open: bool) -> i64 {
        crate::layout::sidebar_geom::Classes {
            dock_weather: self.classes[0],
            dock_sidebar: self.classes[1],
            stack: self.classes[2],
        }
        .weather_day_limit(sheet_open)
    }

    /// `dashboardFitController(reason)` — one measured pass; returns the observed snapshot
    /// {classes, controls, queued, applied, fit, fitDpr, buttons} exactly as recorded.
    pub fn pass(&mut self, env: &DockEnv) -> Value {
        if !env.app_present {
            return self.snapshot(None, 0); // `if(!root||!app)return;` — nothing at all happens
        }
        let w = viewport_side(env.vw);
        let h = viewport_side(env.vh);
        let dpr = js_max(1.0, {
            let d = js_number(&json!(env.dpr));
            if d == 0.0 || d.is_nan() { 1.0 } else { d }
        });
        let tier = tier_of(w, h);
        // dashboardFitApplyViewportTier: dataset.fit / dataset.fitDpr (String(round(dpr*100)/100)).
        self.fit = Some(tier.clone());
        self.fit_dpr = Some(js_num_str((dpr * 100.0).round() / 100.0));
        if env.sheet_open {
            // `if(dashboardFitSheetIsOpen())return;` — tier dataset landed, nothing else moves.
            return self.snapshot(Some(self.class_sig()), 0);
        }
        let state = fit_state(&tier, &env.measure);
        // (The pre-measure class strip at :198-200 is unobservable here: the measure reads
        // heights/widths the recorder fixed, and the classes are re-applied below.)
        self.apply_dock_classes(&state);
        self.sync_controls(&state);
        let sig = state_sig(&state, w, h);
        let queued = if sig != self.applied {
            self.applied = sig;
            1 // dashboardFitQueueGeometryRender: not Lite, renderQueued false -> one rAF
        } else {
            0
        };
        self.snapshot(Some(state.class_sig()), queued)
    }

    /// `dashboardFitDockClassSignature(#app)` — the live dock class state.
    fn class_sig(&self) -> String {
        format!("{}{}{}", b1(self.classes[0]), b1(self.classes[1]), b1(self.classes[2]))
    }

    /// `dashboardFitApplyDockClasses` — the toggle outcome (final class set == desired).
    fn apply_dock_classes(&mut self, s: &FitState) {
        self.classes = [s.dock_weather, s.dock_sidebar, s.stack];
    }

    /// `dashboardFitSyncControls` + `dashboardFitControls` (`:83-88,115-126`).
    fn sync_controls(&mut self, s: &FitState) {
        let sig = format!("{}|{}|{}", b1(s.dock_weather), b1(s.dock_sidebar), b1(s.stack));
        if sig == self.controls_sig {
            return; // memo hit: buttons untouched
        }
        self.controls_sig = sig;
        self.controls_calls += 1;
        self.btn[0] = Btn::set(s.dock_weather && !s.dock_sidebar && !s.stack);
        self.btn[1] = Btn::set(s.dock_sidebar && !s.stack);
        self.btn[2].h = !s.stack; // #fitdocktabs: hidden=!stack, aria-hidden=String(!stack)
        self.btn[2].ah = json!(if s.stack { "false" } else { "true" });
        self.btn[3] = Btn::set(s.stack);
        self.btn[4] = Btn::set(s.stack);
    }

    fn snapshot(&self, classes: Option<String>, queued: i64) -> Value {
        let btn = |b: &Btn| json!({ "h": b.h, "a": b.a, "ah": b.ah });
        json!({
            "classes": classes,
            "controls": self.controls_calls,
            "queued": queued,
            "applied": self.applied,
            "fit": self.fit.clone().unwrap_or_default(),
            "fitDpr": self.fit_dpr.clone().unwrap_or_default(),
            "buttons": {
                "f": btn(&self.btn[0]), "c": btn(&self.btn[1]), "t": btn(&self.btn[2]),
                "a": btn(&self.btn[3]), "w": btn(&self.btn[4])
            }
        })
    }
}

/// `dashboardFitStateSignature(tier,state,view)` (`:64-66`) with the rounded viewport.
fn state_sig(s: &FitState, w: f64, h: f64) -> String {
    format!("{}|{}|{}|{}|{}|{}", s.tier, b1(s.dock_weather), b1(s.dock_sidebar), b1(s.stack), js_num_str(w), js_num_str(h))
}

/// `String(x)` for the small integral/half doubles this module produces (f64 Display matches
/// V8 on every recorded value: "1", "1.5", "1.25", "1920").
fn js_num_str(x: f64) -> String {
    format!("{}", x)
}
