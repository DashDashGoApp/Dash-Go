#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX31c/FX31d gate — the sidebar GEOMETRY memo's weather projection (`scene_build::geowx`) must be
//! invisible: for every weather arrival that cannot move a box in the column, the incremental path
//! must NOT re-run the column; for every one that CAN (`FX31d`), it must re-place only the weather
//! half (`#weather`/`#wxnow`/`#wx14`, `geowx::wx_runs`) and keep the memoised column above it —
//! while BOTH are pixel-identical to a cold full build of the same data.
//!
//! FX31d split the two counters the tour asserts: `geowx::runs` is the WEATHER-FREE half (the C6b
//! agenda tree, its measured rows, the clock/`#agenda`/`#agendalist` rects), `geowx::wx_runs` the
//! weather half re-placed from a MOVED projection. An IN projection must therefore cost
//! `runs 0 / wx_runs 1` — and no `side`/`agenda` section rebuild — where FX31c paid a whole pass.
//!
//! The projection folds MEASURED text widths, not the texts (`geowx` module header): a change that
//! moves a box changes a folded width, so the key moves; a change that cannot (a tabular-digit
//! swap, a field nothing paints) leaves the key alone and the memo serves the previous pass's
//! boxes. The weather SECTION still rebuilds its items either way (`sections_wx::sig` carries the
//! text), which is what makes the counter assertions below meaningful: `weather` in `rebuilt[]`
//! with `sidebar_geom` runs at 0 is exactly "repainted, not re-laid-out".
//!
//! Sequences, in the order they run (the builder boots ONCE and is walked through all of them, so
//! each step reuses whatever the previous one left in the memo):
//! * `tick`            — a minute: nothing weather, `dirty=[clock,chrome]`.
//! * `humidity 58->59` — a PAINTED change with the same digit count: tabular, so no box moves.
//! * `humidity ->100`  — the same field, a digit MORE: the widest `.sub` run the box must fit.
//! * `wx14 +1`         — FX31b's own arm: `daily.temperature_2m_max[0] += 1`, same digit count.
//! * `wx14 ->105`      — three digits: the `.temps` track and the row's `.hi` run move.
//! * `icon 2->61`      — a condition change: the glyph AND the WMO description (the `.meta > b`
//!                       run and the `.desc` rows), so the column really does re-lay-out.
//! * `hourly added`    — a field nothing in the sidebar paints or measures.
//! * `alerts added`    — same (the alert bar's document, not the column's).
//! * `daily -> 4 rows` — the `#wx14` row COUNT: every row below moves up.
//! * `rotation`        — the pinned day advances: day labels, `today` pin, agenda tree.
//! * `event move`      — an event added to one cell and removed from it: calendar + agenda.
//! * `theme switch`    — a substituted paint table: geometry is table-independent (runs 0), pixels
//!                       are not (the frame must change), so this also proves the memo does not
//!                       swallow a repaint.
//! * `wx type switch`  — `weatherTextSize`/`-Weight`: every weather run and both box models move.
//! * `back to base`    — the first data/instant again: the memo holds entries from step 1..13.
//!
//! Everything is synthetic (the committed `fixtures/visual` payload + mutations); at both tiers.
//! Run: `DASHGO_KIOSK_FONTS=<dir> cargo test --release --test refresh_sidecache_equiv`.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{data_from_payload, geowx, sections::DashboardBuilder};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{Value, json};

const EPOCH: i64 = 1_765_000_000_000;
const DAY: i64 = 86_400_000;

fn vis(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
        .join("fixtures/visual")
        .join(rel)
}

fn chrome_for(label: &str) -> CalChrome {
    let fs = FeedScene::load(vis(&format!("scenes/dash_{label}.json")).to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

struct Rig {
    table: StyleTable,
    profile: String,
    chrome: CalChrome,
    z: Zone,
    vp: (f64, f64),
}

fn rig(label: &str) -> Rig {
    let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("style table");
    Rig {
        profile: table.profile.clone(),
        table,
        chrome: chrome_for(label),
        z: Zone::load_named("America/Chicago"),
        vp: match label { "1920x1080" => (1920.0, 1080.0), _ => (1024.0, 600.0) },
    }
}

fn payload() -> Value {
    serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).expect("payload")).expect("payload json")
}

fn fonts() -> String {
    std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS")
}

