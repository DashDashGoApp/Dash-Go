//! FX113 — a crowded day shortens titles before it hides events (owner rule, 2.1.2), painted
//! through `LiveScene`: nothing overlaps or leaves the cell, and every shown event stays tappable.
use std::collections::BTreeSet;

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::scene_build::evuid::uid_of;
use dashgo_kiosk::scene_build::{item_clips, text_run_boxes};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};

const TITLES: [&str; 8] = [
    "Parent teacher conference at the elementary school", "Dentist", "Soccer practice at the north field complex",
    "Pick up grandma from the regional airport", "Library books due back this afternoon", "Piano lesson with Mrs. Anderson downtown",
    "Grocery pickup window at the corner market", "Neighborhood association meeting in the clubhouse",
];

struct Day { shown: usize, more: String, lines: Vec<usize>, texts: Vec<String> }

fn day(vp: (u32, u32), n: usize, row_height: u32, timed: bool) -> Day {
    std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let z = Zone::load_named("America/Chicago");
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 0, 0, false);
    let d0 = z.start_of_day_ms(now);
    let mut d = DashboardData::default();
    d.settings = Settings::from_value(&json!({ "timezone": "America/Chicago", "clock24": false, "profile": "balanced", "weeksAbove": 0, "weeksBelow": 2, "rowHeight": row_height, "showSeconds": false }));
    d.events = EventsCache::default();
    d.events.version = 11;
    d.events.events = (0..n).map(|i| {
        let start = if timed { d0 + (8 + i as i64) * 3_600_000 } else { d0 };
        CalendarEvent {
            id: format!("{i}"), title: TITLES[i].into(), desc: String::new(), location: String::new(), start_ms: start,
            end_ms: Some(start + if timed { 1_800_000 } else { 86_400_000 }), all_day: !timed, uid: format!("u{i}"), app_owner: String::new(),
            cal_name: "Test".into(), cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: Value::Null,
        }
    }).collect();
    let mut src = LiveScene::load(vp, &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene source");
    let (sc, _) = src.build(&d, now);
    let at = format!("{vp:?} n={n} rowHeight={row_height} timed={timed}");
    let runs: Vec<_> = text_run_boxes(&sc).into_iter().filter(|(o, _, _)| o.contains("div.evlist")).collect();
    let titles: Vec<_> = runs.iter().filter(|(o, _, _)| o.contains("span.etitle")).collect();
    let uids: BTreeSet<String> = titles.iter().map(|(o, _, _)| uid_of(o).expect("a shown event is tappable")).collect();
    let more = runs.iter().find(|(o, _, _)| o.contains("div.more")).map(|(_, t, _)| t.clone()).unwrap_or_default();
    // The cell: the list's own box ends 4 px above the row line.
    let cell = dashgo_kiosk::scene_build::box_items(&sc).into_iter().find(|(o, _)| o.rsplit('>').next().is_some_and(|l| l.starts_with("div.daycell.today"))).expect("today's cell").1;
    for (_, t, r) in &runs {
        assert!(r[1] + r[3] <= cell[1] + cell[3] - 1.0, "{at}: {t:?} leaves the cell: {r:?} in {cell:?}");
        assert!(r[0] + r[2] <= cell[0] + cell[2] + 1.0, "{at}: {t:?} is wider than the cell");
    }
    let mut ys: Vec<(f32, f32)> = titles.iter().map(|(_, _, r)| (r[1], r[3])).collect();
    ys.sort_by(|a, b| a.0.total_cmp(&b.0));
    for w in ys.windows(2) { assert!(w[1].0 - w[0].0 >= w[0].1 * 0.7, "{at}: titles overlap: {w:?}"); }
    assert!(!item_clips(&sc).is_empty());
    Day {
        shown: uids.len(), more,
        lines: uids.iter().map(|u| titles.iter().filter(|(o, _, _)| uid_of(o).as_deref() == Some(u)).count()).collect(),
        texts: titles.iter().map(|(_, t, _)| t.clone()).collect(),
    }
}

#[test]
fn titles_give_way_before_events_do() {
    // Room for everything: two-line titles stay.
    let d = day((1920, 1080), 2, 240, false);
    assert_eq!((d.shown, d.more.as_str(), d.lines.as_slice()), (2, "", &[2, 1][..]));
    // Six long titles used to show three and "+3 more"; now all six show.
    let d = day((1920, 1080), 6, 240, false);
    assert_eq!((d.shown, d.more.as_str()), (6, ""), "{:?}", d.texts);
    assert!(d.texts.iter().any(|t| t.ends_with('\u{2026}')), "a cut title says so: {:?}", d.texts);
    // A mild overflow keeps the earlier titles whole.
    let d = day((1920, 1080), 5, 240, false);
    assert_eq!((d.shown, d.more.as_str(), d.lines[0], d.lines[4]), (5, "", 2, 1), "{:?}", d.texts);
    // Too many for one line each: hide only what cannot fit.
    let d = day((1920, 1080), 8, 240, false);
    assert_eq!(d.shown + d.more.trim_start_matches('+').trim_end_matches(" more").parse::<usize>().unwrap(), 8);
    assert!(d.shown >= 5 && d.lines.iter().all(|l| *l == 1), "{} shown, {:?}", d.shown, d.lines);
    for vp in [(1920, 1080), (1366, 768), (1024, 600)] {
        for n in 1..=8 {
            for timed in [false, true] {
                let d = day(vp, n, 210, timed);
                let hidden = d.more.trim_start_matches('+').trim_end_matches(" more").parse::<usize>().unwrap_or(0);
                assert_eq!(d.shown + hidden, n, "{vp:?} n={n} timed={timed}: every event is shown or counted");
            }
        }
    }
}
