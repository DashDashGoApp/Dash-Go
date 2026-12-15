//! FX95 — the calendar must never be painted from a stale content layer.
//!
//! Owner regression (dev device, 2026-12-01): the calendar showed NO event chips, the current
//! week's row (Nov 29 - Dec 5) had no day numbers at all, and the grid sat a row off its port.
//! The scene was fine (`SCROLL calendar top=490 max=2277` = the right home, 800 calendar items);
//! the pixels were not, because `kiosk::layers` could not afford the calendar's full-content
//! raster next to the AGENDA's:
//!
//! * `regions::detect_scene` measures the scroll content, and FX79 gave the agenda the user's
//!   `weeksBelow` horizon (`GeomType::agenda_weeks_below`, 10 weeks = 70 day blocks at the
//!   owner's setting). Its layer wants ~14.0 MB against the calendar's ~20.0 MB on a 28 MiB
//!   shared budget, so exactly ONE of them fits.
//! * `layers::rebuild_partial` funded the CHEAPEST region first (the agenda), then found the
//!   calendar unaffordable and — instead of a fresh raster — kept the PREVIOUS build's layer.
//!   Between the boot build and the first data load that previous layer is the no-events
//!   placeholder: 210 px rows, no chips. It was blitted over the port as if it were current.
//!
//! The gate drives the REAL loop (`kiosk::run`) with the owner's settings, the owner's day (a
//! month-boundary week) and a synthetic household's worth of events, then reads the frame the
//! loop actually presented. Every assertion is a pixel the SCENE says must be there — the scene
//! is built independently of the frame, so a stale raster cannot satisfy them by being
//! self-consistent:
//!
//! 1. every visible event chip carries its `border-left` colour at its left edge;
//! 2. every day number of the CURRENT week row is inked where home says it lands;
//! 3. the current week row's numbers sit in the port's first row band (home scroll is flush).
//!
//! RED on the base commit: (1) finds no chip colour anywhere in the port, (2) finds the top row
//! band empty, (3) therefore fails too.
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{actions, layers, regions, run, snapback, Host, LiveScene, Loader, RunOpts, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_edges, box_items, text_run_boxes};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::Pixmap;

fn fixtures() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

/// 2026-12-01 09:00 America/Chicago — the device's own morning, the Tuesday inside the
/// month-boundary week Nov 29 - Dec 5.
fn now_ms() -> i64 { Zone::load_named("America/Chicago").utc_from_local(2026, 12, 1, 9, 0, 0) }

fn ev(title: &str, start: i64, mins: i64, all_day: bool) -> CalendarEvent {
    CalendarEvent { id: format!("id-{title}-{start}"), title: title.into(), desc: String::new(), location: String::new(),
        start_ms: start, end_ms: Some(start + mins * 60_000), all_day, uid: format!("uid-{title}-{start}"),
        app_owner: "test-cal".into(), cal_name: "Test".into(), cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: Value::Null }
}

