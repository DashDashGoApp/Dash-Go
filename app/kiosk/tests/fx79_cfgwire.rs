#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX79 — the user's `weeksBelow` / `weatherForecastMaxDays` settings reach the LIVE dashboard
//! readers.
//!
//! Before FX79 the kiosk resolved neither: `sidebar_above` rendered the agenda at a hardcoded 3
//! weeks (`render_agenda(..., &json!(3), ...)`, 21 days) and `sections_wx::wxin` never passed
//! `weatherForecastMaxDays`, so `#wx14` fell back to the reader's 16-day default and the calendar
//! cells' weather chips were not windowed at all. 1.5.26 reads both off `CONFIG`
//! (`calendar-agenda.js:62`, `weather-now.js:64`, `calendar-grid.js:38`) and, for the weather, the
//! browser's `WX.daily` is already cut to that window by the blend (`weather-blend.js:257`) — which
//! the kiosk never runs, because it paints the server's own merge.
//!
//! Every assertion below goes through the REAL kiosk path (`DashboardBuilder::build`/`refresh`), not
//! a layout function: the wiring, the section fingerprints and the painted scene are one test.
//!
//! Asserted:
//! 1. the agenda horizon: `weeksBelow` 2 / 10 / 16 → the day blocks the list emits (14 / 70 / 112
//!    days, with events placed just inside and just outside each horizon);
//! 2. the weather window: `weatherForecastMaxDays` 3 / 16 → `#wx14` rows AND calendar weather chips
//!    over the fixture's 16-day payload;
//! 3. the fingerprint contract: each setting dirties exactly the sections that read it, and an
//!    unchanged refresh rebuilds NOTHING;
//! 4. the stock settings (10 / 16) build the pinned scene — the fixture's own events all fall inside
//!    the old 21-day horizon and its payload is exactly 16 days, which is why the fix moves no
//!    committed capture at the defaults.
use std::path::PathBuf;

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::data_from_payload;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

