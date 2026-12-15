//! FB2 — the sidebar lists' scroll EXTENTS, from owner reports on the dev device (the A53 dev device,
//! 1920x1080, lite, live data: agendaDays 14, weatherDays 16, weatherDetailMode expanded,
//! weatherTextFont readable, weatherTextSize -1, weatherTextWeight 800).
//!
//! (A) "the agenda section stopped scrolling after I scrolled around a little bit — the other
//! sections remained scrollable". The agenda is a real `#agendalist` list: 1.5.26 gives it
//! `overflow-y:auto;padding:4px 0 8px` (sidebar-weather-messages.css:15), so its scrollTop may
//! travel `scrollHeight - clientHeight` with `scrollHeight` = the stacked `.agday` blocks + the
//! 8 px bottom padding. The native region had been measuring the deepest *painted item* — a
//! `.agtitle` glyph box — and `.agtitle{}` is `-webkit-line-clamp:2;overflow:hidden` (:27), so a
//! 3rd wrapped title line paints past its row and was counted as content: the region's max
//! collapsed/grew by that overflow instead of matching WebKit's, and the list drifted out of
//! step with the true end (it also never reached 1.5.26's own 8 px tail).
//!
//! (B) "the weather section ... allows you to scroll to a blank portion without any data".
//! `#wx14` is the same shape of list (`flex-direction:column;overflow-y:auto`, :58) with no
//! padding, so `maxScroll` must be exactly `last .wxday row bottom - port height`; anything the
//! descendant text boxes add (a clamped, squeezed `.desc`, :68) is blank space the strip would
//! scroll into.
//!
//! Both are asserted twice: as pure geometry on the built scene (the rule) and on the LIVE loop
//! (wheel/drag through a data refresh and a clock-minute rebuild, to the true end and back).
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::scroller::WHEEL_NOTCH_PX;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, RunOpts, SceneSource, Summary, regions, run};
use serde_json::{Value, json};
use tiny_skia::Pixmap;

/// Thu 2026-09-24 09:00 local — the fixture instant the synthetic data is laid out around.
const NOW: i64 = 1_790_236_800_000;
const T0: u64 = 1_790_236_800_000;

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presents: Vec<(u64, Vec<[i32; 4]>)>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    /// The wall clock follows the host clock, so minute ticks and the local day stay in step.
    fn epoch_ms(&self) -> i64 { NOW + (self.t - T0) as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(120));
                if limit != u64::MAX { self.t = limit; }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) { out.push(self.queue.remove(0).1); }
        out
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) { self.presents.push((self.t, rects.to_vec())); }
}

fn ev(title: &str, start_ms: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"), title: title.into(), desc: String::new(), location: String::new(),
        start_ms, end_ms: Some(start_ms + 45 * 60_000), all_day: false,
        uid: format!("uid-{title}"), app_owner: "test-cal".into(), cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: json!(null),
    }
}

/// The owner's weather descriptions, longest last: a 3-line `.desc` is the case that clamps.
const CODES: [i64; 16] = [1, 2, 3, 61, 80, 95, 2, 3, 1, 45, 51, 63, 71, 73, 75, 95];

/// The device's own settings + 16 synthetic forecast days and a 14-day agenda whose LAST day
/// carries a title long enough to wrap to a 3rd line (the overflow case).
fn data(tag: u64) -> DashboardData {
    let z = dashgo_kiosk::time::tz::Zone::load_named("America/Chicago");
    let day = z.start_of_day_ms(NOW);
    let h = 3_600_000i64;
    let dates: Vec<String> = (0..16).map(|i| {
        let l = z.local(day + i * 86_400_000);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    }).collect();
    let mut d = DashboardData::default();
    d.settings.raw = json!({
        "timezone": "America/Chicago", "clock24": true, "profile": "lite",
        "agendaDays": 14, "weatherDays": 16, "weatherForecastMaxDays": 16,
        "weatherDetailMode": "expanded", "weatherTextFont": "readable",
        "weatherTextSize": -1, "weatherTextWeight": 800,
        "refreshCalMinutes": 1, "refreshWxMinutes": 1, "snapBackSeconds": 600,
    });
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": CODES,
                   "temperature_2m_max": [70,71,72,73,74,75,76,77,78,79,80,81,82,83,84,85],
                   "temperature_2m_min": [50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65],
                   "uv_index_max": [2,3,4,5,6,7,8,9,1,2,3,4,5,6,7,8] }
    }));
    let mut cache = EventsCache::default();
    cache.version = 11 + tag;
    for dd in 0..14 {
        for k in 0..6 {
            let long = dd == 13 && k == 5;
            let t = if long { "Kitchen deep clean and pantry restock with the neighbours" } else { "Standup" };
            cache.events.push(ev(&format!("{t} {dd}/{k}"), day + dd * 24 * h + (8 + k) * h));
        }
    }
    d.events = cache;
    // `refreshCalMinutes`/`refreshWxMinutes` live on the parsed Settings, not on `raw`.
    d.settings.refresh_cal_minutes = 1;
    d.settings.refresh_wx_minutes = 1;
    d
}

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    Some(LiveScene::load((1920, 1080), &fixtures).expect("live scene source"))
}