/// The owner's resolved settings (`~/dashboard/config/settings.json`): lite, 245 px rows,
/// 2 weeks above / 10 below, iso badges, 380 px sidebar, 14-day agenda, max 6 events per cell.
fn device_data(with_events: bool) -> DashboardData {
    let z = Zone::load_named("America/Chicago");
    let day = z.start_of_day_ms(now_ms());
    let dates: Vec<String> = (0..16).map(|i| { let l = z.local(day + i as i64 * 86_400_000); format!("{:04}-{:02}-{:02}", l.year, l.month, l.day) }).collect();
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "firstDayOfWeek": 0,
        "showIsoWeekNumbers": true, "weeksAbove": 2, "weeksBelow": 10, "rowHeight": 245, "sidebarWidth": 380,
        "maxEventsPerCell": 6, "agendaDays": 14, "weatherDays": 16, "showSeconds": true,
        "calendarTextSize": 0, "calendarTextWeight": 700, "calendarTextFont": "default",
        "seasonalDecor": "standard", "profile": "lite", "nightDimEnabled": false, "pixelShiftEnabled": false });
    d.settings.profile = "lite".into();
    d.settings.first_day_of_week = 0;
    d.settings.show_iso_week_numbers = true;
    d.settings.weeks_above = 2;
    d.settings.weeks_below = 10;
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 40.0, "apparent_temperature": 36.0, "wind_speed_10m": 7.0, "relative_humidity_2m": 60.0, "weather_code": 3 },
        "daily": { "time": dates, "weather_code": [1,2,3], "temperature_2m_max": [44.0,45.0,42.0], "temperature_2m_min": [30.0,31.0,28.0], "uv_index_max": [2.0,3.0,1.0] }
    }));
    let mut c = EventsCache::default();
    c.version = 3;
    if with_events {
        // A busy household: four timed events a day across the whole visible window, so the
        // AGENDA's day blocks are long enough that the two big region rasters cannot both be
        // funded (the device's own 258-event cache does the same), and every week row has chips.
        let mut evs = Vec::new();
        for i in -35i64..35 {
            let d0 = day + i * 86_400_000;
            for (h, title) in [(7, "Morning Brief"), (9, "Standup"), (13, "Lunch Walk"), (18, "Dinner Prep")] {
                evs.push(ev(title, d0 + h * 3_600_000, 40, false));
            }
        }
        c.events = evs;
    }
    d.events = c;
    d
}

struct Snap { t: u64, now: i64, last: Option<Pixmap> }

impl Host for Snap {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.now }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let step = match timeout_ms { Some(ms) if ms > 0 => ms, _ => 1 };
        std::thread::sleep(std::time::Duration::from_millis(step.min(120)));
        self.t += step;
        Vec::new()
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        if !rects.is_empty() { self.last = Some(pm.clone()); }
    }
}

/// The frame the loop presents after the data load, plus the scene it built for that data.
fn loop_frame() -> Option<(Pixmap, Scene, Vec<regions::Region>)> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return None; }
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let data = device_data(true);
    let cached = data.clone();
    let loader: Loader = Arc::new(move || cached.clone());
    let mut host = Snap { t: 0, now: now_ms(), last: None };
    let opts = RunOpts { port: None, seconds: Some(9000), scene: None, png: None, messages: None };
    run(&mut host, &opts, &mut src, Some(loader));
    let pm = host.last.expect("the loop presented a frame");
    // The scene the frame must show: the same source, cold, for the same data.
    let (sc, _) = src.build(&data, now_ms());
    let mut regs = regions::detect_scene(&sc, &[]);
    dashgo_kiosk::kiosk::snapback::restore_home(&mut regs, &sc, None);
    Some((pm, sc, regs))
}

fn px(pm: &Pixmap, x: i64, y: i64) -> [u8; 4] {
    let (w, h) = (pm.width() as i64, pm.height() as i64);
    if x < 0 || y < 0 || x >= w || y >= h { return [0, 0, 0, 0]; }
    let o = ((y * w + x) * 4) as usize;
    let d = &pm.data()[o..o + 4];
    [d[0], d[1], d[2], d[3]]
}

/// A paint colour as `scene_build` stores it: rgb in 0..255, alpha in 0..1 (`box_edges`).
fn close(a: [u8; 4], b: [f32; 4], tol: i32) -> bool {
    let t = |v: f32| v.round().clamp(0.0, 255.0) as i32;
    [0, 1, 2].iter().all(|i| (a[*i] as i32 - t(b[*i])).abs() <= tol)
}

/// Does `r` hold ink that differs from `bg` (the panel colour the cell would paint unpainted)?
fn has_ink(pm: &Pixmap, r: [f32; 4], bg: [u8; 4]) -> bool {
    let (x0, y0) = (r[0].floor() as i64, r[1].floor() as i64);
    let (x1, y1) = (r[2].ceil() as i64, r[3].ceil() as i64);
    let mut n = 0;
    for y in y0..y1.max(y0 + 1) {
        for x in x0..x1.max(x0 + 1) {
            let p = px(pm, x, y);
            if (0..3).any(|i| (p[i] as i32 - bg[i] as i32).abs() > 40) { n += 1; }
        }
    }
    n >= 6
}