const VP: (f64, f64) = (1920.0, 1080.0);
const LABEL: &str = "1920x1080";
/// 2026-11-19 12:34:56 America/Chicago — the fixture payload's own pin, so the 16-day weather
/// payload (which starts 2026-11-19) begins on the pinned day and every chip lands inside the grid.
const EPOCH: i64 = 1_795_113_296_000;
const DAY: i64 = 86_400_000;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn jsonf(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// The seam + style fixtures for 1920x1080 and the captured app-shell chrome (the same derivation as
/// `tests/refresh_sections.rs` / `tests/geom_prefs.rs`).
struct Ctx {
    page: (f64, f64),
    profile: String,
    table: StyleTable,
    payload: Value,
    chrome: CalChrome,
}

fn ctx() -> Ctx {
    let table = StyleTable::load(&fix(&format!("styles_{LABEL}.json"))).expect("style table");
    let payload = jsonf(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{LABEL}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Ctx { page: VP, profile: table.profile.clone(), table, payload, chrome }
}

/// One synthetic all-day event (`FX79` fixtures carry no household data — titles are ours).
fn ev(title: &str, at_ms: i64, id: &str) -> CalendarEvent {
    CalendarEvent {
        id: id.into(), title: title.into(), desc: String::new(), location: String::new(),
        start_ms: at_ms, end_ms: None, all_day: true, uid: format!("fx79-{id}"),
        app_owner: String::new(), cal_name: "synthetic".into(), cal_color: "#888888".into(),
        cal_owner: String::new(), raw: Value::Null,
    }
}

/// The fixture payload's typed data with ONLY the event list replaced (`events` = the agenda input).
fn data_with(c: &Ctx, events: Vec<CalendarEvent>) -> DashboardData {
    let mut d = data_from_payload(&c.payload);
    d.events.events = events;
    d
}

fn fonts() -> String {
    std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory")
}

/// The kiosk's own entry point for a whole build.
fn build(c: &Ctx, data: &DashboardData) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let mut rp = Replay::new(load_faces(&fonts()));
    let seam = seam_from(data, &z, EPOCH);
    let clock = seam.clock(data.settings.clock24);
    DashboardBuilder::new().build(data, &seam, c.page, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp).scene
}

/// Painted items whose owner path's LEAF segment starts with `prefix` (the element itself, not its
/// ancestors or children).
fn leaves(sc: &Scene, prefix: &str) -> usize {
    sc.items.iter().filter(|it| it.owner.as_deref().and_then(|o| o.rsplit('>').next()).is_some_and(|l| l.starts_with(prefix))).count()
}

/// The agenda's DAY BLOCKS, counted by their distinct `.lbl` owners inside `#agendalist` — one owner
/// per block, whether the label wraps to one line or three (the block's own `div.agday` box is not a
/// counter: the style table only has a `.agday` entry for the `today` block, so only that one paints
/// a background).
fn agenda_blocks(sc: &Scene) -> usize {
    let mut v: Vec<&str> = sc.items.iter().filter_map(|it| it.owner.as_deref())
        .filter(|o| o.contains("#agendalist") && o.rsplit('>').next().is_some_and(|l| l.starts_with("div.lbl")))
        .collect();
    v.sort_unstable();
    v.dedup();
    v.len()
}

/// The agenda's event ROWS, counted by their distinct `.agtitle` run owners (one per row; the `.agev`
/// box itself paints no background, so it is not an item in the scene, and the run's owner carries the
/// event uid's `~` mark, which is why the count is over OWNERS, not leaf strings).
fn agenda_titles(sc: &Scene) -> usize {
    let mut v: Vec<&str> = sc.items.iter().filter_map(|it| it.owner.as_deref())
        .filter(|o| o.contains("#agendalist") && o.rsplit('>').next().is_some_and(|l| l.starts_with("span.agtitle")))
        .collect();
    v.sort_unstable();
    v.dedup();
    v.len()
}

/// FNV-1a over every item's content hash in paint order — the whole-scene witness `geom_prefs` uses.
fn fold(sc: &Scene) -> u64 {
    sc.items.iter().fold(1469598103934665603u64, |h, it| (h ^ it.hash).wrapping_mul(1099511628211))
}

/// 1. `weeksBelow` sets the LIVE agenda's horizon. Three events sit at today / +40 d / +100 d, so the
/// Control card's three corners (2 / 10 / 16 weeks = 14 / 70 / 112 days) each admit a different
/// number of day blocks: an empty future day is skipped (`calendar-agenda.js:71`), so a block only
/// exists when its event is inside the horizon (today's block always renders).
#[test]
fn weeks_below_sets_the_live_agenda_horizon() {
    let c = ctx();
    let evs = vec![
        ev("FX79 today", EPOCH, "today"),
        ev("FX79 in 40 days", EPOCH + 40 * DAY, "d40"),
        ev("FX79 in 100 days", EPOCH + 100 * DAY, "d100"),
    ];
    for (wb, blocks) in [(2u64, 1usize), (10, 2), (16, 3)] {
        let mut d = data_with(&c, evs.clone());
        d.settings.weeks_below = wb;
        let sc = build(&c, &d);
        assert_eq!(
            agenda_blocks(&sc), blocks,
            "weeksBelow {wb} ({} days: the +40 d event is {} and the +100 d event is {}) must emit {blocks} day block(s)",
            wb * 7,
            if wb * 7 > 40 { "inside" } else { "outside" },
            if wb * 7 > 100 { "inside" } else { "outside" },
        );
        // ...and each block carries its event row (the `.agtitle` run is the row's painted text; the
        // `.agev` box itself has no background in the style table, so it is not an item).
        assert_eq!(agenda_titles(&sc), blocks, "weeksBelow {wb}: one event row per visible block");
    }
}

/// 2. `weatherForecastMaxDays` caps BOTH weather readers over the fixture's 16-day payload: the
/// `#wx14` rows (`weather-now.js:64`) and the calendar cells' chips (the windowed daily index,
/// `data-core.js:37` over the blend-truncated `WX.daily`).
#[test]
fn weather_forecast_max_days_caps_the_live_strip_and_the_grid_chips() {
    let c = ctx();
    let mut d = data_with(&c, Vec::new()); // the chips are the WEATHER's, not an event's
    for (days, want) in [(3u64, 3usize), (16, 16)] {
        d.settings.weather_forecast_max_days = days;
        let sc = build(&c, &d);
        assert_eq!(leaves(&sc, "div.wxday"), want, "weatherForecastMaxDays {days}: #wx14 rows");
        assert_eq!(leaves(&sc, "span.wx[1]"), want, "weatherForecastMaxDays {days}: calendar weather chips");
    }
    // 0 is the 1-day minimum (FX75/Q27), never "no cap" — the same ruling the strip reader makes.
    d.settings.weather_forecast_max_days = 0;
    let sc = build(&c, &d);
    assert_eq!((leaves(&sc, "div.wxday"), leaves(&sc, "span.wx[1]")), (1, 1), "a 0 setting is ONE day");
}

/// 3. The fingerprint contract: each setting dirties exactly the sections that read it, and an
/// unchanged refresh rebuilds nothing (`dirty` empty ⇒ zero damage rects, zero layers).
#[test]
fn the_two_settings_dirty_exactly_the_sections_that_read_them() {
    let c = ctx();
    let z = Zone::load_named("America/Chicago");
    let mut rp = Replay::new(load_faces(&fonts()));
    let mut b = DashboardBuilder::new();
    let mut d = data_with(&c, vec![ev("FX79 today", EPOCH, "today"), ev("FX79 in 100 days", EPOCH + 100 * DAY, "d100")]);
    let mut run = |d: &DashboardData, b: &mut DashboardBuilder, rp: &mut Replay| -> Vec<&'static str> {
        let seam = seam_from(d, &z, EPOCH);
        let clock = seam.clock(d.settings.clock24);
        let (_, dirty) = b.refresh(d, &seam, c.page, &c.profile, &clock, &z, &c.chrome, &c.table, rp);
        let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
        v.sort_unstable();
        v
    };
    assert!(run(&d, &mut b, &mut rp).len() >= 6, "the boot refresh dirties (nearly) every section");
    assert_eq!(run(&d, &mut b, &mut rp), Vec::<&str>::new(), "no-change refresh must rebuild nothing");
    // `weeksBelow` moves the agenda's day blocks and the calendar grid's rows-below.
    d.settings.weeks_below = 16;
    assert_eq!(run(&d, &mut b, &mut rp), ["agenda", "calendar"], "weeksBelow 10 -> 16");
    assert_eq!(run(&d, &mut b, &mut rp), Vec::<&str>::new(), "and then nothing again");
    // `weatherForecastMaxDays` moves the strip rows (weather) and the chips (calendar).
    d.settings.weather_forecast_max_days = 3;
    assert_eq!(run(&d, &mut b, &mut rp), ["calendar", "weather"], "weatherForecastMaxDays 16 -> 3");
    assert_eq!(run(&d, &mut b, &mut rp), Vec::<&str>::new());
    d.settings.weather_forecast_max_days = 16;
    assert_eq!(run(&d, &mut b, &mut rp), ["calendar", "weather"], "and back up to 16");
    d.settings.weeks_below = 10;
    assert_eq!(run(&d, &mut b, &mut rp), ["agenda", "calendar"], "weeksBelow back to the 10-week default");
}

