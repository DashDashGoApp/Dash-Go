//! FX19 — the calendar's SCROLLED content, from the device: (a) "I can click one day and it'll
//! open another day in the next week"; (b) "the background highlight behind the event text is only
//! present on the first few weeks and then disappears".
//!
//! Both are the same shape of bug: the ports are painted from a per-region CONTENT LAYER
//! (`kiosk::layers`), so the pixels a finger lands on and the pixels a paint produces do not come
//! from the base scene's own item positions. The gates therefore drive the REAL loop (fake host,
//! virtual clock, real pointer drags, the REAL `scene_build::build_dashboard` over synthetic data)
//! and then read what the loop itself resolved and presented:
//!
//! * (a) `tap_on_a_scrolled_cell_opens_that_cell` — after a real drag of the calendar, a press in
//!   the port must resolve to the day cell PAINTED under the finger, never to whatever the
//!   unscrolled list happens to hold at that y (which is the same weekday one or two weeks away).
//! * (b) `late_week_chips_keep_their_background_wash` — after the same kind of drag brings later
//!   weeks into the port, every `.ev` chip presented must keep its wash: `calendar.css:99`
//!   `background:rgba(255,255,255,0.06)` is the highlight the owner is missing.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, TapGesture};
use dashgo_kiosk::kiosk::{regions, run, Host, LiveScene, Loader, RunOpts, SceneSource, Summary};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::time::tz::Zone;
use serde_json::json;
use tiny_skia::Pixmap;

/// Wed 2026-11-25 12:00 local — the fixed instant every run here is built for (local noon: outside
/// the shipped night-dim window, so no presented frame is dimmed behind the gates).
const NOW: i64 = 1_795_629_600_000;

/// A host that keeps the last presented frame and tags every presented rect with its virtual time.
struct PixelHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    /// the LAST frame presented (every present carries the whole pixmap, damage rects aside)
    last: Vec<u8>,
}

impl Host for PixelHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { NOW }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                if limit != u64::MAX { self.t = limit; }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) { out.push(self.queue.remove(0).1); }
        out
    }
    fn present(&mut self, pm: &Pixmap, _rects: &[[i32; 4]]) { self.last = pm.data().to_vec(); }
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

fn ev(title: &str, start: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"), title: title.into(), desc: String::new(), location: String::new(),
        start_ms: start, end_ms: Some(start + 45 * 60_000), all_day: false,
        uid: format!("uid-{title}"), app_owner: "test-cal".into(), cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: json!(null),
    }
}

/// The device's own shape: lite, 1920x1080, a forecast strip, and a calendar whose events run well
/// past the first portful of weeks (the owner scrolls into those weeks and taps them).
fn data() -> DashboardData {
    let z = Zone::load_named("America/Chicago");
    let day = z.start_of_day_ms(NOW);
    let h = 3_600_000i64;
    let mut d = DashboardData::default();
    d.settings.raw = json!({
        "timezone": "America/Chicago", "clock24": true, "profile": "lite",
        "agendaDays": 14, "weatherDays": 16, "weatherForecastMaxDays": 16,
        "snapBackSeconds": 0,
    });
    let dates: Vec<String> = (0..16).map(|i| {
        let l = z.local(day + i * 86_400_000);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    }).collect();
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1,2,3,1,2,3,1,2,3,1,2,3,1,2,3,1],
                   "temperature_2m_max": [70,71,72,73,74,75,76,77,78,79,80,81,82,83,84,85],
                   "temperature_2m_min": [50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65],
                   "uv_index_max": [2,3,4,5,6,7,8,9,1,2,3,4,5,6,7,8] }
    }));
    let mut cache = EventsCache::default();
    cache.version = 11;
    // Sparse (every third day) so a cell has ONE chip: the wash probe needs a chip band with no
    // second chip stacked over it, and every week row inside the 13-row grid gets events.
    for dd in 0..70i64 {
        if dd % 3 == 1 { continue; }
        cache.events.push(ev(&format!("Ev {dd}"), day + dd * 24 * h + 9 * h));
    }
    d.events = cache;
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