#[test]
fn the_calendar_is_painted_from_the_scene_the_loop_just_built() {
    let Some((pm, sc, regs)) = loop_frame() else { return };
    let cal = regs.iter().find(|g| g.name == "calendar").expect("calendar region");
    let port = [cal.rect[0], cal.rect[1], cal.rect[2], cal.rect[3]];
    let home = actions::calendar_home_top(&sc);
    assert!(home > 0.0, "non-vacuity: the grid has a home offset ({home})");
    let top = cal.scroller.top();
    assert!((top - home).abs() <= 0.5, "non-vacuity: the loop opened at home ({top} vs {home})");

    // The row band the current week occupies once the port is scrolled to home.
    let rh = 245.0;
    let band = [port[1], port[1] + rh as f32];
    let scroll = |y: f32| y - home as f32;

    // --- 1. every chip the scene painted INSIDE the port carries its border-left colour ------
    let mut chip_box = 0usize; let mut chip_ok = 0usize; let mut chip_miss = Vec::new();
    let edges = box_edges(&sc);
    let edge: std::collections::HashMap<&str, [f32; 4]> = edges.iter().map(|(o, c, _, _)| (o.as_str(), *c)).collect();
    for (o, r) in box_items(&sc) {
        let own = o.rsplit('>').next().unwrap_or("");
        if !own.starts_with("div.ev") || !o.contains("calscroll") { continue; }
        let y = scroll(r[1]);
        if y < band[0] + 4.0 || y > port[3] - 60.0 { continue; } // fully inside the port
        let Some(col) = edge.get(o.as_str()) else { continue };
        chip_box += 1;
        let sample = [r[0] + 1.0, scroll(r[1] + r[3] / 2.0)];
        let p = px(&pm, sample[0] as i64, sample[1] as i64);
        if close(p, *col, 8) { chip_ok += 1; } else if chip_miss.len() < 4 { chip_miss.push((sample, p, *col)); }
    }
    assert!(chip_box >= 40, "non-vacuity: the scene paints {chip_box} chips inside the port");
    assert_eq!(chip_ok, chip_box,
        "every visible chip must carry its border-left colour: {chip_ok}/{chip_box} did; first misses {chip_miss:?}");

    // --- 2 + 3. the current week's day numbers are inked where home lands them ---------------
    let row_bg = px(&pm, port[0] as i64 + 2, port[1] as i64 + 4);
    let mut nums = 0usize; let mut nums_ok = 0usize; let mut nums_band = 0usize; let mut bad = Vec::new();
    for (o, text, r) in text_run_boxes(&sc) {
        if !o.contains("calscroll") || !o.contains("currentweek") || !o.contains("div.dnum") { continue; }
        let own = o.rsplit('>').next().unwrap_or("");
        if !own.starts_with("span.d") { continue; }
        nums += 1;
        let screen = [r[0], scroll(r[1]), r[0] + r[2], scroll(r[1] + r[3])];
        if has_ink(&pm, screen, row_bg) { nums_ok += 1; } else if bad.len() < 4 { bad.push((screen, text)); }
        let mid = (screen[1] + screen[3]) / 2.0;
        if mid >= band[0] && mid <= band[1] { nums_band += 1; }
    }
    assert_eq!(nums, 7, "the current week row has seven day numbers in the scene");
    assert_eq!(nums_ok, nums,
        "the current week's day numbers must be inked at home ({nums_ok}/{nums}): missing {bad:?}");
    assert_eq!(nums_band, nums,
        "the current week's numbers must sit in the port's FIRST row band (home scroll is flush): {nums_band}/{nums}");
}