/// The deepest DIRECT-CHILD row box of a port, in canvas y (the row pattern is the one the
/// region anchors its extent on: `.agday` blocks / `.wxday` rows).
fn last_row_bottom(sc: &dashgo_kiosk::render::Scene, pat: &str) -> Option<f64> {
    sc.items.iter()
        .filter(|it| it.owner.as_deref().is_some_and(|o| o.rsplit('>').next().unwrap_or(o).starts_with(pat)))
        .filter_map(|it| regions::layout_bottom(it))
        .fold(None, |m: Option<f64>, b| Some(m.map_or(b, |m| m.max(b))))
}

/// The built scene + its regions, for the geometry half of each report.
fn built(d: &DashboardData) -> (dashgo_kiosk::render::Scene, Vec<regions::Region>) {
    let mut src = live().expect("live scene");
    let (sc, _) = src.build(d, NOW);
    let regs = regions::detect_scene(&sc, &[]);
    (sc, regs)
}

fn port(regs: &[regions::Region], name: &str) -> [f32; 4] {
    regs.iter().find(|g| g.name == name).unwrap_or_else(|| panic!("region {name}")).rect
}

fn wheel_over(port: [f32; 4], n: u64, up: bool, t0: u64) -> Vec<(u64, InputEvent)> {
    let x = ((port[0] + port[2]) / 2.0) as f64;
    let y = ((port[1] + port[3]) / 2.0) as f64;
    (0..n).map(|i| (T0 + t0 + i * 40, InputEvent::Wheel { x, y, up })).collect()
}

fn drive(q: Vec<(u64, InputEvent)>, end: u64, tag: u64) -> (FakeHost, Summary) {
    let mut src = live().expect("live scene");
    let mut h = FakeHost { t: T0, queue: q, presents: vec![] };
    let opts = RunOpts { port: None, seconds: Some(end), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(std::sync::Arc::new(move || data(tag))));
    (h, sum)
}

fn top(sum: &Summary, name: &str) -> f64 {
    sum.scrolls.iter().find(|(n, _, _)| *n == name).expect("scroll report").1
}
fn mx(sum: &Summary, name: &str) -> f64 {
    sum.scrolls.iter().find(|(n, _, _)| *n == name).expect("scroll report").2
}

/// (B1) The strip's extent IS its row stack: `content_h == last .wxday bottom - port top`
/// (1.5.26 `#wx14` has no padding, :58) and `maxScroll == content_h - port height`, within a
/// pixel — the last row's bottom lands exactly on the port's bottom edge at max scroll.
#[test]
fn strip_extent_is_the_last_row_bottom() {
    let Some(_) = live() else { return };
    let d = data(0);
    let (sc, regs) = built(&d);
    let g = regs.iter().find(|r| r.name == "wx14").expect("wx14 region");
    let last = last_row_bottom(&sc, "div.wxday[").expect("the strip's .wxday rows");
    let want = last - g.rect[1] as f64;
    println!("WX14 port={:?} content={:.2} want={:.2} max={:.2}", g.rect, g.content_h, want, g.scroller.max());
    assert!((g.content_h - want).abs() <= 1.0,
        "content_h {:.2} must be the last .wxday row bottom {:.2} (WebKit scrollHeight): a descendant glyph box is inflating the extent", g.content_h, want);
    assert!((g.scroller.max() - (want - g.scroller.viewport_h())).abs() <= 1.0,
        "maxScroll {:.2} != last row bottom - port height {:.2}", g.scroller.max(), want - g.scroller.viewport_h());
}

/// (B2) On the live loop: wheel to the end, then wheel PAST it — the strip stops dead at its
/// last row (no blank tail), and it comes back to 0 exactly.
#[test]
fn strip_stops_dead_at_its_last_row() {
    let Some(_) = live() else { return };
    let d = data(0);
    let (_sc, regs) = built(&d);
    let p = port(&regs, "wx14");
    let mut q = wheel_over(p, 40, false, 1_000);
    q.extend(wheel_over(p, 40, true, 3_000));
    let (_h, sum) = drive(q, T0 + 8_000, 0);
    let m = mx(&sum, "wx14");
    assert!(m > 0.0, "the strip must overflow at 1920x1080 lite");
    assert_eq!(top(&sum, "wx14"), 0.0, "40 notches up must reach exactly 0");
    // Down past the end: clamped AT max (which IS the last row's bottom, per (B1)).
    let q2 = wheel_over(p, 40, false, 1_000);
    let (_h2, sum2) = drive(q2, T0 + 6_000, 0);
    assert!((top(&sum2, "wx14") - m).abs() <= 1.0,
        "40 notches down must land on max {m:.2}, not {:.2}", top(&sum2, "wx14"));
    let _: f64 = WHEEL_NOTCH_PX;
}


