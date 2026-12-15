//! F2a — scrolling the LIVE native dashboard, headless: the four bugs the owner saw on the dev device
//! are pinned as pixel assertions.
//!
//! 1. calendar reaches its LAST week (the region is not blank at max scroll);
//! 2. a scroll frame presents only the region rect (no whole-region re-raster, no full frame);
//! 3. agenda content never paints outside its viewport (the clock box is byte-identical while the
//!    agenda scrolls under it);
//! 4. scrolling the agenda down and back to 0 reproduces the initial frame byte for byte (the
//!    duplicate top entry was a stale pixel row left above the viewport).
//!
//! Same seams as `tests/kiosk_loop.rs`: a fake host, a virtual clock, scripted pointer drags and
//! the REAL `scene_build::build_dashboard` over synthetic data (never a real data root).
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, Summary, regions, run};
use std::sync::Arc;
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

/// The one wall-clock instant every loop run here is built for: 2026-11-25T12:00:00-06:00, local
/// noon (outside the shipped 23→4 night-dim window, `config-defaults.js:116`).
const NOW: i64 = 1_795_629_600_000;

/// A host that keeps the frame after every present (first, selected snapshots, last) and tags each
/// presented rect with the virtual time it happened at.
struct PixelHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snap_at: Vec<u64>,
    first: Option<Vec<u8>>,
    /// the last frame presented as a FULL canvas (the build right after the data landed)
    boot: Option<Vec<u8>>,
    /// how many presents were full-canvas (rebuilds, never scroll steps)
    full: usize,
    last: Vec<u8>,
    snaps: Vec<(u64, Vec<u8>)>,
    /// (time, rect) for every presented rect
    rects: Vec<(u64, [i32; 4])>,
}

impl Host for PixelHost {
    fn now_ms(&self) -> u64 { self.t }
    /// The frame's own wall clock, PINNED: F3g-display's modes default ON, so a wall clock would
    /// dim every presented frame between 23:00 and 04:00 and step the burn-in shift once a minute
    /// — these tests compare presented pixels across time. `NOW` is a fixed 12:00 local (outside
    /// the shipped window) and does not advance, so the dim is 0 and the shift never steps.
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
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let d = pm.data().to_vec();
        if self.first.is_none() { self.first = Some(d.clone()); }
        let all = [0, 0, pm.width() as i32, pm.height() as i32];
        if rects.len() == 1 && rects[0] == all {
            self.full += 1;
            self.boot = Some(d.clone());
        }
        if self.snap_at.contains(&self.t) { self.snaps.push((self.t, d.clone())); }
        self.last = d;
        self.rects.extend(rects.iter().map(|r| (self.t, *r)));
    }
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