/// The painted frame's hash — the gate's metric (the form `refresh_sections`,
/// `refresh_fastpath_equiv` and `refresh_cellcache_equiv` use).
fn frame(rp: &mut Replay, sc: &Scene) -> u64 {
    rp.paint(sc);
    let mut h = DefaultHasher::new();
    sc.items.len().hash(&mut h);
    rp.pm.data().hash(&mut h);
    h.finish()
}

/// The SLOW path: a cold builder's whole-dashboard build at this data + instant.
fn slow(rig: &Rig, table: &StyleTable, d: &DashboardData, epoch: i64, rp: &mut Replay) -> u64 {
    let mut cold = DashboardBuilder::new();
    let seam = seam_from(d, &rig.z, epoch);
    let clock = seam.clock(d.settings.clock24);
    let b = cold.build(d, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, table, rp);
    frame(rp, &b.scene)
}

/// What one incremental step did: its painted hash, the dirty section names, how many
/// `sidebar_geom` passes it ran, and the per-section rebuilt item counts (`secwatch`).
struct Step {
    hash: u64,
    dirty: Vec<&'static str>,
    geo_runs: u64,
    wx_runs: u64,
    rebuilt: Vec<(&'static str, usize)>,
}

fn step(inc: &mut DashboardBuilder, rig: &Rig, table: &StyleTable, d: &DashboardData, epoch: i64, rp: &mut Replay, tag: &str) -> Step {
    let seam = seam_from(d, &rig.z, epoch);
    let clock = seam.clock(d.settings.clock24);
    let before = geowx::runs();
    let wx_before = geowx::wx_runs();
    let (b, dirty) = inc.refresh(d, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, table, rp);
    let geo_runs = geowx::runs() - before;
    let wx_runs = geowx::wx_runs() - wx_before;
    let rebuilt = dashgo_kiosk::scene_build::secwatch::last();
    let names: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
    let fast = frame(rp, &b.scene);
    let want = slow(rig, table, d, epoch, rp);
    assert_eq!(fast, want, "{tag}: fast path != cold full build (dirty=[{}], column runs {geo_runs}, weather half {wx_runs})", names.join(","));
    Step { hash: fast, dirty: names, geo_runs, wx_runs, rebuilt }
}

impl Step {
    /// A section's rebuilt item count in this step (0 = it kept its previous run).
    fn rebuilt_n(&self, name: &str) -> usize {
        self.rebuilt.iter().find(|(n, _)| *n == name).map(|(_, k)| *k).unwrap_or(0)
    }
    /// FX31d: the weather moved the column's lower boxes and NOTHING above them: the weather half
    /// re-placed (`wx_runs 1`), the weather-free half did not run, and neither the `#sidebar`/
    /// `#agenda` run nor the agenda rows were rebuilt. This is the whole point of the split.
    fn assert_wx_in(&self, tag: &str) {
        assert_eq!(self.geo_runs, 0, "{tag}: an IN projection must not re-run the column above #weather");
        assert_eq!(self.wx_runs, 1, "{tag}: a moved projection must re-place the weather half exactly once");
        assert_eq!(self.rebuilt_n("side"), 0, "{tag}: #sidebar/#agenda kept their run: {:?}", self.rebuilt);
        assert_eq!(self.rebuilt_n("agenda"), 0, "{tag}: the agenda rows kept their run: {:?}", self.rebuilt);
    }
}

fn set_wx(d: &mut DashboardData, f: impl Fn(&mut Value)) {
    let mut raw = if d.weather.raw.is_null() { json!({}) } else { d.weather.raw.clone() };
    f(&mut raw);
    d.weather.raw = raw;
}

fn add_event(d: &mut DashboardData, uid: &str, off_ms: i64) {
    d.events.events.push(CalendarEvent {
        id: uid.to_string(), title: format!("Synthetic {uid}"), desc: String::new(), location: String::new(),
        start_ms: EPOCH + off_ms, end_ms: Some(EPOCH + off_ms + 3_600_000), all_day: false,
        uid: uid.to_string(), app_owner: String::new(), cal_name: "synthetic".into(),
        cal_color: "#888888".into(), cal_owner: String::new(), raw: Value::Null,
    });
}

/// The staleness tour (see the file header): the assertions are the gate, the prints are the
/// per-step table the chunk's FINAL ANSWER quotes.
///
/// The memo is ONE slot (`DashboardBuilder::geom`), so every assertion is about the transition from
/// the PREVIOUS step's key: a step that re-establishes a key after the memo moved is a run, and the
/// `settle` steps below exist exactly so the interesting steps are measured from a settled builder.
fn tour(label: &str) {
    let mut rp = Replay::new(load_faces(&fonts()));
    let rig = rig(label);
    let mut table = rig.table.clone();
    let base = data_from_payload(&payload());
    let mut inc = DashboardBuilder::new();
    let seam0 = seam_from(&base, &rig.z, EPOCH);
    let c0 = seam0.clock(base.settings.clock24);
    let boot = inc.build(&base, &seam0, rig.vp, &rig.profile, &c0, &rig.z, &rig.chrome, &table, &mut rp);
    assert_eq!(frame(&mut rp, &boot.scene), slow(&rig, &table, &base, EPOCH, &mut rp), "{label} boot frame");
    let mut prev = frame(&mut rp, &boot.scene);
    // Start the tour at 06:00 local (EPOCH itself sits minutes before midnight): the minute steps
    // below must be MINUTE steps, and a `pin` day crossing is a rotation (step 11) on purpose.
    let mut ep = EPOCH + 6 * 3_600_000;

    // 0. move the builder to the tour's instant (the boot was at EPOCH): one re-layout, then the
    //    memo is settled for the whole tour below.
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "settle 0");
    assert_eq!(s.geo_runs, 1, "moving off the boot instant is one re-layout");