/// (B3)/(A3) THE BLIT LAYER MUST COVER THE PORT'S WHOLE EXTENT. The content layers share one
/// 24 MiB budget, and funding the calendar's full-width layer first (≈17 MB at 1920) left the
/// sidebar lists with a layer SHORTER than their own scroll extent — `blit` fills the uncovered
/// tail with the page background, so the strip scrolled into blank space (FB2-B) and the agenda
/// stopped repainting part-way (FB2-A). Every region must own a layer covering
/// `ceil(region.content_h)`, whatever the calendar costs.
#[test]
fn every_list_layer_covers_its_whole_extent() {
    let Some(_) = live() else { return };
    let d = data(0);
    let (sc, regs) = built(&d);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("gated");
    let mut rp = dashgo_kiosk::render::Replay::new(dashgo_kiosk::render::load_faces(&fonts));
    let lyr = dashgo_kiosk::kiosk::layers::build(&sc, &regs, &mut rp);
    dashgo_kiosk::kiosk::layers::report("fb2", &lyr);
    for (i, g) in regs.iter().enumerate() {
        let l = lyr.v.get(i).unwrap_or_else(|| panic!("region {} ({}) lost its content layer: the budget starved it", i, g.name));
        let want = g.content_h.ceil() as i32;
        assert!(l.content_h >= want,
            "{} layer covers {}/{} px of content: the blit's tail is page background (blank scroll)",
            g.name, l.content_h, want);
    }
    assert!(lyr.v.len() == regs.len(), "layers are index-aligned with regions: {} vs {}", lyr.v.len(), regs.len());
}

/// (A1) The agenda's extent is its `.agday` stack PLUS `#agendalist`'s own 8 px bottom padding
/// (`padding:4px 0 8px`, :15) — a clamped 3rd title line contributes nothing, as in WebKit.
#[test]
fn agenda_extent_is_its_last_block_plus_its_padding() {
    let Some(_) = live() else { return };
    let d = data(0);
    let (sc, regs) = built(&d);
    let g = regs.iter().find(|r| r.name == "agenda").expect("agenda region");
    let last = last_row_bottom(&sc, "div.agday[").expect("the agenda's .agday blocks");
    let want = last + 8.0 - g.rect[1] as f64;
    println!("AGENDA port={:?} content={:.2} want={:.2} max={:.2}", g.rect, g.content_h, want, g.scroller.max());
    assert!((g.content_h - want).abs() <= 1.0,
        "content_h {:.2} must be the last .agday block bottom + 8 px padding = {:.2}", g.content_h, want);
}

/// (A2) On the live loop, across a data refresh AND a clock-minute rebuild: the agenda keeps
/// scrolling to its true end, and back to 0. Two wheel bursts either side of a 70 s idle (a
/// fetch lands in it, `refreshCalMinutes: 1`) must each move it, and the sum must reach max.
#[test]
fn agenda_keeps_scrolling_to_the_true_end_across_rebuilds() {
    let Some(_) = live() else { return };
    let d = data(0);
    let (_sc, regs) = built(&d);
    let p = port(&regs, "agenda");
    let m = regs.iter().find(|g| g.name == "agenda").expect("agenda").scroller.max();
    assert!(m > 600.0, "the synthetic agenda must be long: max {m}");
    let first = (m / WHEEL_NOTCH_PX).ceil() as u64 / 2;
    let mut q = wheel_over(p, first, false, 1_000);
    q.extend(wheel_over(p, first + 2, false, 1_000 + 70_000));
    let (h, sum) = drive(q, T0 + 82_000, 1);
    assert!(sum.rebuilds >= 2, "the episode must include rebuilds (data + clock minutes): {}", sum.rebuilds);
    assert!(h.presents.len() > 20, "the scrolls must present");
    let t = top(&sum, "agenda");
    assert!((t - m).abs() <= 2.0,
        "the agenda stalled at {t:.2} of its true end {m:.2} after scrolling around (FB2-A)");
    // ...and all the way back.
    let back = wheel_over(p, (m / WHEEL_NOTCH_PX) as u64 + 3, true, 100_000);
    let (_h2, sum2) = drive(back, T0 + 110_000, 1);
    assert_eq!(top(&sum2, "agenda"), 0.0, "the agenda must come back to exactly 0");
}
