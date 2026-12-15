//! F2b — the clock must TICK ON SCREEN. The the dev device bug: STATS counted one frame per second
//! while the seconds digits never changed, because the seconds run is a `<sup class="ss">` that
//! lives OUTSIDE the `span.hm` digit box, and the tick damaged only the digit box (the seconds
//! damage rect was built from a `[x, y, w, h]` box read as `[x0, y0, x1, y1]`, so it came out
//! inverted and was dropped). The Xvfb evidence runs hid it: `--png` repaints the whole frame at
//! exit, so the dumped image always showed the current seconds.
//!
//! This drives the REAL loop (`kiosk::run`) with a virtual wall clock (`Host::epoch_ms`) and the
//! live builder in the device's configuration (lite, showSeconds on, 12-hour, US Central), then
//! compares PIXELS in the two boxes — the only thing the owner can see.
use std::sync::Arc;

use dashgo_kiosk::data::model::{Settings, Weather};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{regions, run, Host, LiveScene, Loader, RunOpts, SceneSource};
use dashgo_kiosk::time::tz::Zone;
use serde_json::json;
use tiny_skia::Pixmap;

struct Snap {
    t: u64,
    sup: Vec<u8>,
    hm: Vec<u8>,
}

/// A host with a virtual monotonic clock AND a virtual wall clock, snapshotting two crops of the
/// presented pixmap at every present.
struct TickHost {
    t: u64,
    base: i64,
    hm: [i32; 4],
    sup: [i32; 4],
    snaps: Vec<Snap>,
    rects: Vec<[i32; 4]>,
}

fn crop(pm: &Pixmap, r: [i32; 4]) -> Vec<u8> {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let r = [r[0].max(0), r[1].max(0), r[2].min(w), r[3].min(h)];
    let data = pm.data();
    let stride = pm.width() as usize * 4;
    let mut out = Vec::new();
    for y in r[1]..r[3] {
        let a = y as usize * stride + r[0] as usize * 4;
        let b = y as usize * stride + r[2] as usize * 4;
        out.extend_from_slice(&data[a..b]);
    }
    out
}

impl Host for TickHost {
    fn now_ms(&self) -> u64 { self.t }

    fn epoch_ms(&self) -> i64 { self.base + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        // The loader runs on its own thread: give it a moment, then advance virtual time.
        std::thread::sleep(std::time::Duration::from_micros(400));
        match timeout_ms {
            Some(ms) if ms > 0 => self.t += ms,
            _ => self.t += 1,
        }
        Vec::new()
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        self.rects.extend_from_slice(rects);
        let (hm, sup) = (self.hm, self.sup);
        self.snaps.push(Snap { t: self.t, hm: crop(pm, hm), sup: crop(pm, sup) });
    }
}

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    let root = std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let fixtures = std::path::Path::new(&root).join("fixtures/visual");
    Some(LiveScene::load((1920, 1080), &fixtures).expect("live scene source"))
}

/// The device's configuration: 1.5.26 lite profile, seconds shown, US Central, 12-hour.
fn device_data() -> DashboardData {
    let mut d = DashboardData::default();
    d.settings = Settings::from_value(&json!({
        "profile": "lite", "showSeconds": true, "clock24": false,
        "timezone": "America/Chicago", "locale": "en_GB",
    }));
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 61.0, "apparent_temperature": 59.0, "wind_speed_10m": 4.0,
                     "relative_humidity_2m": 55.0, "weather_code": 2 }
    }));
    d
}

fn irect(r: [f32; 4], vp: [i32; 2]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, (r[3].ceil() as i32).min(vp[1])]
}