    // 1. a minute tick: no weather at all, so the memo must already serve (FX31's win, kept).
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "tick");
    assert_eq!(s.geo_runs, 0, "a minute tick must never re-run the geometry pass");
    println!("FX31D {label} tick            : column runs {} weather half {} rebuilt {:?}", s.geo_runs, s.wx_runs, s.dirty);

    // 2. humidity 58 -> 59: PAINTED (the `.sub` run), same digit count -> no box moves.
    let mut d_h = base.clone();
    set_wx(&mut d_h, |w| w["current"]["relative_humidity_2m"] = json!(59.0));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_h, ep, &mut rp, "humidity 58->59");
    assert_eq!(s.geo_runs, 0, "a humidity change must not re-run the geometry pass");
    assert!(s.rebuilt_n("weather") > 0, "the weather section must still repaint the new text: {:?}", s.rebuilt);
    assert_ne!(s.hash, prev, "the humidity text must change pixels");
    println!("FX31D {label} humidity 58->59 : column runs {} weather half {} weather rebuilt {}", s.geo_runs, s.wx_runs, s.rebuilt_n("weather"));
    prev = s.hash;

    // 3. humidity -> 100: three digits instead of two, and still not the widest run of the meta
    //    column (the pills are), so not even that moves a box — the projection's whole point.
    let mut d_h2 = base.clone();
    set_wx(&mut d_h2, |w| w["current"]["relative_humidity_2m"] = json!(100.0));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_h2, ep, &mut rp, "humidity ->100");
    assert_eq!(s.geo_runs, 0, "even a 3-digit humidity change leaves the meta column's width alone");
    assert!(s.rebuilt_n("weather") > 0, "the weather section must still repaint the new text");
    println!("FX31D {label} humidity ->100  : column runs {} weather half {} weather rebuilt {}", s.geo_runs, s.wx_runs, s.rebuilt_n("weather"));
    prev = s.hash;

    // 4. the CURRENT temperature: `.big` is a flex run whose width sets the meta column's x, so a
    //    third digit re-measures the whole `#wxnow` box.
    let mut d_b = base.clone();
    set_wx(&mut d_b, |w| w["current"]["temperature_2m"] = json!(105.6));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_b, ep, &mut rp, "wxnow big ->106");
    s.assert_wx_in("wxnow big");
    assert_ne!(s.hash, prev, "a 3-digit current temp must change pixels");
    println!("FX31D {label} wxnow big       : column runs {} weather half {}", s.geo_runs, s.wx_runs);
    prev = s.hash;

    // 4b. settle.
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "settle 1");
    s.assert_wx_in("settle 1"); // the memo holds the 106-degree boxes: the weather half moves back
    prev = s.hash;

    // 5. FX31b's arm: daily max[0] + 1..3 (68 -> 69/70/71). One digit changes, the advance barely
    //    does, and `#wx14`'s `.temps` track floors at 64 px: the column keeps its boxes.
    for k in 1..=3 {
        let mut d = base.clone();
        set_wx(&mut d, |w| {
            let t = w["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(68.0);
            w["daily"]["temperature_2m_max"][0] = json!(t + k as f64);
        });
        ep += 60_000;
        let s = step(&mut inc, &rig, &table, &d, ep, &mut rp, &format!("wx14 +{k}"));
        assert_eq!(s.geo_runs, 0, "a same-width `#wx14` temp must not re-run the geometry pass");
        assert!(s.rebuilt_n("weather") > 0, "the weather section must still repaint the chip digits");
        println!("FX31D {label} wx14 +{k}         : column runs {} weather half {} weather rebuilt {}", s.geo_runs, s.wx_runs, s.rebuilt_n("weather"));
        prev = s.hash;
    }

    // 6. three digits: the `.temps` track and the `.hi`/`.lo` runs move with it.
    let mut d_3 = base.clone();
    set_wx(&mut d_3, |w| w["daily"]["temperature_2m_max"][0] = json!(105));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_3, ep, &mut rp, "wx14 ->105");
    s.assert_wx_in("wx14 ->105");
    assert_ne!(s.hash, prev, "the wider temp must change pixels");
    println!("FX31D {label} wx14 ->105      : column runs {} weather half {}", s.geo_runs, s.wx_runs);
    prev = s.hash;
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "settle 2");
    s.assert_wx_in("settle 2"); // settling back from a 3-digit row re-places the weather half
    prev = s.hash;

    // 7. a CONDITION change whose description has the same shape: the glyph AND the `.meta > b`
    //    text change, the box does not (one line either way, and the pills set the column's width).
    //    FX31c: the icon KEY alone can never move a box (`geowx` header), the description can — and
    //    here it does not: a repaint without a re-layout.
    let mut d_i = base.clone();
    set_wx(&mut d_i, |w| w["current"]["weather_code"] = json!(61));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_i, ep, &mut rp, "icon 2->61");
    assert_eq!(s.geo_runs, 0, "a same-shape description must not re-run the geometry pass");
    assert!(s.rebuilt_n("weather") > 0, "the icon + description must repaint");
    assert_ne!(s.hash, prev, "a new condition must change pixels");
    println!("FX31D {label} icon 2->61       : column runs {} weather half {} weather rebuilt {}", s.geo_runs, s.wx_runs, s.rebuilt_n("weather"));
    prev = s.hash;

    // 7b. a LONG description (code 96 = thunderstorm with hail): the `.b` run wraps to a second
    //     line, so `#wxnow` grows and every box under it moves.
    let mut d_l = base.clone();
    set_wx(&mut d_l, |w| w["current"]["weather_code"] = json!(96));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_l, ep, &mut rp, "icon ->96 long desc");
    s.assert_wx_in("icon ->96");
    assert_ne!(s.hash, prev, "a taller `#wxnow` must change pixels");
    println!("FX31D {label} icon ->96        : column runs {} weather half {}", s.geo_runs, s.wx_runs);
    prev = s.hash;
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "settle 3");
    s.assert_wx_in("settle 3"); // settling back from the wrapped description moves the weather half
    prev = s.hash;

    // 8. a field nothing in the column paints: an `hourly` block arrives. No fingerprint, no
    //    geometry pass, no pixel.
    let mut d_hr = base.clone();
    set_wx(&mut d_hr, |w| w["hourly"] = json!({"time": ["2026-11-19T00:00"], "temperature_2m": [60.0], "length": 1}));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_hr, ep, &mut rp, "hourly added");
    assert_eq!(s.geo_runs, 0, "an unpainted weather field must not re-run the geometry pass");
    assert_eq!(s.rebuilt_n("weather"), 0, "an unpainted field must not rebuild the section either: {:?}", s.dirty);
    // NB: the frame hash cannot assert "no pixel", only "the frame the cold build also produces"
    // (the clock text moved with the minute) — the counters above are the assertion.
    println!("FX31D {label} hourly added    : column runs {} weather half {} dirty {:?}", s.geo_runs, s.wx_runs, s.dirty);

    // 9. an alert document: the alert bar's, not the column's.
    let mut d_al = base.clone();
    set_wx(&mut d_al, |w| w["alerts"] = json!([{"event": "Wind Advisory", "description": "Synthetic gusts"}]));
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_al, ep, &mut rp, "alerts added");
    assert_eq!(s.geo_runs, 0, "an alert must not re-run the column's geometry pass");
    println!("FX31D {label} alerts added    : column runs {} weather half {} dirty {:?}", s.geo_runs, s.wx_runs, s.dirty);

    // 10. the `#wx14` ROW COUNT: four days instead of sixteen — every row below moves up.
    let mut d_n = base.clone();
    set_wx(&mut d_n, |w| {
        for k in ["time", "weather_code", "temperature_2m_max", "temperature_2m_min", "uv_index_max"] {
            if let Some(a) = w["daily"][k].as_array_mut() {
                a.truncate(4);
            }
        }
    });
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_n, ep, &mut rp, "daily -> 4 rows");
    s.assert_wx_in("daily -> 4 rows");
    assert_ne!(s.hash, prev, "a shorter strip must change pixels");
    println!("FX31D {label} daily -> 4 rows : column runs {} weather half {}", s.geo_runs, s.wx_runs);
    prev = s.hash;
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "settle 4");
    s.assert_wx_in("settle 4"); // settling back from four rows moves the weather half only
    prev = s.hash;

    // 11. day rotation (midnight): the day labels, the `today` pin and the agenda tree move.
    ep += DAY;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "rotation");
    assert_eq!(s.geo_runs, 1, "a day rotation must re-run the geometry pass");
    assert!(s.dirty.contains(&"calendar") && s.dirty.contains(&"agenda"), "a rotation dirties calendar+agenda: {:?}", s.dirty);
    assert_ne!(s.hash, prev, "a rotation must change pixels");
    println!("FX31D {label} rotation        : column runs {} weather half {} rebuilt {:?}", s.geo_runs, s.wx_runs, s.dirty);
    prev = s.hash;

    // 12. an event that MOVES across a cell boundary (added to one day, removed from another).
    let mut d_e = base.clone();
    add_event(&mut d_e, "fx31c-move", 26 * 3_600_000);
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_e, ep, &mut rp, "event add");
    assert_eq!(s.geo_runs, 1, "an event arrival re-runs the agenda geometry");
    assert!(s.rebuilt_n("calendar") > 0, "an event arrival must rebuild the calendar");
    prev = s.hash;
    let mut d_e2 = d_e.clone();
    add_event(&mut d_e2, "fx31c-move-2", 50 * 3_600_000);
    d_e2.events.events.retain(|e| e.uid != "fx31c-move");
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_e2, ep, &mut rp, "event move");
    assert_eq!(s.geo_runs, 1, "a moved event re-runs the agenda geometry");
    assert_ne!(s.hash, prev, "the moved event must change pixels");
    println!("FX31D {label} event move      : column runs {} weather half {}", s.geo_runs, s.wx_runs);
    prev = s.hash;
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "settle 5");
    assert_eq!(s.geo_runs, 1, "settling back from the synthetic events re-lays once");
    prev = s.hash;

    // 13. THEME: a substituted table. Geometry never reads it (runs 0), paint does (frame moves).
    for v in table.elements.values_mut() {
        v.color = "rgb(1, 2, 3)".into();
    }
    inc.invalidate();
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "theme switch");
    assert_eq!(s.geo_runs, 0, "the geometry pass is table-independent: a theme must not re-run it");
    assert!(s.dirty.contains(&"weather"), "a theme switch must repaint the weather: {:?}", s.dirty);
    assert_ne!(s.hash, prev, "a theme switch must change pixels");
    println!("FX31D {label} theme switch    : column runs {} weather half {} dirty {:?}", s.geo_runs, s.wx_runs, s.dirty);
    prev = s.hash;

    // 14. weather TYPOGRAPHY: sizes/weights/stacks of every weather run and of both box models.
    let mut d_t = base.clone();
    d_t.settings.raw["weatherTextSize"] = json!(0.4);
    d_t.settings.raw["weatherTextWeight"] = json!(800);
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &d_t, ep, &mut rp, "wx type switch");
    assert_eq!(s.geo_runs, 1, "a weather-typography change must re-run the geometry pass");
    assert_ne!(s.hash, prev, "a weather-typography change must change pixels");
    println!("FX31D {label} wx type          : column runs {} weather half {}", s.geo_runs, s.wx_runs);
    prev = s.hash;

    // 15. back to the base typography: the memo holds the switched key, so one re-layout.
    ep += 60_000;
    let s = step(&mut inc, &rig, &table, &base, ep, &mut rp, "back to base");
    assert_eq!(s.geo_runs, 1, "the memo holds the wx-type boxes: one re-layout back");
    assert_ne!(s.hash, prev, "returning to the base typography must change pixels back");
    println!("FX31D {label} back to base    : column runs {} weather half {} -> tour OK", s.geo_runs, s.wx_runs);
}

#[test]
fn tour_1024x600() {
    tour("1024x600");
}

#[test]
fn tour_1920x1080() {
    tour("1920x1080");
}
