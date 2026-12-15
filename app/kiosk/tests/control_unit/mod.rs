//! The Dashboard Control console's CAPTURE BUILDER — one unit's build inputs and the
//! `ControlSpec`/`build` call, shared by `control_surface.rs` (the box/run gate) and
//! `button_ink.rs` (the ink-centre audit), so both score the SAME native paint.
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::data::display_api::{MapCache, WeatherAlerts};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::control_display::DisplayModel;
use serde_json::Value;

pub fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

/// OT6/D52 — the native console paints the BALANCED tier on every device, so a unit scores against
/// the base WebKit witness (`scenes/<unit>_<wh>_base.json`) wherever one exists. The twelve
/// 1024x600 units never had a base twin: they were captured on the balanced profile already, so the
/// same fixture is both witnesses.
pub fn scene_path(unit: &str, wh: &str) -> PathBuf {
    let twin = base().join(format!("scenes/{unit}_{wh}_base.json"));
    if twin.exists() { twin } else { base().join(format!("scenes/{unit}_{wh}.json")) }
}

pub fn payload(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(base().join(format!("payload/{name}.json"))).expect("payload")).expect("json")
}

pub fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// `NOW` — the pinned wall clock the console's freshness/age strings are computed against.
pub const NOW: i64 = 1_797_000_000_000;

/// One capture unit's build inputs.
pub struct Unit {
    pub scene: &'static str,
    pub payload: &'static str,
    pub wh: &'static str,
    pub tab: Tab,
    pub locked: bool,
    pub health_open: bool,
    /// The Display card this unit has OPEN (the `data-accordion` single-open model).
    pub display_open: Option<usize>,
    /// F22d: the opened card reads `/api/themes` + the settings document, so the unit needs the
    /// model (the other five lazy cards stay EMPTY — `control-lazy-loader.js`).
    pub display: bool,
    /// F22f: the System card this unit has OPEN (`#ctrlpage-system` is `data-accordion`; the Power
    /// card is index 5 and NOT lazy).
    pub system_open: Option<usize>,
}