#[test]
fn seconds_box_repaints_every_second_and_the_digits_once_a_minute() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    // Start 3 s before a minute boundary: 4 s of loop time crosses it (57,58,59,00,01).
    let base = 1_795_000_000_000i64;
    let base = base + (57 - z.local(base).sec as i64) * 1000;
    let data = device_data();

    // The two boxes the tick must cover, read from the build the loop itself will present.
    let (sc, _) = src.build(&data, base);
    let clock = regions::Clock::detect_scene(&sc).expect("built clock item");
    assert!(clock.sup_rect()[0] > clock.rect[0], "seconds sit right of the digit run");
    assert!(clock.sup_rect()[0] < clock.rect[2], "seconds start BEFORE the run's right edge (the PM suffix is not part of the digits)");
    let sb = clock.sup_rect();
    assert!(sb[2] > 20.0 && sb[3] > 8.0, "seconds box is a box, not a right edge: {sb:?}");
    let vp = [1920, 1080];
    // Digits only: the seconds `<sup>` sits inside the item's box (right after the digit run,
    // before the AM/PM suffix), so a crop to the run's right edge keeps HH:MM free of seconds.
    let hm = irect([clock.rect[0], clock.rect[1], clock.run_x1, clock.rect[3]], vp);
    let sup = [sb[0].floor() as i32 - 2, sb[1].floor() as i32 - 2,
               (sb[0] + sb[2]).ceil() as i32 + 2, (sb[1] + sb[3]).ceil() as i32 + 2];

    let mut host = TickHost { t: 0, base, hm, sup, snaps: Vec::new(), rects: Vec::new() };
    let loader: Loader = Arc::new(device_data);
    let opts = RunOpts { port: Some(1), seconds: Some(4300), scene: None, png: None, messages: None };
    let sum = run(&mut host, &opts, &mut src, Some(loader));

    assert!(sum.clock_ticks >= 3, "the loop ticked: {}", sum.clock_ticks);
    // One snapshot per present; keep the last one at each whole loop second after the rebuild.
    let mut by_sec: Vec<Snap> = Vec::new();
    for s in host.snaps.drain(..) {
        let sec = s.t / 1000;
        if by_sec.last().map(|p| p.t / 1000) == Some(sec) {
            *by_sec.last_mut().unwrap() = s;
        } else {
            by_sec.push(s);
        }
    }
    let ticks: Vec<&Snap> = by_sec.iter().filter(|s| s.t >= 1000).collect();
    assert!(ticks.len() >= 3, "at least three ticked seconds, got {}", ticks.len());

    // (1) the seconds box changes on EVERY tick — the frozen-seconds bug.
    for pair in ticks.windows(2) {
        assert_ne!(pair[0].sup, pair[1].sup,
            "seconds box pixels unchanged across the tick at t={}ms (frozen seconds)", pair[1].t);
    }
    // (2) the digit box only changes when the minute rolls over (2 of 3 boundaries here).
    let hm_changes = ticks.windows(2).filter(|p| p[0].hm != p[1].hm).count();
    assert!(hm_changes >= 1, "the minute rolled over inside the run and HH:MM repainted");
    assert!(hm_changes < ticks.len() - 1, "HH:MM did not repaint on the seconds-only ticks");
    // (3) the seconds damage reaches the seconds box, every tick.
    let sup_hits = host.rects.iter().filter(|r| r[0] <= sup[0] && r[2] >= sup[2] && r[1] <= sup[1]).count();
    assert!(sup_hits >= 3, "ticks present the seconds box (got {sup_hits}): {:?}", host.rects);
}

#[test]
fn a_seconds_tick_damages_both_clock_boxes_and_nothing_else_big() {
    // The geometry contract the loop relies on, without the loop: the tick's damage is the digit
    // box plus the seconds box, and the seconds box starts after the DIGIT run (not after the
    // `PM` suffix of a 12-hour build).
    let Some(mut src) = live() else { return };
    let data = device_data();
    let (sc, _) = src.build(&data, 1_795_000_000_000);
    let clock = regions::Clock::detect_scene(&sc).expect("clock");
    let vp = [1920, 1080];
    let d = clock.tick_damage(true, vp);
    assert_eq!(d.len(), 3, "digit box + seconds box + AM/PM box: {d:?}");
    assert!(d[0][2] <= clock.rect[2].ceil() as i32, "the digit damage stays in its box");
    assert!(d[1][0] >= clock.rect[0] as i32 && d[1][2] > d[1][0], "seconds damage is a real rect: {:?}", d[1]);
    assert!(d[1][0] < clock.rect[2] as i32, "seconds damage starts inside the digit run's right edge");
    assert!(d[1][2] <= vp[0] && d[1][3] <= vp[1], "and inside the frame");
    assert!(d[2][0] > d[1][2] - 3, "the AM/PM damage sits after the seconds box (G7): {d:?}");
    // showSeconds off: the digit box plus the AM/PM box (12-hour build; no seconds work)
    let off = clock.tick_damage(false, vp);
    assert_eq!(off.len(), 2, "no seconds damage when seconds are hidden: {off:?}");
}

/// The scene itself must still be a dashboard (guards against a vacuous tick-on-empty-scene test).
#[test]
fn the_tested_scene_really_has_a_clock() {
    let Some(mut src) = live() else { return };
    let (sc, _) = src.build(&device_data(), 1_795_000_000_000);
    let owners: Vec<&str> = sc.items.iter().filter_map(|i| i.owner.as_deref()).collect();
    assert!(owners.iter().any(|o| o.contains("span.hm")), "the clock run is built");
}