fn ev(title: &str, start: i64, dur_min: i64, all_day: bool) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: (!all_day).then(|| start + dur_min * 60_000),
        all_day,
        uid: format!("uid-{title}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

/// Synthetic S1 data laid out around `now` (same shape as `tests/kiosk_loop.rs`).
fn live_data(z: &Zone, now: i64) -> DashboardData {
    let day = z.start_of_day_ms(now);
    let h = 3_600_000;
    let dates: Vec<String> = (0..14).map(|i| {
        let l = z.local(day + i as i64 * 86_400_000);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    }).collect();
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true });
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1, 2, 3],
                   "temperature_2m_max": [70.0, 71.0, 72.0], "temperature_2m_min": [50.0, 51.0, 52.0],
                   "uv_index_max": [2.0, 3.0, 4.0] }
    }));
    let mut cache = EventsCache::default();
    cache.version = 11;
    cache.events = vec![
        ev("Morning Brief", day + 7 * h, 45, false),
        ev("Kitchen Deep Clean", day + 9 * h, 60, false),
        ev("Bin Day", day, 0, true),
        ev("Tomorrow Standup", day + 24 * h + 9 * h, 30, false),
    ];
    // enough rows that the agenda list is genuinely taller than its viewport
    for i in 0..16 {
        cache.events.push(ev(&format!("Slot {i}"), day + (8 + i) * h + 30 * 60_000, 30, false));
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

/// A drag inside `rect` from `from` to `to` (y), one 16 ms step per `step` px, released at the end.
fn drag(rect: [f32; 4], from: f64, to: f64, t0: u64, out: &mut Vec<(u64, InputEvent)>) -> u64 {
    let x = ((rect[0] + rect[2]) / 2.0) as f64;
    let mut t = t0;
    out.push((t, ptr("down", x, from, t)));
    // Bounded step count: a fixed 24 px step never converges when |to - from| is not a
    // multiple of 24 (|y - to| oscillates), which looped forever pushing events.
    let steps = (((to - from).abs() / 24.0).ceil() as u64).max(1);
    let step = (to - from) / steps as f64;
    let mut y = from;
    while (y - to).abs() > 1.0 {
        t += 16;
        y += step;
        out.push((t, ptr("move", x, y, t)));
    }
    // Hold still before lifting: the still samples (dy = 0) prune WebKit's 150 ms window, so
    // the release velocity is zero and there is no fling (the still case; WebKit's own rule,
    // ScrollAnimationKinetic.cpp:123-125 + the zero check at :163).
    for _ in 0..4 {
        t += 16;
        out.push((t, ptr("move", x, to, t)));
    }
    t += 16;
    out.push((t, ptr("up", x, to, t)));
    t
}

/// Run the loop over `data`: the loader hands it to the loop on the first poll (the loop's own
/// first frame is the empty-data build, exactly like the device before the first fetch lands).
fn run_with(mk: impl Fn() -> DashboardData + Send + Sync + 'static, queue: Vec<(u64, InputEvent)>, snap_at: Vec<u64>, secs: u64) -> (PixelHost, Summary) {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((1920, 1080), &fixtures).expect("live scene source");
    let loader: Loader = Arc::new(mk);
    let mut h = PixelHost { t: 0, queue, snap_at, first: None, boot: None, full: 0, last: Vec::new(), snaps: Vec::new(), rects: Vec::new() };
    let opts = RunOpts { port: None, seconds: Some(secs), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    (h, sum)
}

/// The wall clock the loop builds for (`epoch_ms` in the frame loop): a FIXED 12:00 local
/// (2026-11-25T12:00:00-06:00). Fixed, so the display modes (default ON) are idle: 12:00 is
/// outside the shipped 23→4 night window, and a clock that never advances never rolls a minute —
/// which is what keeps a >1 s run's frames byte-identical (the tests assert that).
fn wall_ms() -> i64 {
    NOW
}

/// Region rects + the clock's tick-damage envelope (digit + seconds/AM-PM boxes, both cadences).
fn geo(data: &DashboardData, epoch: i64) -> ([f32; 4], [f32; 4], [i32; 4]) {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((1920, 1080), &fixtures).expect("live scene source");
    let (sc, _) = src.build(data, epoch);
    let regs = regions::detect_scene(&sc, &[]);
    let pick = |n: &str| regs.iter().find(|r| r.name == n).expect("region").rect;
    let clock = regions::Clock::detect_scene(&sc).expect("clock");
    let ds = clock.tick_damage(true, [1920, 1080]).into_iter().chain(clock.tick_damage(false, [1920, 1080]));
    let c = ds.fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |a, d| {
        [a[0].min(d[0]), a[1].min(d[1]), a[2].max(d[2]), a[3].max(d[3])]
    });
    (pick("calendar"), pick("agenda"), c)
}

fn contain(a: [i32; 4], b: [i32; 4]) -> bool { a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3] }

fn irect(r: [f32; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32]
}

/// Pixels in `r` that differ from the page background (`bg` is the built scene's fill).
fn ink(frame: &[u8], r: [i32; 4], w: usize, bg: [u8; 3]) -> usize {
    let mut n = 0;
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let o = (y as usize * w + x as usize) * 4;
            if frame[o] != bg[0] || frame[o + 1] != bg[1] || frame[o + 2] != bg[2] { n += 1; }
        }
    }
    n
}

fn scene_bg(data: &DashboardData, epoch: i64) -> [u8; 3] {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((1920, 1080), &fixtures).expect("live scene source");
    let (sc, _) = src.build(data, epoch);
    let b = sc.bg_bytes();
    [b[0], b[1], b[2]]
}