fn run_with(queue: Vec<(u64, InputEvent)>, secs: u64) -> (PixelHost, Summary) {
    let mut src = live().expect("live scene source");
    let loader: Loader = std::sync::Arc::new(data);
    let mut h = PixelHost { t: 0, queue, last: Vec::new() };
    let opts = RunOpts { port: None, seconds: Some(secs), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    (h, sum)
}

/// A drag inside `rect` from `from` to `to` (y), one 16 ms step per `step` px, released after a
/// still hold (the still samples are what keep WebKit's/the scroller's velocity at zero: no fling).
fn drag(rect: [f32; 4], from: f64, to: f64, t0: u64, out: &mut Vec<(u64, InputEvent)>) -> u64 {
    let x = ((rect[0] + rect[2]) / 2.0) as f64;
    let mut t = t0;
    out.push((t, ptr("down", x, from, t)));
    let steps = (((to - from).abs() / 24.0).ceil() as u64).max(1);
    let step = (to - from) / steps as f64;
    let mut y = from;
    while (y - to).abs() > 1.0 {
        t += 16;
        y += step;
        out.push((t, ptr("move", x, y, t)));
    }
    for _ in 0..4 {
        t += 16;
        out.push((t, ptr("move", x, to, t)));
    }
    t += 16;
    out.push((t, ptr("up", x, to, t)));
    t
}

/// A press and release at one point: `bindTap`'s own shape (down, up, no motion).
fn tap(x: f64, y: f64, t0: u64, out: &mut Vec<(u64, InputEvent)>) -> u64 {
    out.push((t0, ptr("down", x, y, t0)));
    let t = t0 + 80;
    out.push((t, ptr("up", x, y, t)));
    t
}

fn irect(r: [f32; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32]
}

/// The scene the loop builds for this data (same source, same instant).
fn scene() -> (Scene, Vec<regions::Region>) {
    let mut src = live().expect("live scene source");
    let (sc, _) = src.build(&data(), NOW);
    let regs = regions::detect_scene(&sc, &[]);
    (sc, regs)
}

/// The painted day cell whose LAYOUT rect contains `(x, y)`: `(owner key, [x, y, w, h])`.
fn cell_at(sc: &Scene, x: f64, y: f64) -> Option<(String, [f32; 4])> {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().find(|(o, r)| {
        o.rsplit('>').next().is_some_and(|s| s.starts_with("div.daycell"))
            && x >= r[0] as f64 && x < (r[0] + r[2]) as f64 && y >= r[1] as f64 && y < (r[1] + r[3]) as f64
    })
}

/// One week row's height, from the painted column-0 day cells (`--rowheight`, `calendar.css:47`).
fn row_h(sc: &Scene) -> f64 {
    let mut ys: Vec<f32> = dashgo_kiosk::scene_build::box_items(sc).into_iter()
        .filter(|(o, _)| o.rsplit('>').next().is_some_and(|s| s.starts_with("div.daycell") && s.ends_with("[0]")))
        .map(|(_, r)| r[1]).collect();
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.windows(2).map(|w| (w[1] - w[0]) as f64).filter(|d| *d > 1.0).fold(f64::MAX, f64::min)
}

// ---- (a) the tap -------------------------------------------------------------------------------

/// "I can click one day and it'll open another day in the next week": the press resolves against
/// the scene as PAINTED (the region's live scroll top), so the day popup is the cell under the
/// finger — not the cell the unscrolled list has at that y, one week away.
#[test]
fn tap_on_a_scrolled_cell_opens_that_cell() {
    let Some(_) = live() else { return };
    let (sc, regs) = scene();
    let cal = regs.iter().find(|r| r.name == "calendar").expect("calendar region");
    let port = cal.rect;
    let rh = row_h(&sc);
    assert!(rh > 40.0, "a week row is {rh}px tall");
    // A point inside the port, comfortably below its top edge (a whole row of headroom).
    let (px, py) = (port[0] as f64 + port[2] as f64 * 0.35, port[1] as f64 + rh * 1.6);
    let (mut q, mut t) = (Vec::new(), 1_000u64);
    // Scroll DOWN by one week row, then settle, then tap the point again.
    t = drag(port, (port[3] - 12.0) as f64, (port[3] - 12.0) as f64 - rh, t, &mut q) + 400;
    tap(px, py, t, &mut q);
    let (_h, sum) = run_with(q, t + 400);

    let top = sum.scrolls.iter().find(|(n, _, _)| *n == "calendar").expect("calendar").1;
    assert!(top > 10.0, "the calendar never scrolled ({top}): the gate would be vacuous");
    // What the finger is over: the cell whose LAYOUT rect covers the same point once the port's
    // content is translated by the live top (that is what `layers::blit` presented there).
    let (want, _) = cell_at(&sc, px, py + top).expect("a day cell at the tapped content point");
    let (before, _) = cell_at(&sc, px, py).expect("a day cell at the tapped screen point");
    assert_ne!(want, before, "a {top}px scroll must change the cell under the finger ({want})");

    let log = sum.taps.iter().find(|l| (l.x - px).abs() < 2.0 && (l.y - py).abs() < 2.0)
        .unwrap_or_else(|| panic!("no tap logged at ({px:.0},{py:.0}): {:?}",
            sum.taps.iter().map(|l| (l.x, l.y, l.owner.clone())).collect::<Vec<_>>()));
    let got = log.owner.clone().expect("the press landed on a painted element");
    assert!(got.starts_with(&want),
        "the press resolved to {got}\n  but the cell under the finger is {want}\n  (the unscrolled cell there is {before})");
    // ...and that key is the day popup of THAT cell, not of the one a week away.
    let want_act = actions::resolve(&sc, today(), &want, TapGesture::Tap);
    let got_act = actions::resolve(&sc, today(), &got, TapGesture::Tap);
    match (&want_act, &got_act) {
        (Some(Action::DayPopup { date: a }), Some(Action::DayPopup { date: b })) => {
            assert_eq!(a, b, "the day popup opened a different day ({b:?}) than the cell ({a:?})");
        }
        other => panic!("the tapped cell is not a day popup: {other:?}"),
    }
}

/// The loop's own "today": the fixed instant's local date.
fn today() -> actions::Date {
    let z = Zone::load_named("America/Chicago");
    let l = z.local(NOW);
    actions::Date::new(l.year as i32, l.month as u8, l.day as u8)
}

// ---- (b) the chip wash -------------------------------------------------------------------------

/// "The background highlight behind the event text ... disappears from all events" past the first
/// few weeks: `calendar.css:99` paints `rgba(255,255,255,0.06)` behind every `.ev`, at every row.
/// The presented frame must carry it for the weeks a scroll brings into the port.
#[test]
fn late_week_chips_keep_their_background_wash() {
    let Some(_) = live() else { return };
    let (sc, regs) = scene();
    let cal = regs.iter().find(|r| r.name == "calendar").expect("calendar region");
    let port = irect(cal.rect);
    let rh = row_h(&sc);
    assert!(rh > 40.0, "a week row is {rh}px tall");
    let mut q = Vec::new();
    // Two week rows down: the port now shows rows the FIRST frame never showed.
    let t = drag(cal.rect, (cal.rect[3] - 12.0) as f64, (cal.rect[3] - 12.0) as f64 - 2.0 * rh, 1_000, &mut q) + 400;
    let (h, sum) = run_with(q, t + 400);
    let top = sum.scrolls.iter().find(|(n, _, _)| *n == "calendar").expect("calendar").1;
    assert!(top > rh, "the calendar did not scroll a week row ({top} of {rh}): gate is vacuous");

    let w = 1920usize;
    let px = |x: i32, y: i32| {
        let o = (y as usize * w + x as usize) * 4;
        [h.last[o], h.last[o + 1], h.last[o + 2], h.last[o + 3]]
    };
    // Every `.ev` chip box the finger could see in the presented frame.
    let chips: Vec<(String, [f32; 4])> = dashgo_kiosk::scene_build::box_items(&sc).into_iter()
        .filter(|(o, _)| o.rsplit('>').next().is_some_and(|s| s.starts_with("div.ev")))
        .collect();
    assert!(chips.len() > 4, "the scene paints {} chips", chips.len());
    let (mut seen, mut bare) = (Vec::new(), Vec::new());
    for (owner, r) in &chips {
        let (x0, y0) = (r[0] as i32, (r[1] as f64 - top) as i32);
        let h0 = r[3] as i32;
        // on screen, with a clear band of the chip's own background to read
        if y0 < port[1] + 8 || y0 + h0 > port[3] - 8 || h0 < 12 || x0 <= port[0] + 8 || x0 + 4 >= port[2] {
            continue;
        }
        let y = y0 + h0 / 2;
        // inside the chip's left padding (past the 3 px accent border, before the title run) vs the
        // cell's own background just left of the chip: the wash is the only difference between them.
        let inside = px(x0 + 5, y);
        let outside = px(x0 - 2, y);
        let delta = (inside[0] as i32 - outside[0] as i32).abs()
            + (inside[1] as i32 - outside[1] as i32).abs()
            + (inside[2] as i32 - outside[2] as i32).abs();
        seen.push((owner.clone(), delta));
        if delta < 6 { bare.push((owner.clone(), delta, y0)); }
    }
    assert!(seen.len() >= 3, "no chip band was readable in the presented frame ({} chips)", seen.len());
    assert!(bare.is_empty(),
        "{} of {} chips presented past the first viewport have NO background wash (delta sums {:?}) — \
         the `.ev` background is painted for the first weeks only",
        bare.len(), seen.len(), &bare[..bare.len().min(4)]);
}