/// FX91: a SECONDS-ONLY tick must present the seconds box and nothing else of the clock. The
/// digit run and the AM/PM run are rebuilt from the same template with the same text, so their
/// pixels cannot have moved; damaging their boxes re-rastered a whole background region under
/// the clock every second (the tick's largest cost on the dev device). This drives the REAL loop
/// and reads the damage it hands the host: every tick strictly inside a minute presents only
/// rects inside the padded seconds box, and the tick that crosses the minute boundary still
/// presents the digit box (so the rule is "what changed", not "never the digits").
struct DmgHost { t: u64, base: i64, presents: Vec<(u64, Vec<[i32; 4]>)> }

impl Host for DmgHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.base + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        std::thread::sleep(std::time::Duration::from_micros(400));
        match timeout_ms {
            Some(ms) if ms > 0 => self.t += ms,
            _ => self.t += 1,
        }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        if !rects.is_empty() { self.presents.push((self.t, rects.to_vec())); }
    }
}

fn inside(r: [i32; 4], box_: [i32; 4]) -> bool {
    r[0] >= box_[0] && r[1] >= box_[1] && r[2] <= box_[2] && r[3] <= box_[3]
}

#[test]
fn a_seconds_only_tick_presents_the_seconds_box_and_not_the_digit_box() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let base0 = 1_795_000_000_000i64;
    // Three seconds before a minute boundary: the run crosses it once.
    let base = base0 + (57 - z.local(base0).sec as i64) * 1000;
    let data = device_data();
    let vp = [1920, 1080];
    let digit_of = |src: &mut LiveScene, at: i64| {
        let (sc, _) = src.build(&data, at);
        let c = regions::Clock::detect_scene(&sc).expect("built clock item");
        ([c.rect[0].floor() as i32, c.rect[1].floor() as i32, c.rect[2].ceil() as i32, c.rect[3].ceil() as i32],
         c.tick_damage_runs(false, true, false, vp)[0])
    };

    let mut host = DmgHost { t: 0, base, presents: Vec::new() };
    let loader: Loader = Arc::new(device_data);
    let opts = RunOpts { port: Some(1), seconds: Some(4300), scene: None, png: None, messages: None };
    let sum = run(&mut host, &opts, &mut src, Some(loader));

    assert!(sum.clock_ticks >= 3, "the loop ticked: {}", sum.clock_ticks);
    let ticks: Vec<(u64, Vec<[i32; 4]>)> = host.presents.iter().filter(|(t, _)| *t >= 1000 && *t % 1000 == 0).cloned().collect();
    assert!(ticks.len() >= 3, "at least three whole-second presents: {:?}", host.presents);
    let mut hm_ticks = 0;
    let mut sec_ticks = 0;
    for (t, rects) in &ticks {
        // The boxes for THIS tick's clock text (the run's width moves with the digits). The
        // seconds box is modelled from the CSS and the loop's clock was built for the digits the
        // scene carried, so allow the 1-px rounding between a rebuild and the live item.
        let (digit, allowed) = digit_of(&mut src, base + *t as i64);
        let allowed = [allowed[0] - 2, allowed[1] - 2, allowed[2] + 2, allowed[3] + 2];
        let covers_digits = rects.iter().any(|r| r[0] <= digit[0] + 1 && r[2] > digit[0] + 1);
        if covers_digits {
            hm_ticks += 1; // the minute rolled over: the digit box legitimately repaints
            continue;
        }
        sec_ticks += 1;
        assert!(!rects.is_empty(), "a seconds tick must present something at t={t}ms");
        for r in rects {
            assert!(inside(*r, allowed), "t={t}ms: damage {r:?} leaves the seconds box {allowed:?} (digit box {digit:?} must not repaint)");
        }
        let area: i64 = rects.iter().map(|r| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64).sum();
        let digit_area = (digit[2] - digit[0]) as i64 * (digit[3] - digit[1]) as i64;
        assert!(area * 4 < digit_area, "t={t}ms: a seconds tick damaged {area}px vs the digit box's {digit_area}px");
    }
    assert!(sec_ticks >= 2, "seconds-only ticks were measured: {sec_ticks}");
    assert_eq!(hm_ticks, 1, "exactly one tick crosses the minute boundary");
}