/// (1) + (2): the calendar reaches its last week, and every scroll frame presents only the region.
#[test]
fn calendar_scrolls_to_the_last_week_with_region_damage_only() {
    let Some(_) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let now = wall_ms();
    let data = live_data(&z, now);
    let (cal, _agenda, clock) = geo(&data, now);
    let r = cal;
    let mut q = Vec::new();
    let mut t = 1_000;
    // Repeated full-height drags: `content_h` can exceed one viewport, so max is reached by more.
    for _ in 0..4 {
        t = drag(r, (r[3] - 12.0) as f64, (r[1] + 12.0) as f64, t, &mut q) + 200;
    }
    let (h, sum) = run_with(move || live_data(&z, now), q, vec![], t + 2_000);
    let scrolled = sum.scrolls.iter().find(|(n, _, _)| *n == "calendar").expect("calendar in summary");
    assert!(scrolled.1 > 10.0, "calendar never scrolled: {scrolled:?}");
    assert!((scrolled.1 - scrolled.2).abs() < 1.0, "did not reach max: {scrolled:?}");

    // The bottom band of the port (the last visible week) is painted, not blank.
    let w = 1920;
    let vp = irect(r);
    let band = [vp[0], vp[3] - 120, vp[2], vp[3] - 4];
    let n = ink(&h.last, band, w, scene_bg(&data, now));
    assert!(n > 2_000, "calendar at max scroll is blank: {n} non-bg px in {band:?}");

    // Damage: apart from a rebuild's own full present, only the calendar port (or the clock's
    // tick box) was ever presented — a scroll step never presents anything else.
    let cal = irect(r);
    // The clock's own tick box, generously: `rect_damage` pads the glyph box.
    let clock = [clock[0] - 64, clock[1] - 64, clock[2] + 64, clock[3] + 64];
    let fullc = [0, 0, 1920, 1080];
    assert!(h.full <= 3, "{} full-canvas presents for {} rebuilds", h.full, sum.rebuilds);
    let bad: Vec<_> = h.rects.iter().filter(|(_, d)| *d != fullc && !contain(cal, *d) && !contain(clock, *d)).collect();
    assert!(bad.is_empty(), "a scroll frame presented outside the region: {:?}", &bad[..bad.len().min(4)]);
}

