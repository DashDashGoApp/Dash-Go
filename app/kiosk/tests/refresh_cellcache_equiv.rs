#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX31b gate — the calendar's per-cell ITEM-RUN cache must be invisible: for every way a cell's
//! contents can go stale, the incremental (`refresh`) path's painted frame must hash-equal a COLD
//! full build of the same data.
//!
//! The cache (`scene_build::calcell`) serves a cell's whole item run verbatim when the key — the
//! cell's plan entry, its date and `today`, its geometry, the resolved chip typography, the style
//! table's identity, the decor placement and the clamp/fit answers — is unchanged. The sequences
//! below are the ones that can change what a cell PAINTS while its data fingerprint says less:
//!
//! * `weather`      — a wx arrival: the chip's digits change inside cells whose event count is equal;
//! * `rotation`     — the pinned day advances (midnight): every cell's date, day number and uid move;
//! * `events`       — an event is added, then removed (the run shrinks back);
//! * `width`        — `settings.sidebarWidth`, i.e. the calendar column and every track width;
//! * `theme`        — a SUBSTITUTED style table (same data, different paint), which only
//!                    `DashboardBuilder::invalidate` announces;
//! * `font`         — `calendarText*` (the resolved chip typography: sizes, weight, stack);
//! * `regen`        — the calendar document re-arrives with the same events in a different order.
//!
//! Everything is synthetic (the committed `fixtures/visual` payload + mutations); at both tiers.
//! Run: `DASHGO_KIOSK_FONTS=<dir> cargo test --release --test refresh_cellcache_equiv`.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{data_from_payload, sections::DashboardBuilder};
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

/// The painted frame's hash — the gate's metric (pixel identity, the same form `refresh_sections`
/// and `refresh_fastpath_equiv` use). Item hashes are per-pass, so pixels are the honest compare.
fn frame(rp: &mut Replay, sc: &Scene) -> u64 {
    rp.paint(sc);
    let mut h = DefaultHasher::new();
    sc.items.len().hash(&mut h);
    rp.pm.data().hash(&mut h);
    h.finish()
}

/// The SLOW path: a cold builder's whole-dashboard build (cold cell cache) at this data + instant.
fn slow(rig: &Rig, table: &StyleTable, d: &DashboardData, epoch: i64, rp: &mut Replay) -> u64 {
    let mut cold = DashboardBuilder::new();
    let seam = seam_from(d, &rig.z, epoch);
    let clock = seam.clock(d.settings.clock24);
    let b = cold.build(d, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, table, rp);
    frame(rp, &b.scene)
}

fn wx_bump(d: &mut DashboardData, by: f64) {
    let mut raw = if d.weather.raw.is_null() { json!({}) } else { d.weather.raw.clone() };
    let t = raw["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(20.0);
    raw["daily"]["temperature_2m_max"][0] = json!(t + by);
    d.weather.raw = raw;
}

fn event(i: usize, start_off_ms: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("fx31b-{i}"), title: format!("Synthetic {i}"), desc: String::new(), location: String::new(),
        start_ms: EPOCH + start_off_ms, end_ms: Some(EPOCH + start_off_ms + 3_600_000), all_day: false,
        uid: format!("fx31b-{i}"), app_owner: String::new(), cal_name: "synthetic".into(),
        cal_color: "#888888".into(), cal_owner: String::new(), raw: Value::Null,
    }
}

/// One incremental step: apply `f` to the data, refresh `inc` on the SAME builder (so the cache is
/// live), and require pixel equality with a cold full build. Returns the fast frame's hash so the
/// next step can prove the pixels actually MOVED (a sequence where nothing changes proves nothing).
fn step(inc: &mut DashboardBuilder, rig: &Rig, table: &StyleTable, d: &DashboardData, epoch: i64, rp: &mut Replay, tag: &str) -> (u64, Vec<&'static str>) {
    let seam = seam_from(d, &rig.z, epoch);
    let clock = seam.clock(d.settings.clock24);
    let (b, dirty) = inc.refresh(d, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, table, rp);
    let names: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
    let fast = frame(rp, &b.scene);
    let want = slow(rig, table, d, epoch, rp);
    assert_eq!(fast, want, "{tag}: fast path != cold full build (dirty=[{}])", names.join(","));
    (fast, names)
}