pub const UNITS: [Unit; 36] = [
    Unit { scene: "control", payload: "control", wh: "1920x1080", tab: Tab::Overview, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "control", payload: "control", wh: "1024x600", tab: Tab::Overview, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlpin", payload: "controlpin", wh: "1920x1080", tab: Tab::Overview, locked: true, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controldisplay", payload: "controldisplay", wh: "1920x1080", tab: Tab::Display, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlhealth", payload: "controlhealth", wh: "1920x1080", tab: Tab::Overview, locked: false, health_open: true, display_open: None, display: false, system_open: None },
    // F22d: the three Display cards sections 1-3 build, each OPENED so its lazy body is painted.
    Unit { scene: "controltheme", payload: "controltheme", wh: "1920x1080", tab: Tab::Display, locked: false, health_open: false, display_open: Some(0), display: true, system_open: None },
    Unit { scene: "controlvisual", payload: "controlvisual", wh: "1920x1080", tab: Tab::Display, locked: false, health_open: false, display_open: Some(1), display: true, system_open: None },
    Unit { scene: "controldisp", payload: "controldisp", wh: "1920x1080", tab: Tab::Display, locked: false, health_open: false, display_open: Some(2), display: true, system_open: None },
    // F22e: the Display page's last three cards, each OPENED (its lazy body built).
    Unit { scene: "controldisplayw", payload: "controldisplayw", wh: "1920x1080", tab: Tab::Display, locked: false, health_open: false, display_open: Some(3), display: false, system_open: None },
    Unit { scene: "controldisplaym", payload: "controldisplaym", wh: "1920x1080", tab: Tab::Display, locked: false, health_open: false, display_open: Some(4), display: false, system_open: None },
    Unit { scene: "controldisplays", payload: "controldisplays", wh: "1920x1080", tab: Tab::Display, locked: false, health_open: false, display_open: Some(5), display: false, system_open: None },
    // F22f: the System page's six cards, one unit each plus the output console.
    Unit { scene: "controlsysupdate", payload: "controlsysupdate", wh: "1920x1080", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: Some(0) },
    Unit { scene: "controlsyspkg", payload: "controlsyspkg", wh: "1920x1080", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: Some(1) },
    Unit { scene: "controlsysterm", payload: "controlsysterm", wh: "1920x1080", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: Some(2) },
    Unit { scene: "controlsyshist", payload: "controlsyshist", wh: "1920x1080", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: Some(3) },
    Unit { scene: "controlsysdiag", payload: "controlsysdiag", wh: "1920x1080", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: Some(4) },
    Unit { scene: "controlsyspower", payload: "controlsyspower", wh: "1920x1080", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlsyslog", payload: "controlsyslog", wh: "1920x1080", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: Some(0) },
    // F22g: the Calendars page and its five cards, each captured on its own first open.
    Unit { scene: "controlcals", payload: "controlcals", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlcalmoon", payload: "controlcals", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlcalcache", payload: "controlcals", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlcallayout", payload: "controlcals", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlcalsched", payload: "controlcals", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlcalhealth", payload: "controlcals", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },

    // ---- F22j: the Settings page (`#ctrlpage-control`), one unit per OPENED `data-lazy` card ----
    Unit { scene: "controlsetsec", payload: "controlset", wh: "1920x1080", tab: Tab::Settings, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    // F22j-b: the Location and People cards, each OPENED so its lazy body is painted and gated.
    Unit { scene: "controlsetloc", payload: "controlset", wh: "1920x1080", tab: Tab::Settings, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlsetpeople", payload: "controlset", wh: "1920x1080", tab: Tab::Settings, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    // F22m: the Lists card's LOCAL half, the `Optional Microsoft To Do` account group painted
    // inert (D31) exactly as the unlinked 1.5.26 card shows it (`control-todo.js:191-215`).
    Unit { scene: "controlsettodo", payload: "controlsettodo", wh: "1920x1080", tab: Tab::Settings, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    // F22n: the Household Schedules rule EDITOR open on a new payday (`hscEditRule` +
    // `hscNewPayday`, `control-household-schedules.js:85`).
    Unit { scene: "controlhscnew", payload: "controlcals", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },

    // ---- FX83: the COMPACT DISPLAY tier (1024x600, performance profile `balanced`) — one witness
    // per page whose `@media(max-width:1100px)` rules change a grid (`scene_build::control_tier`).
    // Each is the exact sibling of its 1920x1080 unit: same payload, same opened card, narrower
    // panel. (Two different "tiers" meet here: the screen-width ladder, not the profile tier.)
    Unit { scene: "controlsetsec", payload: "controlset", wh: "1024x600", tab: Tab::Settings, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controlsettodo", payload: "controlsettodo", wh: "1024x600", tab: Tab::Settings, locked: false, health_open: false, display_open: None, display: false, system_open: None },
    Unit { scene: "controldisplayw", payload: "controldisplayw", wh: "1024x600", tab: Tab::Display, locked: false, health_open: false, display_open: Some(3), display: false, system_open: None },
    Unit { scene: "controldisplaym", payload: "controldisplaym", wh: "1024x600", tab: Tab::Display, locked: false, health_open: false, display_open: Some(4), display: false, system_open: None },
    Unit { scene: "controldisplays", payload: "controldisplays", wh: "1024x600", tab: Tab::Display, locked: false, health_open: false, display_open: Some(5), display: false, system_open: None },
    Unit { scene: "controlsysupdate", payload: "controlsysupdate", wh: "1024x600", tab: Tab::System, locked: false, health_open: false, display_open: None, display: false, system_open: Some(0) },
    Unit { scene: "controlcals", payload: "controlcals", wh: "1024x600", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None },
];
fn spec<'a>(
    u: &Unit,
    st: Option<&'a StatusModel>,
    doc: Option<&'a DoctorModel>,
    stamp: &'a str,
    dm: Option<&'a DisplayModel<'a>>,
    wx: Option<&'a WeatherAlerts>,
    mp: Option<&'a MapCache>,
    sys: Option<&'a dashgo_kiosk::scene_build::control_system::SystemView<'a>>,
    sp: Option<&'a dashgo_kiosk::scene_build::control_set::SettingsView<'a>>,
    vp: (f64, f64),
) -> ControlSpec<'a> {
    ControlSpec {
        // The committed control captures are the `basic` theme (`fixtures/themes/basic_palette.json`).
        theme: "basic",
        tab: u.tab,
        locked: u.locked,
        status: st,
        // The Diagnostics card reads the SAME saved doctor summary (`control-calendars-logs.js:130`).
        doctor: if u.health_open || u.system_open == Some(4) { doc } else { None },
        msg: "",
        pin_notice: "",
        pad_display: if u.locked { "\u{2014}" } else { "" },
        // FX108: the reference's `details.ctrlstatus-more` tiles are layout-only (the WebKit
        // `contain:layout paint` quirk) — the port lays NO body when closed (FX26d's rule), so
        // the capture build pins the CLOSED state; the runtime tap opens it (see
        // tests/control_fx108_layout.rs). The tiles' capture rows are KNOWN_OPEN-exempt.
        status_open: !u.health_open && !u.locked,
        more_open: false,
        mapcache_details_open: false,
        health_open: u.health_open,
        qa_open: false,
        doctor_stamp: stamp,
        profile: "lite",
        display_open: u.display_open,
        display: dm,
        content_open: None,
        content: None,
        cal_open: None,
        cal: None,
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: u.system_open,
        system: sys,
        scroll: 0.0,
        now_ms: NOW,
        // FX83: the CAPTURE's own viewport, not a constant — the `@media (min-width:1280px)`
        // rules (`layout.css:258-263`, `display-profile.css:48`) read this, so a 1024x600 unit must
        // be built at 1024x600 or the two-column card rows paint at the compact tier.
        vp,
        weather: wx,
        maps: mp,
        settings: None,
        muted_label: "",
        time_edit: None,
        time_value: "",
        settings_page: sp,
        hsc_edit: None,
    }
}

pub fn build_unit(u: &Unit, rp: &mut Replay) -> (control::ControlBuild, Value) {
    let (b, cap, _) = build_unit_pinned(u, rp);
    (b, cap)
}

/// OT6: the same build, plus whether the page's open anchor pinned the card's BOTTOM edge — the one
/// branch whose target is the page port's bottom, an absolute y the 48 px rail and the capture's
/// 52 px rail share, so `approved_dy` must NOT be applied to it. A page pinned to its port TOP (a
/// card taller than the port) rides the rail like every unscrolled page does.
pub fn build_unit_pinned(u: &Unit, rp: &mut Replay) -> (control::ControlBuild, Value, bool) { build_unit_inner(u, None, rp) }

/// FX26b: the SAME unit painted on another tier (`"full"`) — the only difference is the tier fact
/// the build is handed (`profile` argument + `ControlSpec::profile`), so a Full-tier frame can be
/// scored against a Lite-tier one without a second capture.
pub fn build_unit_as(u: &Unit, tier: &'static str, rp: &mut Replay) -> (control::ControlBuild, Value) {
    let (b, cap, _) = build_unit_inner(u, Some(tier), rp);
    (b, cap)
}

fn build_unit_inner(u: &Unit, tier: Option<&'static str>, rp: &mut Replay) -> (control::ControlBuild, Value, bool) {
    let cap: Value = serde_json::from_slice(&std::fs::read(scene_path(u.scene, u.wh)).expect("capture")).expect("json");
    let pay = payload(u.payload);
    let st = StatusModel::from_value(&pay["status"], &Fresh::default(), NOW);
    let doc = DoctorModel::from_value(&pay["doctor"]);
    let stamp = "Fri, Dec 11 08:23";
    let (vw, vh) = (cap["viewport"]["w"].as_f64().unwrap(), cap["viewport"]["h"].as_f64().unwrap());
    let profile = tier.unwrap_or_else(|| cap["profile"].as_str().unwrap());
    let themes: Vec<String> = pay["themes"]["themes"].as_array().map(|a| a.iter().filter_map(|e| e.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let current = pay["themes"]["current"].as_str().unwrap_or("basic");
    let base = pay["themes"]["base"].as_str().unwrap_or("basic");
    let seasonal = pay["themes"]["seasonal"].as_bool().unwrap_or(false);
    // The reference runs the harness's config: seconds off, 24-hour clock, Fahrenheit.
    let settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false }));
    // FX63-1: a capture renders a card WITH its body, so nothing is owed to the lane.
    let dm = DisplayModel { themes: &themes, current, base, seasonal, settings: &settings, owed: 0, target: 0 };
    let dm = if u.display { Some(dm) } else { None };
    let wx = pay.get("weather").map(WeatherAlerts::from_value);
    let mp = pay.get("maps").map(MapCache::from_value);
    // F22f: the System cards' four lazy models + the update console's text, all from the payload.
    use dashgo_kiosk::data::system_api;
    use dashgo_kiosk::scene_build::control_system::SystemView as _SV;
    let update = pay.get("update").map(system_api::UpdateModel::from_value);
    let pkg = pay.get("sysupdate").map(system_api::SysUpdate::from_value);
    let term = pay.get("terminal").map(system_api::Terminal::from_value);
    let hist = pay.get("history").map(|v| system_api::history_from(&v));
    let log = pay.get("log").and_then(|v| v.get("log")).and_then(|v| v.as_str());
    let sys = pay.get("update").map(|_| _SV {
        update: update.as_ref(),
        pkg: pkg.as_ref(),
        terminal: term.as_ref(),
        history: hist.as_deref(),
        update_log: if u.scene == "controlsyslog" { log } else { None },
        pkg_log: None,
        mem_log: None,
        backups_open: false,
        armed: None,
    });

    // F22k: `GET /api/calendars` — the Quick-visibility popup's chip list.
    let vis = pay.pointer("/routes/~1api~1calendars").map(dashgo_kiosk::data::calvis::CalVis::from_value);
    let mg = pay.pointer("/routes/~1api~1calendars~1manage").map(dashgo_kiosk::data::calendars_api::Manage::from_value);
    let moon = pay.pointer("/routes/~1api~1moon~1status").map(dashgo_kiosk::data::calstatus::MoonStatus::from_value);
    let cache = pay.pointer("/routes/~1api~1cache~1status").map(dashgo_kiosk::data::calstatus::CacheStatus::from_value);
    let cal_settings = dashgo_kiosk::data::model::Settings::from_value(pay.get("settings").unwrap_or(&serde_json::Value::Null));
    let sched = pay.pointer("/routes/~1api~1household-schedules").map(dashgo_kiosk::data::hsc::Schedules::from_value);
    let health = pay.pointer("/routes/~1api~1cache~1status").map(dashgo_kiosk::data::calhealth::Health::from_value);
    // F22j: the Settings page's opened card (`data-lazy`) and its five lazy models, all from the
    // unit payload. A card that is not this unit's own stays `None` — exactly what a `data-lazy`
    // card that never opened paints.
    use dashgo_kiosk::scene_build::control_set::SettingsView;
    // OT6/D52: the Settings page's cards are Security 0, Location 1, People 2, Lists 3 — the
    // Performance-profile card that used to be 0 is retired, and these witnesses were re-captured
    // with it hidden.
    let set_sec = match u.scene {
        "controlsetsec" => Some(0usize),
        "controlsetloc" => Some(1),
        "controlsetpeople" => Some(2),
        "controlsettodo" => Some(3),
        _ => None,
    };
    // F22n: the editor's model — `hscNewPayday` over the card's own document, its label used as
    // the `h3`'s `Edit <label>` title (`hscEditRule`, `control-household-schedules.js:86`).
    let hsc_draft = if u.scene == "controlhscnew" {
        sched.as_ref().map(|s| dashgo_kiosk::data::hsc_edit::new_payday(s, "2026-11-19"))
    } else {
        None
    };
    let hsc_view = hsc_draft.as_ref().map(|d| dashgo_kiosk::scene_build::control_hscedit::EditorView {
        title: format!("Edit {}", d.label()),
        draft: d,
        layers: &[],
        osk: None,
    });
    let setv = set_sec.map(|i| SettingsView {
        open: Some(i),
        security: if i == 0 { pay.get("lock") } else { None },
        location: if i == 1 { pay.get("location") } else { None },
        geo: None,
        people: if i == 2 { pay.get("people") } else { None },
        rename: None,
        pin_form: None,
        todo: if i == 3 { pay.get("todo") } else { None },
        armed: None,
        confirm: None,
        loc_editing: false,
        // F22m: no forty-tap capture has a focused field (the OSK panel is live-only).
        osk: None,
        // FX59: a capture renders a card WITH its body, so nothing is owed to the lane.
        owed: 0,
    });
    let mut sp = spec(u, Some(&st), Some(&doc), stamp, dm.as_ref(), wx.as_ref(), mp.as_ref(), sys.as_ref(), setv.as_ref(), (vw, vh));
    sp.profile = profile;
    if u.tab == Tab::Calendars {
        // The unit's OPEN card is the payload's `sec` (the capture harness opens exactly that one).
        // The OPEN card is the one the unit's own name says (the harness opens that `data-lazy`).
        let idx = match u.scene {
            "controlcalmoon" => 2,
            "controlcalcache" => 4,
            "controlcallayout" => 1,
            "controlcalsched" => 5,
            "controlhscnew" => 5,
            "controlcalhealth" => 3,
            _ => 0,
        };
        sp.cal_open = Some(idx);
        sp.cal = mg.as_ref();
        if idx == 2 {
            sp.cal_moon = moon.as_ref();
        }
        if idx == 4 {
            sp.cal_cache = cache.as_ref();
        }
        if idx == 1 {
            sp.settings = Some(&cal_settings);
        }
        if idx == 5 {
            sp.cal_sched = sched.as_ref();
        }
        if idx == 3 {
            sp.cal_health = health.as_ref();
        }
        // F22k: the Quick-visibility popup's own list (`GET /api/calendars`) — the unit that
        // captured `#pop.calendarconfirm` is the ONLY one with the surface raised.
        if u.scene == "controlcalvis" {
            sp.calvis = vis.as_ref();
        }
        sp.hsc_edit = hsc_view.as_ref();
    }
    // FX83: a capture is an OPEN, so the unit takes the same initial page offset the console's own
    // open does (`scene_build::control_anchor::open_scroll`) — WebKit's scroll anchoring pins an
    // open FIRST card that does not fit to the port's top edge. The rule needs the card frames, so
    // it is applied on the build it decides: one throwaway build at the spec's own offset, then the
    // build that is scored.
    // FX83: the card the capture harness OPENED (its `data-lazy`), i.e. what WebKit's anchor pins.
    let open_idx: Option<usize> = match u.tab {
        Tab::Overview => sp.status_open.then_some(0).or(sp.health_open.then_some(1)).or(sp.qa_open.then_some(2)),
        Tab::Display => u.display_open,
        Tab::Calendars => sp.cal_open,
        Tab::System => u.system_open,
        Tab::Settings => set_sec,
        Tab::Content => None,
    };
    let mut built = control::build(&sp, (vw, vh), profile, rp);
    // D52: ONE tier — the console is the BALANCED tier whatever the capture's `profile` says, so the
    // open-page anchor runs on every unit.
    let mut bottom_pinned = false;
    if let Some(want) = dashgo_kiosk::scene_build::control_anchor::open_scroll(sp.scroll, built.page, &built.cards, open_idx, built.max_scroll()) {
        bottom_pinned = open_idx.is_some_and(|i| dashgo_kiosk::scene_build::control_anchor::pin_of(built.page, &built.cards, i).0 == dashgo_kiosk::scene_build::control_anchor::Pin::Bottom);
        sp.scroll = want;
        built = control::build(&sp, (vw, vh), profile, rp);
    }
    (built, cap, bottom_pinned)
}

pub fn built_boxes(b: &control::ControlBuild) -> Vec<(String, [f64; 4])> {
    b.items.iter().filter_map(|i| {
        let o = i.owner.clone()?;
        let (r, _, _, _) = i.box_geom()?;
        Some((o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
    }).collect()
}

/// A `Scene` view over a build's items — the paint gate's window onto the display list
/// (`scene_build::box_paint_full` takes a `&Scene`, and `Scene` is the crate's only public way to
/// hold a list of items).
pub fn built_scene(b: &control::ControlBuild) -> dashgo_kiosk::render::Scene {
    dashgo_kiosk::render::Scene::from_json(&serde_json::json!({ "items": [] })).with_items(b.items.clone())
}