fn hits(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// (3): agenda content is clipped to its viewport — nothing the agenda scroll presents may
/// damage the clock box.
#[test]
fn agenda_scroll_never_paints_over_the_clock() {
    let Some(_) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let now = wall_ms();
    let data = live_data(&z, now);
    let (_cal, agenda, clock) = geo(&data, now);
    let r = agenda;
    let mut q = Vec::new();
    // Start after the data rebuild (the first poll lands by ~200 ms), not before it.
    let t = drag(r, (r[3] - 12.0) as f64, (r[1] + 12.0) as f64, 1_000, &mut q);
    let (h, sum) = run_with(move || live_data(&z, now), q, vec![], t + 600);
    let s = sum.scrolls.iter().find(|(n, _, _)| *n == "agenda").expect("agenda");
    assert!(s.1 > 10.0, "agenda never scrolled: {s:?}");
    // Assert it on the HOST'S DAMAGE RECTS, not pixels across time: the loop repaints the clock's
    // own digits every second, and that tick legitimately rewrites pixels in the clock box. A
    // present touching the box is allowed only if it IS a tick's own damage, or a full rebuild.
    let cb = [clock[0] - 2, clock[1] - 2, clock[2] + 62, clock[3] + 2];
    let (w, fullc) = (1920usize, [0, 0, 1920, 1080]);
    let bad: Vec<_> = h.rects.iter()
        .filter(|(_, d)| *d != fullc && hits(*d, cb) && !contain(clock, *d)).collect();
    assert!(bad.is_empty(), "a present damaged the clock box outside a clock tick: {:?}",
        &bad[..bad.len().min(4)]);
    // ...and the scroll really did present damage of its own, so the gate above is not vacuous.
    let ap = irect(r);
    let n = h.rects.iter().filter(|(_, d)| *d != fullc && contain(ap, *d)).count();
    assert!(n > 5, "the agenda scroll presented no damage ({n})");
    // Pixels, tick-proof: mask the clock's glyph box (a tick repaints the identical text over
    // itself, double-blending edges by a level or two); the ring must be byte-equal.
    let first = h.boot.clone().expect("post-data frame");
    for y in cb[1]..cb[3] {
        for x in cb[0]..cb[2] {
            if x >= clock[0] && x < clock[2] && y >= clock[1] && y < clock[3] { continue; }
            let o = (y as usize * w + x as usize) * 4;
            assert_eq!(&first[o..o + 4], &h.last[o..o + 4], "pixel ({x},{y}) over the clock changed by the agenda scroll");
        }
    }
}

/// (4): down then back to 0 is byte-identical to the initial frame (no duplicated top entry).
#[test]
fn agenda_scroll_back_to_top_is_byte_identical() {
    let Some(_) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let now = wall_ms();
    let data = live_data(&z, now);
    let (_cal, agenda, clock) = geo(&data, now);
    let r = agenda;
    let mut q = Vec::new();
    let mut t = drag(r, (r[3] - 12.0) as f64, (r[1] + 12.0) as f64, 1_000, &mut q) + 400;
    // Back up well past the top: the rubber band settles at exactly 0.
    t = drag(r, (r[1] + 12.0) as f64, (r[3] - 12.0) as f64, t, &mut q) + 400;
    t = drag(r, (r[1] + 12.0) as f64, (r[3] - 12.0) as f64, t, &mut q) + 400;
    let (h, sum) = run_with(move || live_data(&z, now), q, vec![], t + 3_000);
    let s = sum.scrolls.iter().find(|(n, _, _)| *n == "agenda").expect("agenda");
    assert!(s.1.abs() < 0.01, "agenda did not return to the top: {s:?}");
    let first = h.boot.expect("post-data frame");
    assert_eq!(first.len(), h.last.len());
    // The clock's own ticks are not the agenda's business: compare everything else, and the
    // agenda port byte for byte.
    let cb = [clock[0] - 2, clock[1] - 2, clock[2] + 62, clock[3] + 2];
    let w = 1920;
    let in_cb = |i: usize| {
        let (x, y) = ((i / 4) % w, (i / 4) / w);
        x >= cb[0] as usize && x < cb[2] as usize && y >= cb[1] as usize && y < cb[3] as usize
    };
    let diff = first.iter().zip(&h.last).enumerate().filter(|(i, (a, b))| a != b && !in_cb(*i)).count();
    assert_eq!(diff, 0, "{diff} bytes differ from the initial frame after a return-to-top");
    let ap = irect(agenda);
    for y in ap[1]..ap[3] {
        let o = y as usize * w * 4 + ap[0] as usize * 4;
        assert_eq!(&first[o..o + (ap[2] - ap[0]) as usize * 4], &h.last[o..o + (ap[2] - ap[0]) as usize * 4],
            "row {y} of the agenda port differs after returning to the top");
    }
}

/// B12: the agenda scroll-edge fade must stay fixed in SCREEN space while content scrolls under
/// it (1.5.26: the base tier is a viewport-fixed `mask-image`, sidebar-weather-messages.css:207;
/// lite repaints the identical fade as a fixed `::after` overlay, lite-dashboard.css:38-49 — at
/// BOTH tiers nothing about the fade rides the scroll layer). Native: the fade is a compositor
/// fade painted after the layer blit (scene_build::fades, layers.rs), never an item.
///
/// Pixel probe: the agenda list's right-edge column. Titles/chips are left-aligned inside the
/// rows' padding, so under that column the content is only panel background plus the 1 px row
/// rule (`sidebar-weather-messages.css` `.agev` bottom border) — before and after a big scroll,
/// every band pixel is background unless a rule happens to cross the band, so the 22 px fade band
/// can only ever differ in a handful of 1 px rows. A fade that rode the scroll layer, or was
/// painted at the wrong screen rows, shifts every rule under a different gradient alpha and
/// smears content into the column — tens of differing rows. Pinned: at most 4 differing rows
/// (rule thickness + antialiasing) out of 22.
#[test]
fn agenda_scroll_keeps_the_fade_band_on_the_same_screen_rows() {
    let Some(_) = live() else { eprintln!("skip: fonts/fixtures absent"); return };
    let z = Zone::load_named("America/Chicago");
    let now = wall_ms();
    let data = live_data(&z, now);
    let (_cal, agenda, _clock) = geo(&data, now);
    let r = agenda;
    let mut q = Vec::new();
    // one full-viewport drag: settle well past the top of the list, no return.
    let t = drag(r, (r[3] - 12.0) as f64, (r[1] + 12.0) as f64, 1_000, &mut q) + 800;
    let (h, sum) = run_with(move || live_data(&z, now), q, vec![], t + 4_000);
    let s = sum.scrolls.iter().find(|(n, _, _)| *n == "agenda").expect("agenda");
    let d = s.1;
    let boot = h.boot.expect("post-data frame");
    let w = 1920usize;
    let ap = irect(r);
    // the 22 px band at the viewport bottom (scene_fades.rs pins the geometry/stops).
    let (x, top) = (ap[2] - 3, ap[3] - 22);
    let mut diff_rows: Vec<i32> = Vec::new();
    for y in top..ap[3] {
        let o = (y as usize * w + x as usize) * 4;
        if boot[o..o + 4] != h.last[o..o + 4] {
            diff_rows.push(y);
        }
    }
    assert!(d.abs() > 10.0, "agenda never scrolled (d={d}): the band test is vacuous");
    assert!(diff_rows.len() <= 4, "{}/22 rows of the fade band differ at x={x} after a {d:.0}px scroll — the fade moved with the layer / rows instead of staying fixed on screen: {diff_rows:?}", diff_rows.len());
}