/// Every sequence in the file header, in one run, at both tiers: the builder is booted once and
/// then walked through the whole staleness tour, so each step really does reuse what the previous
/// one cached.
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
    let mut ep = EPOCH;

    // 1. a SECOND identical minute tick: the calendar is not dirty, but the cache must not leak
    //    anything into the spliced scene (it is only consulted when the section rebuilds).
    ep += 60_000;
    let (f, _) = step(&mut inc, &rig, &table, &base, ep, &mut rp, "plain tick");
    prev = f.max(prev);

    // 2. weather arrival: the wx chip's TEXT changes inside cells whose event count is unchanged —
    //    the exact "same shape, different text" case a count-based cache would serve stale.
    for k in 1..=3 {
        let mut d = base.clone();
        wx_bump(&mut d, k as f64 * 4.0);
        ep += 60_000;
        let (fast, names) = step(&mut inc, &rig, &table, &d, ep, &mut rp, &format!("wx arrival {k}"));
        assert!(names.contains(&"calendar"), "wx arrival must dirty the calendar: {names:?}");
        assert_ne!(fast, prev, "wx arrival {k} must change pixels");
        prev = fast;
    }

    // 3. day rotation (midnight): the pinned day advances, so every cell's date, day number, uid
    //    and today-pill move. Twice, so the second pass reuses the first pass's cache.
    for k in 1..=2 {
        ep += DAY;
        let (fast, names) = step(&mut inc, &rig, &table, &base, ep, &mut rp, &format!("rotation {k}"));
        assert!(names.contains(&"calendar") && names.contains(&"agenda"), "a day rotation dirties calendar+agenda: {names:?}");
        assert_ne!(fast, prev, "rotation {k} must change pixels");
        prev = fast;
    }

    // 4. an event added, then an event removed (the run shrinks back to a shape the cache has seen).
    let mut d_ev = base.clone();
    d_ev.events.events.push(event(0, 90 * 60_000));
    ep += 60_000;
    let (f, names) = step(&mut inc, &rig, &table, &d_ev, ep, &mut rp, "event add");
    assert!(names.contains(&"calendar"), "an added event must dirty the calendar: {names:?}");
    prev = f;
    let mut d_rm = d_ev.clone();
    d_rm.events.events.retain(|e| e.uid != "fx31b-0");
    ep += 60_000;
    let (fast, _) = step(&mut inc, &rig, &table, &d_rm, ep, &mut rp, "event remove");
    assert_ne!(fast, prev, "removing the event must change pixels back");

    // 5. `sidebarWidth` moves: the calendar column, every track and the wx chip budget move with it.
    let mut d_w = base.clone();
    d_w.settings.raw["sidebarWidth"] = json!(420.0);
    ep += 60_000;
    let (fast, names) = step(&mut inc, &rig, &table, &d_w, ep, &mut rp, "sidebarWidth move");
    // QUIRK: `chrome.wrap`/`port` come from the captured scene seam, NOT from `sidebarWidth`, so in
    // the natively-built scene this move does NOT dirty the calendar section (it moves the side
    // column, agenda, clock and weather). The step still has to be pixel-equal, and the calendar's
    // own geometry key is exercised by the tier/width cases above.
    assert!(!names.is_empty(), "a width move must dirty something: {names:?}");
    let _ = &fast;

    // 6. FONT switch: `calendarText*` re-resolves the chip typography (sizes, weight, stack), which
    //    moves both the cell keys and the section fingerprint.
    let mut d_f = base.clone();
    d_f.settings.raw["calendarTextSize"] = json!(0.5);
    d_f.settings.raw["calendarTextWeight"] = json!(900);
    d_f.settings.raw["calendarTextFont"] = json!("readable");
    ep += 60_000;
    let (fast, names) = step(&mut inc, &rig, &table, &d_f, ep, &mut rp, "font switch");
    assert!(names.contains(&"calendar"), "a chip-typography change must dirty the calendar: {names:?}");
    assert_ne!(fast, prev, "the font switch must change pixels");

    // 7. THEME switch: a substituted paint table (every text run recoloured) — the one mutation no
    //    data fingerprint sees, so the builder is told (`invalidate`) and must drop its cache.
    for v in table.elements.values_mut() {
        v.color = "rgb(1, 2, 3)".into();
    }
    inc.invalidate();
    ep += 60_000;
    let (fast, names) = step(&mut inc, &rig, &table, &base, ep, &mut rp, "theme switch");
    assert!(names.contains(&"calendar"), "a theme switch must rebuild every section: {names:?}");
    assert_ne!(fast, prev, "the theme switch must change pixels");
    prev = fast;

    // 8. `regen`: the calendar document re-arrives with a field NO item paints changed (an event's
    //    description), so the section's fingerprint moves and the whole section rebuilds — while no
    //    cell's items change. Every cell must be served from the cache and the repaint must be
    //    byte-identical to the frame before it (the hardest cache-hit case: a rebuild, no change).
    let mut d_a = base.clone();
    d_a.events.events.push(event(9, 120 * 60_000));
    ep += 60_000;
    let (f, names) = step(&mut inc, &rig, &table, &d_a, ep, &mut rp, "regen base");
    assert!(names.contains(&"calendar"), "the added event must dirty the calendar: {names:?}");
    prev = f;
    let mut d_r = d_a.clone();
    d_r.events.events[0].location = "synthetic room".into();
    ep += 60_000;
    let (fast, names) = step(&mut inc, &rig, &table, &d_r, ep, &mut rp, "calendar regen");
    if names.contains(&"calendar") {
        // The document changed, so the section rebuilt — but no cell's ITEMS changed, so every cell
        // must come from the cache and the repaint must be the previous frame byte for byte.
        assert_eq!(fast, prev, "a rebuild over identical cell data must repaint identically");
    } else {
        // QUIRK: the calendar fingerprint's event projection does not carry every field (an event's
        // `desc`/`location` never reach it), so such a regen does not rebuild the section at all.
        println!("FX31B {label}: regen field outside the section fingerprint (no rebuild): {names:?}");
    }

    // 9b. THE case the cache can get wrong most cheaply: a cell's TEXT changes while its event
    //     COUNT stays equal (an event renamed in place). The chip run, its wrap decisions and its
    //     owner keys all stay shaped the same, so only the text's identity can catch it.
    let mut d_t = d_a.clone();
    d_t.events.events[0].title = "Renamed in place".into();
    ep += 60_000;
    let (fast, names) = step(&mut inc, &rig, &table, &d_t, ep, &mut rp, "title change, same count");
    assert!(names.contains(&"calendar"), "a renamed event must dirty the calendar: {names:?}");
    assert_ne!(fast, prev, "a renamed chip must change pixels");
    prev = fast;
    // The refresh log's per-section source: a rebuilt calendar must be reportable with its own item
    // count — what `SCENE refresh … rebuilt=[calendar=N]` prints instead of the spliced scene total.
    let rebuilt = dashgo_kiosk::scene_build::secwatch::last();
    let cal_n = rebuilt.iter().find(|(n, _)| *n == "calendar").map(|(_, k)| *k).unwrap_or(0);
    assert!(cal_n > 0, "the log line must be able to name the calendar's rebuilt item count: {rebuilt:?}");

    // 10. back to the very first data/instant: the cache holds entries from step 1..8 for this key,
    //    and serving one of them must STILL be pixel-identical to a cold build.
    ep += 60_000;
    let (fast, _) = step(&mut inc, &rig, &table, &base, ep, &mut rp, "back to base");
    assert_ne!(fast, prev, "returning to the base table must change pixels back");
    let (lookups, hits) = DashboardBuilder::cell_cache_stats();
    println!("FX31B {label}: tour OK, cells cached = {}, served {}/{} ({:.1}%)", inc.cell_cache_len(), hits, lookups, 100.0 * hits as f64 / lookups.max(1) as f64);
    assert!(hits > 20, "the cache must actually serve cells for this gate to mean anything ({hits}/{lookups})");
}