#[test]
fn an_unfunded_region_is_sliced_and_retaken_but_never_stale() {
    let Ok(fonts) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return };
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let (sc, _) = src.build(&device_data(true), now_ms());
    let mut regs = regions::detect_scene(&sc, &[]);
    snapback::restore_home(&mut regs, &sc, None);
    let idx = |n: &str| regs.iter().position(|g| g.name == n).expect(n);
    let (cal, ag) = (idx("calendar"), idx("agenda"));
    // The two big regions cannot both be funded at the owner's settings — that is the premise.
    let want = |i: usize| regs[i].content_h;
    assert!(want(cal) as usize * 1537 * 4 + want(ag) as usize * 404 * 4 > 28 * 1024 * 1024,
        "non-vacuity: the two rasters overrun the shared budget ({} + {})", want(cal), want(ag));

    let mut rp = Replay::new(load_faces(&fonts));
    let mut lyr = layers::build(&sc, &regs, &mut rp);
    assert_eq!(lyr.v.len(), regs.len(), "one layer per region, always (blit is index-aligned)");
    assert_eq!(lyr.v[cal].slice_top(), None, "the full-width calendar keeps its full-content layer");
    assert_eq!(lyr.v[ag].slice_top(), Some(0.0), "the long agenda is SLICED, not starved");
    let ago = lyr.v[ag].fingerprint();
    let cals = lyr.v[cal].fingerprint();

    // A scroll step re-takes the slice at the new top; a full layer is untouched.
    regs[ag].scroller.scroll_to(220.0, false);
    let tops: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
    layers::settle(&mut lyr, &sc, &regs, &tops, &mut rp);
    assert_eq!(lyr.v[ag].slice_top(), Some(220.0), "the slice follows the scroll top");
    assert_ne!(lyr.v[ag].fingerprint(), ago, "the re-taken slice is a different raster");
    assert_eq!(lyr.v[cal].fingerprint(), cals, "a full-content layer never moves");
}

/// FX99 (owner: "the agenda scrolls up into a blank / black area instead of down"): a slice taken
/// at content top T must show exactly what the FULL raster shows at T. The slice was painted with
/// its origin moved the wrong way (content ABOVE the port) and its port clip left at the port's
/// own bottom (every row past the first viewport clipped away), so a scrolled agenda went blank.
#[test]
fn a_slice_at_top_t_shows_what_the_full_layer_shows_at_t() {
    let Ok(fonts) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return };
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let (sc, _) = src.build(&device_data(true), now_ms());
    let mut regs = regions::detect_scene(&sc, &[]);
    snapback::restore_home(&mut regs, &sc, None);
    let ag = regs.iter().position(|g| g.name == "agenda").expect("agenda");
    let mut rp = Replay::new(load_faces(&fonts));
    // Oracle: the agenda ALONE fits the budget, so this is its full-content raster.
    let mut solo = regions::detect_scene(&sc, &[]);
    snapback::restore_home(&mut solo, &sc, None);
    solo.retain(|g| g.name == "agenda");
    let full = layers::build(&sc, &solo, &mut rp);
    assert_eq!(full.v[0].slice_top(), None, "oracle: the agenda alone is funded in full");
    let mut lyr = layers::build(&sc, &regs, &mut rp);
    assert!(lyr.v[ag].slice_top().is_some(), "premise: next to the calendar the agenda is sliced");
    let max = (regs[ag].content_h - (regs[ag].rect[3] - regs[ag].rect[1]) as f64).max(0.0);
    assert!(max > 600.0, "non-vacuity: the agenda scrolls ({max} px)");
    for t in [0.0, 220.0, 600.0, max.floor()] {
        regs[ag].scroller.scroll_to(t, false);
        let tops: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
        layers::settle(&mut lyr, &sc, &regs, &tops, &mut rp);
        let top = tops[ag];
        let mut a = Pixmap::new(1920, 1080).unwrap();
        let mut b = Pixmap::new(1920, 1080).unwrap();
        layers::blit(&full, 0, &mut a, top);
        layers::blit(&lyr, ag, &mut b, top);
        let diff = a.data().iter().zip(b.data()).filter(|(x, y)| x != y).count();
        assert_eq!(diff, 0, "slice at top {top} differs from the full raster ({diff} bytes)");
        let bg = lyr.v[ag].bg_rgba();
        assert!(has_ink(&b, regs[ag].rect, bg),
            "the scrolled agenda at top {top} is not blank");
    }
}
