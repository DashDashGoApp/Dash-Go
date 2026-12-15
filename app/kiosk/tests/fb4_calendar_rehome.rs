//! FB4 (the dev device feedback, 2026-11-26): the calendar must stay at the CURRENT week when the first
//! real data arrives after an empty boot build.
//!
//! Device evidence (owner's dev device, 1920x1080, same minute as a 1.5.26 frame): 1.5.26's current
//! week row started right under `#calhead` (y=45); native showed the bottom ~70 px of the previous
//! week first (current week from y=115). The boot build has no events, so its rows are shorter and
//! its home offset smaller; when the events arrived the grid was rebuilt with taller rows and the
//! old offset was compared with the NEW home (`|top - newHome| < 6` -> false), so the viewer was
//! "kept" at the stale, too-small offset. 1.5.26 compares with the PREVIOUS home
//! (`calendar-grid-rows.js:152-153`: `Math.abs(prevScroll - prevHomeTop) < 6`).

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::kiosk::{actions, regions, snapback, LiveScene, SceneSource};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};
use std::path::PathBuf;

const NOW: i64 = 1_795_108_800_000;

fn fixtures() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

fn ev(title: &str, start: i64) -> CalendarEvent {
    CalendarEvent { id: format!("id-{title}"), title: title.into(), desc: String::new(), location: String::new(),
        start_ms: start, end_ms: Some(start + 45 * 60_000), all_day: false, uid: format!("uid-{title}"),
        app_owner: "test-cal".into(), cal_name: "Test".into(), cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: Value::Null }
}

/// Settings like the owner's (weeksAbove 2) plus enough events per day to grow the rows.
fn with_events() -> DashboardData {
    let z = Zone::load_named("America/Chicago");
    let day = z.start_of_day_ms(NOW);
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "weeksAbove": 2, "weeksBelow": 10, "maxEventsPerCell": 6, "rowHeight": 245 });
    d.settings.weeks_above = 2;
    d.settings.weeks_below = 10;
    let mut c = EventsCache::default();
    c.version = 3;
    for k in -20..40i64 {
        for h in [6, 8, 12, 17] {
            c.events.push(ev(&format!("Item {k}-{h}"), day + k * 86_400_000 + h * 3_600_000));
        }
    }
    d.events = c;
    d
}

/// The boot build: the kiosk paints before the first snapshot lands, i.e. with DEFAULT settings
/// and no events. The snapshot then brings the owner's settings (weeks above, row sizing) — on
/// the dev device that moved the row height 212 -> 245 px and the home with it.
fn empty() -> DashboardData {
    DashboardData::default()
}

#[test]
fn data_arrival_keeps_the_grid_at_the_current_week() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; }
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");

    // boot: the empty build opens at its own home (first build, prev = None)
    let (sc_a, _) = src.build(&empty(), NOW);
    let mut regs = regions::detect_scene(&sc_a, &[]);
    snapback::restore_home(&mut regs, &sc_a, None);
    let home_a = actions::calendar_home_top(&sc_a);
    let prev = snapback::home_state(&regs, &sc_a);
    assert_eq!(prev.map(|p| p.0), Some(home_a), "the boot build sits at its home");

    // the events arrive: a rebuild with taller rows, the region offset carried over
    let (sc_b, _) = src.build(&with_events(), NOW);
    let home_b = actions::calendar_home_top(&sc_b);
    assert!((home_b - home_a).abs() >= 6.0,
        "non-vacuity: the data build must move the home (empty {home_a:.1} vs data {home_b:.1})");
    let mut regs_b = regions::detect_scene(&sc_b, &regs);
    snapback::restore_home(&mut regs_b, &sc_b, prev);
    let top = regs_b.iter().find(|g| g.name == "calendar").expect("calendar region").scroller.top();
    assert!((top - home_b).abs() <= 0.5,
        "after the data rebuild the grid must be at the NEW current week ({home_b:.1}), not the stale boot offset ({top:.1})");
}

#[test]
fn a_viewer_away_from_home_keeps_their_place_across_the_rebuild() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; }
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let (sc_a, _) = src.build(&with_events(), NOW);
    let mut regs = regions::detect_scene(&sc_a, &[]);
    snapback::restore_home(&mut regs, &sc_a, None);
    let away = actions::calendar_home_top(&sc_a) + 300.0;
    regs.iter_mut().find(|g| g.name == "calendar").unwrap().scroller.scroll_to(away, false);
    let prev = snapback::home_state(&regs, &sc_a);
    let (sc_b, _) = src.build(&with_events(), NOW);
    let mut regs_b = regions::detect_scene(&sc_b, &regs);
    snapback::restore_home(&mut regs_b, &sc_b, prev);
    let top = regs_b.iter().find(|g| g.name == "calendar").unwrap().scroller.top();
    assert!((top - away).abs() <= 0.5, "away from home the offset is kept (grid-rows.js:166): {top:.1} vs {away:.1}");
}