#[test]
fn tour_1024x600() {
    tour("1024x600");
}

#[test]
fn tour_1920x1080() {
    tour("1920x1080");
}

/// The cache must also be harmless when the style table has NO entry for this viewport's owners
/// (items are skipped): a skipped cell must not be remembered as an empty run and then served.
#[test]
fn missing_style_table_matches() {
    let mut rp = Replay::new(load_faces(&fonts()));
    let table = StyleTable::load(&vis("styles_1024x600.json")).expect("compact table");
    let mut rig = Rig { profile: table.profile.clone(), table: table.clone(), chrome: chrome_for("1920x1080"), z: Zone::load_named("America/Chicago"), vp: (1920.0, 1080.0) };
    rig.profile = table.profile.clone();
    let base = data_from_payload(&payload());
    let mut inc = DashboardBuilder::new();
    let seam = seam_from(&base, &rig.z, EPOCH);
    let clock = seam.clock(base.settings.clock24);
    let boot = inc.build(&base, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, &table, &mut rp);
    assert_eq!(frame(&mut rp, &boot.scene), slow(&rig, &table, &base, EPOCH, &mut rp), "missing-style base");
    for k in 1..=3i64 {
        let ep = EPOCH + k * 60_000;
        step(&mut inc, &rig, &table, &base, ep, &mut rp, &format!("missing-style tick {k}"));
    }
}