/// 4. The stock settings build the pinned scene: the fixture payload's own events end at day 18 (so
/// the old 21-day horizon showed all of them) and its weather payload is exactly 16 days (so the
/// reader's 16-day default already capped it). Measured at base `dc42f4e`; a move here means the
/// defaults changed what the dashboard paints.
#[test]
fn the_stock_settings_still_build_the_pinned_scene() {
    let c = ctx();
    let d = data_from_payload(&c.payload);
    assert_eq!((d.settings.weeks_below, d.settings.weather_forecast_max_days), (10, 16), "the shipped defaults");
    let sc = build(&c, &d);
    let (blocks, rows, chips) = (agenda_blocks(&sc), leaves(&sc, "div.wxday"), leaves(&sc, "span.wx[1]"));
    eprintln!("stock build: items {} fold {:016x} blocks {blocks} wxday {rows} chips {chips}", sc.items.len(), fold(&sc));
    assert_eq!(sc.items.len(), 395, "the stock 1920x1080 build's item count, measured at base dc42f4e");
    // OT5-1 (D52 base flip): the stock 1920x1080 dashboard fold moved with the Balanced paint set
    // (0x510b_e636_25ba_085b -> 0xde78_ea50_b145_62c2). Item count, agenda blocks, strip rows and
    // chips are unchanged (395 / 1 / 16 / 16), so this is a paint-only move.
    // OT10: the Balanced `#snapback` halo moves that one box item's paint (bbox to the blur reach)
    // — 0xde78_ea50_b145_62c2 -> 0xde78_ea50_b145_62c2, item count and the strip/agenda counts unchanged.
    // Soak fixround P1 (2026-12-08): the hum-row text fix (scene_build/weather.rs now_text exact
    // `sub` selector) moves this Balanced fold too — confined by construction (the only content
    // change is the hum-row text) and by the unchanged 395-item count asserted above; the
    // per-item delta evidence lives in tests/geom_prefs.rs. 0xde78_ea50_b145_62c2 -> 0xb5e5_1659_1cd9_dbbc.
    assert_eq!(fold(&sc), 0xb5e5_1659_1cd9_dbbc, "the stock 1920x1080 build's whole-scene fold (Balanced paint)");
    // The payload carries no typed events (its `events` are V3 chips, not `data.events`), so the stock
    // agenda is today's empty block — the horizon cannot move it — and the strip is the 16-day payload
    // under the 16-day default, i.e. the same 16 rows and 16 chips the reader's old fallback showed.
    assert_eq!((blocks, rows, chips), (1, 16, 16), "the stock build's agenda / strip / chip counts");
}
