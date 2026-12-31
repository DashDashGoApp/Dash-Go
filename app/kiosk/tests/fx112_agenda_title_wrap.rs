//! FX112 — an agenda title is drawn with exactly the lines its row was sized for. The row height was
//! counted at one width and the text wrapped again at a narrower one, so titles in a 12 px window
//! (and every title past two lines) printed over the next event. Swept through `LiveScene`.
use std::collections::BTreeMap;

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::scene_build::evuid::uid_of;
use dashgo_kiosk::scene_build::text_run_boxes;
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};

const TITLE: &str = "Sam OFF WORK for holiday dinner with grandparents at the community center downtown";

fn data(clock24: bool, size: f64) -> (DashboardData, i64) {
    let z = Zone::load_named("America/Chicago");
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 0, 0, false);
    let day = z.start_of_day_ms(now);
    let mut d = DashboardData::default();
    d.settings = Settings::from_value(&json!({ "timezone": "America/Chicago", "clock24": clock24, "profile": "balanced", "calendarTextSize": size, "showSeconds": false }));
    d.events = EventsCache::default();
    d.events.version = 11;
    let mut titles: Vec<String> = (4..=TITLE.len()).map(|n| TITLE[..n].trim_end().to_string()).collect();
    titles.dedup();
    titles.push("Pneumonoultramicroscopicsilicovolcanoconiosisawarenessday".into());
    d.events.events = titles.into_iter().enumerate().map(|(i, title)| CalendarEvent {
        id: format!("{i}"), title, desc: String::new(), location: String::new(), start_ms: day, end_ms: Some(day + 86_400_000),
        all_day: true, uid: format!("u{i:03}"), app_owner: String::new(), cal_name: "Test".into(), cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(), raw: Value::Null,
    }).collect();
    (d, now)
}

#[test]
fn no_title_length_prints_over_the_next_event() {
    std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut bad: Vec<String> = Vec::new();
    for (vp, clock24, size) in [(1920, 1080), (1366, 768), (1280, 720), (1024, 600)].into_iter()
        .flat_map(|vp| [(vp, true, 0.0), (vp, false, -1.0), (vp, false, 0.0), (vp, false, 1.0)]) {
        let mut src = LiveScene::load(vp, &fixtures).expect("live scene source");
        let (d, now) = data(clock24, size);
        let (sc, _) = src.build(&d, now);
        let at = format!("{}x{} clock24={clock24} size={size}", vp.0, vp.1);
        // uid -> its painted title lines, top to bottom
        let mut rows: BTreeMap<String, Vec<(String, [f32; 4])>> = BTreeMap::new();
        for (o, t, r) in text_run_boxes(&sc) {
            if o.contains("#agendalist") && o.contains("span.agtitle") {
                rows.entry(uid_of(&o).expect("event mark")).or_default().push((t, r));
            }
        }
        assert_eq!(rows.len(), d.events.events.len(), "{at}: every event has a painted title");
        assert!(rows.values().any(|l| l.len() == 1) && rows.values().any(|l| l.len() == 2), "{at}: the sweep must cover both row heights");
        let mut ordered: Vec<&Vec<(String, [f32; 4])>> = rows.values().collect();
        ordered.sort_by(|a, b| a[0].1[1].total_cmp(&b[0].1[1]));
        for l in &ordered {
            if l.len() > 2 { bad.push(format!("{at}: {} lines for {:?}", l.len(), l[0].0)); }
            for (t, r) in *l {
                if r[0] + r[2] > vp.0 as f32 - 2.0 { bad.push(format!("{at}: {t:?} runs off the screen at {}", r[0] + r[2])); }
            }
        }
        for w in ordered.windows(2) {
            let (last, next) = (w[0].last().unwrap(), &w[1][0]);
            let pitch = next.1[1] - last.1[1];
            if pitch < last.1[3] * 0.75 { bad.push(format!("{at}: {:?} prints over {:?} ({pitch} px apart)", last.0, next.0)); }
        }
        // Nothing is lost silently: a title is whole, or its last line says there is more.
        for (i, e) in d.events.events.iter().enumerate() {
            let shown: String = rows[&format!("u{i:03}")].iter().map(|(t, _)| t.replace(' ', "")).collect();
            let full = e.title.replace(' ', "");
            let ok = shown == full || shown.strip_suffix('\u{2026}').is_some_and(|s| full.starts_with(s) && s.len() * 2 > full.len().min(30));
            if !ok { bad.push(format!("{at}: {:?} painted as {shown:?}", e.title)); }
        }
    }
    assert!(bad.is_empty(), "{} problems, first 12:\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}