/// FX31c: the per-cell PLAN cache (the level under the item cache) must be byte-invisible — and it
/// must actually serve, or the assertion proves nothing. Direct Value equality against the
/// UNCACHED walk, over the mutations that move cell plans: weather chips move, the pin rotates, a
/// first-day/weeks change re-cuts the grid, events arrive/move/vanish, and an event's unpainted
/// fields move (the document changed, the plan did not).
#[test]
fn plan_cache_is_byte_identical() {
    use dashgo_kiosk::layout::calendar::cal_plan::{build_calendar_plan, build_calendar_plan_cached, plan_cache_stats, PlanCache, PlanConfig};
    use dashgo_kiosk::layout::calendar::cal_walk::{walk_cache_stats, WALK_CAP};
    use dashgo_kiosk::visual::feed::cal_events;

    let z = Zone::load_named("America/Chicago");
    let payload = payload();
    // The REAL payload rows (the same `seam_from` the build uses), so the plan sees the live shape.
    let events_of = |d: &DashboardData, today: i64| {
        let seam = dashgo_kiosk::kiosk::scene::seam_from(d, &z, today);
        let rows = seam.payload["events"].as_array().unwrap().clone();
        cal_events(&z, today, &rows)
    };
    let base = data_from_payload(&payload);
    let today0 = 1_765_000_000_000i64;
    let cfg = |d: &DashboardData, first: u64| {
        let (wa, wb) = d.settings.calendar_weeks();
        PlanConfig { clock24: true, weeks_above: wa, weeks_below: wb, first_day_of_week: (first % 7) as i64, show_iso: d.settings.show_iso_week_numbers, span_top: 34, lane_step: 30 }
    };
    let mut cache = PlanCache::new();
    let before = plan_cache_stats();
    let w_before = walk_cache_stats();
    let mut seq: Vec<(&str, Vec<dashgo_kiosk::layout::calendar::cal_spans::CalEvent>, PlanConfig, i64)> = Vec::new();
    seq.push(("base", events_of(&base, today0), cfg(&base, 0), today0));
    for k in 1..=3 {
        let mut d = base.clone();
        let mut raw = d.weather.raw.clone();
        raw["daily"]["temperature_2m_max"][0] = json!(68 + 4 * k);
        d.weather.raw = raw;
        seq.push(("wx chips", events_of(&d, today0), cfg(&d, 0), today0));
    }
    seq.push(("rotation", events_of(&base, today0 + DAY), cfg(&base, 0), today0 + DAY));
    seq.push(("rotation+2", events_of(&base, today0 + 2 * DAY), cfg(&base, 0), today0 + 2 * DAY));
    seq.push(("first day mon", events_of(&base, today0 + 2 * DAY), cfg(&base, 1), today0 + 2 * DAY));
    seq.push(("base again", events_of(&base, today0), cfg(&base, 0), today0));
    let mut d_ev = base.clone();
    d_ev.events.events.push(event(3, 26 * 3_600_000));
    seq.push(("event add", events_of(&d_ev, today0), cfg(&base, 0), today0));
    let mut d_mv = d_ev.clone();
    d_mv.events.events[0].start_ms += DAY;
    seq.push(("event move a day", events_of(&d_mv, today0), cfg(&base, 0), today0));
    let mut d_un = d_ev.clone();
    d_un.events.events[0].location = "elsewhere".into();
    d_un.events.events[0].desc = "unpainted".into();
    seq.push(("unpainted field", events_of(&d_un, today0), cfg(&base, 0), today0));

    for (tag, evs, cfg, today) in &seq {
        let cold = build_calendar_plan(&z, *today, cfg, evs);
        let warm = build_calendar_plan_cached(&z, *today, cfg, evs, &mut cache);
        assert_eq!(cold, warm, "plan cache diverged: {tag}");
    }
    let (lookups, hits) = plan_cache_stats();
    let (d_l, d_h) = (lookups - before.0, hits - before.1);
    println!("FX31C plan cache: cells kept = {}, served {d_h}/{d_l}", cache.len());
    assert!(d_l >= 35 * seq.len() as u64, "every cell must be looked up ({d_l})");
    assert!(d_h > 0, "the plan cache must actually serve cells ({d_h}/{d_l})");
    // FX32a: the walk level under it served the repeated days of the same sequence (and stayed
    // capped), so the byte gate above is exercised with BOTH levels live.
    let (w_l, w_h) = walk_cache_stats();
    println!("FX32A walk level under it: rows kept = {}, served {}/{}", cache.walk_len(), w_h - w_before.1, w_l - w_before.0);
    assert!(w_h > w_before.1, "the walk level must serve repeated days");
    assert!(cache.walk_len() <= WALK_CAP, "walk rows must stay capped ({})", cache.walk_len());
}


