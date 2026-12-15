//! FB1-B (pixel proof) — the booted frame's calendar port must START on the current week's row.
//!
//! Geometry can be "1 px short" and still look plausible in numbers; the owner sees a 1 px line
//! of the previous week's row at the top of the calendar. This boots the REAL loop
//! (`kiosk::run`, the same seams as `tests/kiosk_scroll.rs`) with the owner's calendar settings
//! and inspects the presented pixmap: the first rows inside the port are ONE uniform colour (the
//! current week row's background) and the row-boundary rules are found below them, so the column
//! really is the grid and not a blank.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{regions, run, Host, LiveScene, Loader, RunOpts, SceneSource};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use std::sync::Arc;
use tiny_skia::Pixmap;

/// 2026-11-25T12:00:00-06:00 — local noon, outside the shipped night-dim window (pinned pixels).
const NOW: i64 = 1_795_629_600_000;

struct Snap { t: u64, boot: Option<(u32, Vec<u8>)> }

impl Host for Snap {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { NOW }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        match timeout_ms { Some(ms) if ms > 0 => self.t += ms, _ => self.t += 1 }
        Vec::new()
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let all = [0, 0, pm.width() as i32, pm.height() as i32];
        if rects.len() == 1 && rects[0] == all { self.boot = Some((pm.width(), pm.data().to_vec())); }
    }
}

fn ev(title: &str, start: i64) -> CalendarEvent {
    CalendarEvent { id: format!("id-{title}"), title: title.into(), desc: String::new(), location: String::new(),
        start_ms: start, end_ms: Some(start + 45 * 60_000), all_day: false, uid: format!("uid-{title}"),
        app_owner: "test-cal".into(), cal_name: "Test".into(), cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: Value::Null }
}

fn data() -> DashboardData {
    let z = Zone::load_named("America/Chicago");
    let day = z.start_of_day_ms(NOW);
    let dates: Vec<String> = (0..14).map(|i| { let l = z.local(day + i as i64 * 86_400_000); format!("{:04}-{:02}-{:02}", l.year, l.month, l.day) }).collect();
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "firstDayOfWeek": 0,
        "showIsoWeekNumbers": true, "weeksAbove": 2, "weeksBelow": 10 });
    d.settings.first_day_of_week = 0;
    d.settings.show_iso_week_numbers = true;
    d.settings.weeks_above = 2;
    d.settings.weeks_below = 10;
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0, "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1,2,3], "temperature_2m_max": [70.0,71.0,72.0], "temperature_2m_min": [50.0,51.0,52.0], "uv_index_max": [2.0,3.0,4.0] }
    }));
    let mut c = EventsCache::default();
    c.version = 3;
    c.events = vec![ev("Morning Brief", day + 7 * 3_600_000), ev("Standup", day + 30 * 3_600_000)];
    d.events = c;
    d
}

fn px(d: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let o = (y * w + x) * 4;
    [d[o], d[o + 1], d[o + 2], d[o + 3]]
}

#[test]
fn booted_port_starts_on_the_current_week_row() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; }
    for (w, h) in [(1920u32, 1080u32), (1024, 600)] {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
        let mut src = LiveScene::load((w, h), &fixtures).expect("live scene source");
        let (sc, _) = src.build(&data(), NOW);
        let regs = regions::detect_scene(&sc, &[]);
        let port = regs.iter().find(|g| g.name == "calendar").expect("calendar region").rect;
        let loader: Loader = Arc::new(data);
        let mut hist = Snap { t: 0, boot: None };
        let opts = RunOpts { port: None, seconds: Some(2), scene: None, png: None, messages: None };
        run(&mut hist, &opts, &mut src, Some(loader));
        let (pw, d) = hist.boot.expect("a full-canvas frame");
        let pw = pw as usize;
        let x = (port[2] as usize).saturating_sub(6);
        let y0 = port[1] as usize;
        let top: Vec<[u8; 4]> = (y0..y0 + 4).map(|y| px(&d, pw, x, y)).collect();
        // the current week's row background: one colour across the first rows of the port. A
        // 1 px stop-short leaves the previous row's bottom rule (a border line) at y0.
        assert!(top.iter().all(|p| *p == top[0]),
            "{w}x{h}: the port top is not one uniform row background: {top:?}");
        // non-vacuity: the grid really paints below the port top (day numbers / row rules)
        let xt = port[0] as usize + 30.min(port[2] as usize / 8);
        let yb = (port[1] + port[3]) as usize;
        let ink = (y0..yb).any(|y| px(&d, pw, xt, y) != top[0]);
        assert!(ink, "{w}x{h}: nothing paints under the port top — the calendar is not here");
        println!("{w}x{h}: port top rows {:?} at x={x}", top);
    }
}