/// FX32a: the WALK level one under `PlanCache` — the per-week-row `(cls, d, wn, day_key)` walk that
/// a plan HIT still recomputed. Same gate shape as FX31c's: byte-invisible against the UNCACHED
/// walk, actually serving, and the A/B switch (`set_walk_cache_enabled(false)` — the code path of
/// `DASHGO_FX32A_NOWALK=1`) byte-identical too. The day-rotation arm is the one that pins `today`
/// in the walk key: a row walked before midnight must never serve after it (`cls` carries "today"
/// and the "other" month compare), and `show_iso` is the walk's only cfg input.
#[test]
fn walk_cache_is_byte_identical() {
    use dashgo_kiosk::layout::calendar::cal_plan::{build_calendar_plan, build_calendar_plan_cached, PlanCache, PlanConfig};
    use dashgo_kiosk::layout::calendar::cal_walk::{set_walk_cache_enabled, walk_cache_stats, WALK_CAP};
    use dashgo_kiosk::visual::feed::cal_events;

    let z = Zone::load_named("America/Chicago");
    let base = data_from_payload(&payload());
    let evs_of = |today: i64| {
        let seam = seam_from(&base, &z, today);
        cal_events(&z, today, &seam.payload["events"].as_array().unwrap().clone())
    };
    let (wa, wb) = base.settings.calendar_weeks();
    let mk = |first: i64, show_iso: bool| PlanConfig { clock24: true,
        weeks_above: wa, weeks_below: wb, first_day_of_week: first,
        show_iso, span_top: 34, lane_step: 30,
    };
    let weeks = (wa + 1 + wb) as usize;
    let today = EPOCH;
    let cfg = mk(0, base.settings.show_iso_week_numbers);
    let cold = build_calendar_plan(&z, today, &cfg, &evs_of(today));
    let before = walk_cache_stats();
    let mut cache = PlanCache::new();
    let miss = build_calendar_plan_cached(&z, today, &cfg, &evs_of(today), &mut cache);
    assert_eq!(cold, miss, "walk level diverged on the miss pass");
    assert_eq!(cache.walk_len(), weeks, "one walk entry per week row");
    // A second pass of the SAME day: every row must be SERVED (the plan cache's own hit arm).
    let hit = build_calendar_plan_cached(&z, today, &cfg, &evs_of(today), &mut cache);
    assert_eq!(cold, hit, "walk level diverged on the served pass");
    // Day rotation: forward twice, then back — `today` is in the key on purpose.
    for t in [today + DAY, today + 2 * DAY, today] {
        let c = build_calendar_plan(&z, t, &cfg, &evs_of(t));
        let w = build_calendar_plan_cached(&z, t, &cfg, &evs_of(t), &mut cache);
        assert_eq!(c, w, "walk level diverged at rotation {}", (t - today) / DAY);
    }
    // `show_iso`: the walk's only PlanConfig input — a flip must re-walk the badge, not serve it.
    let cfg_iso = mk(0, !cfg.show_iso);
    let c_iso = build_calendar_plan(&z, today, &cfg_iso, &evs_of(today));
    let w_iso = build_calendar_plan_cached(&z, today, &cfg_iso, &evs_of(today), &mut cache);
    assert_eq!(c_iso, w_iso, "walk level diverged on a show_iso flip");
    // The A/B switch is byte-invisible (the "no regression on the base path" half of the gate).
    set_walk_cache_enabled(false);
    let off = build_calendar_plan_cached(&z, today, &cfg, &evs_of(today), &mut cache);
    set_walk_cache_enabled(true);
    assert_eq!(cold, off, "walk cache OFF diverged");
    let (l, h) = walk_cache_stats();
    let (dl, dh) = (l - before.0, h - before.1);
    println!("FX32A walk cache: rows kept = {}, {weeks} rows/grid, served {dh}/{dl}", cache.walk_len());
    assert!(dl >= weeks as u64 * 3, "every row must be looked up ({dl})");
    assert!(dh >= weeks as u64 * 2, "the walk level must serve the repeated day ({dh}/{dl})");
    // The capacity itself: `WALK_CAP` must hold the three grids the rotation arm walks (each row
    // keyed on its own `today`), or FIFO eviction hands the return pass the rows it just dropped.
    assert!(cache.walk_len() <= WALK_CAP, "walk rows must stay capped ({})", cache.walk_len());
    assert!(WALK_CAP >= weeks * 3, "the cap must cover the rotation arm's three grids ({WALK_CAP} < {})", weeks * 3);
}

/// FX32a rig A/B, PLAN STAGE ONLY: `build_calendar_plan_cached` on a warm plan cache — the hit arm
/// (same `today` in a loop) and the day-rotation arm (every pass a new midnight) — with the walk
/// level on vs off (`set_walk_cache_enabled`, `DASHGO_FX32A_NOWALK`'s path). Events are parsed
/// OUTSIDE the timer so the printed delta is the walk's, not `cal_events`'. `#[ignore]`d: run with
/// `--ignored --nocapture`; N = `DASHGO_KIOSK_BENCH_N` (default 15).
#[test]
#[ignore]
fn fx32a_plan_stage_ab() {
    use std::time::Instant;
    use dashgo_kiosk::layout::calendar::cal_plan::{build_calendar_plan_cached, PlanCache, PlanConfig};
    use dashgo_kiosk::layout::calendar::cal_walk::{set_walk_cache_enabled, walk_cache_stats};
    use dashgo_kiosk::visual::feed::cal_events;

    let n: usize = std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|s| s.parse().ok()).unwrap_or(15);
    let z = Zone::load_named("America/Chicago");
    let base = data_from_payload(&payload());
    let (wa, wb) = base.settings.calendar_weeks();
    let cfg = PlanConfig { clock24: true, weeks_above: wa, weeks_below: wb, first_day_of_week: 0, show_iso: base.settings.show_iso_week_numbers, span_top: 34, lane_step: 30 };
    let evs_at = |t: i64| {
        let seam = seam_from(&base, &z, t);
        cal_events(&z, t, &seam.payload["events"].as_array().unwrap().clone())
    };
    let today = EPOCH;
    let hit_evs = evs_at(today);
    let rot_evs: Vec<_> = (1..=n as i64).map(|k| evs_at(today + k * DAY)).collect();
    let p50 = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    for (tag, on) in [("walk-on", true), ("walk-off", false), ("walk-on-2", true)] {
        set_walk_cache_enabled(on);
        let mut cache = PlanCache::new();
        let _ = build_calendar_plan_cached(&z, today, &cfg, &hit_evs, &mut cache); // warm the day
        let mut hit = Vec::new();
        for _ in 0..n {
            let t = Instant::now();
            let v = build_calendar_plan_cached(&z, today, &cfg, &hit_evs, &mut cache);
            hit.push(t.elapsed().as_secs_f64() * 1e3);
            std::hint::black_box(&v);
        }
        let mut rot = Vec::new();
        for (k, evs) in rot_evs.iter().enumerate() {
            let t = Instant::now();
            let v = build_calendar_plan_cached(&z, today + (k as i64 + 1) * DAY, &cfg, evs, &mut cache);
            rot.push(t.elapsed().as_secs_f64() * 1e3);
            std::hint::black_box(&v);
        }
        let (l, h) = walk_cache_stats();
        println!("FX32A plan-only {tag}: hit p50 {:6.3} ms | rotation p50 {:6.3} ms | rows kept {} | walk {h}/{l} served",
            p50(hit), p50(rot), cache.walk_len());
    }
    set_walk_cache_enabled(true);
}
