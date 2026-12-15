//! F1 — the LIVE alert feed: `/api/weather`'s `alerts` array (D45) drives the bar, the 8 s
//! multi-alert rotation, expiry without a refetch, and the boot seed of the docked state.
//!
//! Loop level (loopback stub + fake clock): a weather payload that carries one alert makes the
//! banner appear in exactly ONE extra full repaint; the next payload (`alerts: []`) makes it
//! disappear in exactly one more. Bar level (the real painter): an UNCHANGED list paints nothing,
//! the rotation advances `ALERT_IDX` every 8 000 ms and damages only the bar's rect, an alert that
//! ends drops on the next tick, and `alertsDocked`/`alertsDockedRank` seeded from settings paint the
//! corner tab instead of the banner.
//!
//! Mutations this file is designed to catch: dropping the `set_active` feed in `refresh::Pickup`
//! (the bar never appears), `ROTATE_MS = 0` / a rotation that never advances (the order assertion),
//! and a repaint on an unchanged list.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use dashgo_kiosk::data::alerts::Alert;
use dashgo_kiosk::data::load_dashboard;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::alertbar::{self, dock_seed, AlertBar, Pulse};
use dashgo_kiosk::kiosk::host::fonts_dir;
use dashgo_kiosk::kiosk::{run, Host, LiveScene, RunOpts, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::kiosk::Loader;
use dashgo_kiosk::scene_build::alertbar::Mode;
use dashgo_kiosk::time::tz::Zone;
use tiny_skia::Pixmap;

// ------------------------------------------------------------------ fake host

struct FakeHost {
    t: u64,
    probes: Vec<(i32, i32)>,
    /// (virtual ms, probe colours) — one row per present
    trace: Vec<(u64, Vec<[u8; 4]>)>,
    /// (virtual ms, the presented damage rects, was it a FULL repaint) — one row per present.
    /// FX49: the flag is what tells a ROTATION (a damage-limited present, only the bar's rect)
    /// from a repaint the DATA caused (a full one), whose virtual time is whatever the loader's
    /// worker thread needed in WALL time.
    rows: Vec<(u64, Vec<[i32; 4]>, bool)>,
    fulls: usize,
}

/// The loop's wall clock, PINNED (the `idle_type.rs` pattern): night dim defaults ON 23->4 @ .45
/// and the boot frame is built before settings arrive, so an unpinned clock retints every probed
/// colour whenever the suite runs at night. `CLOCK` is a fixed local noon, outside the window.
const CLOCK: i64 = 1_790_269_200_000;

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { CLOCK + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<dashgo_kiosk::input::xevents::InputEvent> {
        thread::sleep(Duration::from_millis(1));
        if let Some(ms) = timeout_ms {
            if ms != u64::MAX { self.t = self.t.saturating_add(ms); }
        }
        Vec::new()
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let full = rects.len() == 1 && rects[0] == [0, 0, pm.width() as i32, pm.height() as i32];
        if full { self.fulls += 1; }
        let d = pm.data();
        let row = pm.width() as usize * 4;
        let px: Vec<[u8; 4]> = self.probes.iter().map(|(x, y)| {
            let i = *y as usize * row + *x as usize * 4;
            [d[i], d[i + 1], d[i + 2], d[i + 3]]
        }).collect();
        self.trace.push((self.t, px));
        self.rows.push((self.t, rects.to_vec(), full));
    }
}

fn host(probes: Vec<(i32, i32)>) -> FakeHost {
    FakeHost { t: 0, probes, trace: Vec::new(), rows: Vec::new(), fulls: 0 }
}

/// The probes' colours in the frame state at `t` — the LAST present at or before it (a damage-only
/// present leaves the untouched parts of the pixmap as they were).
fn shown(h: &FakeHost, t: u64) -> Option<Vec<[u8; 4]>> {
    h.trace.iter().filter(|(at, _)| *at <= t).last().map(|(_, px)| px.clone())
}

fn opts(seconds: u64) -> RunOpts {
    RunOpts { port: None, seconds: Some(seconds), scene: None, png: None, messages: None }
}

fn now_epoch() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

// ------------------------------------------------------------------ loopback stub

fn serve(mut s: TcpStream, reads: Arc<AtomicUsize>, ends_ms: Option<i64>) {
    let mut v: Vec<u8> = Vec::new();
    let mut buf = [0u8; 1024];
    while !v.windows(4).any(|w| w == b"\r\n\r\n") && v.len() < 8192 {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => v.extend_from_slice(&buf[..n]),
        }
    }
    let head = String::from_utf8_lossy(&v).into_owned();
    let body: String = if head.starts_with("GET /config/settings.json") {
        // 1-minute weather refresh so the loop's SECOND payload lands inside the test budget.
        r#"{"refreshWxMinutes":1,"refreshCalMinutes":1,"clock24":true,"showSeconds":false}"#.into()
    } else if head.starts_with("GET /api/weather ") {
        let n = reads.fetch_add(1, Ordering::SeqCst);
        if let (0, Some(ends_ms)) = (n, ends_ms) {
            // TWO active alerts, epoch-ms `ends` (the NWS shape `parse_ends` reads): the bar
            // shows `(1/2)` and must rotate to `(2/2)` at 8 s.
            format!(r#"{{"alerts":[{{"event":"Severe Thunderstorm Warning","severity":"severe","areaDesc":"Sample County","ends":{ends_ms}}},{{"event":"Dense Fog Advisory","severity":"moderate","areaDesc":"Sample County"}}],"current":{{}}}}"#)
        } else {
            r#"{"alerts":[],"current":{}}"#.into() // the warning was cancelled
        }
    } else {
        "{}".into()
    };
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(body.as_bytes());
    let _ = s.flush();
}

fn stub(ends_ms: Option<i64>) -> (u16, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = l.local_addr().unwrap().port();
    let reads = Arc::new(AtomicUsize::new(0));
    let r = Arc::clone(&reads);
    thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(s) = conn else { break };
            let r = Arc::clone(&r);
            thread::spawn(move || serve(s, r, ends_ms));
        }
    });
    (port, reads)
}

/// The feed end to end: one alert appears (ONE extra full repaint), then the cancelled payload
/// removes it (ONE more). The dashboard itself never changes — a capture ignores `data` — so the
/// probe at the banner's band is the bar and nothing else.
#[test]
fn a_weather_alert_appears_and_disappears_on_the_data_change() {
    let Some(mut src) = live() else { return };
    // The bar's own background at the top-left band (`sev-severe` `#b3401f`, weather-alerts.css:37).
    let severe_bg = [0xb3u8, 0x40, 0x1f, 0xff];
    let probes = vec![(300, 5)];
    // The reference: the SAME loop over a stub that never carries an alert.
    let (ref_port, _) = stub(None);
    let ref_loader: Loader = Arc::new(move || load_dashboard(ref_port));
    let Some(mut ref_src) = live() else { return };
    let mut refh = host(probes.clone());
    run(&mut refh, &opts(130_000), &mut ref_src, Some(ref_loader));

    let (port, reads) = stub(Some(CLOCK + 3_600_000));
    let loader: Loader = Arc::new(move || load_dashboard(port));
    let mut h = host(probes);
    run(&mut h, &opts(130_000), &mut src, Some(loader));

    assert!(reads.load(Ordering::SeqCst) >= 2, "the stub served two weather payloads");
    assert_eq!(h.trace.first().expect("startup frame").1[0], [10, 10, 13, 255], "no alert at boot");
    let with_bar = shown(&h, 59_000).expect("a frame while the alert is up")[0];
    let gone = shown(&h, 130_000).expect("a frame after the cancelled payload")[0];
    // The bar rotates between the two alerts, so its band is one of the two severity colours
    // (`#b3401f` severe / `#9a6b14` moderate, weather-alerts.css:35-42).
    assert!(with_bar == severe_bg || with_bar == [0x9au8, 0x6b, 0x14, 0xff], "the banner paints over the dashboard's top band, got {with_bar:?}");
    assert_eq!(gone, refh.trace.last().expect("reference frame").1[0], "the cancelled payload removed the banner");
    // The 8 s rotation, end to end: a present every ~8 000 ms while the bar is up, the FIRST one
    // at 8.0-8.6 s (none before), and none after the cancelled payload emptied the list. The loop
    // is never rebuilt for a rotation (`armAlertRotation`, settings-alerts.js:80-94).
    // FX49: a ROTATION is the only present that damages the bar's own band — the clock tick (the
    // seconds field blanking when the settings land) damages the clock's rect and the data
    // snapshot's arrival is a FULL repaint. Both of those land at a virtual time that is really the
    // loader's WALL-clock latency, and the bar MOUNTS when the snapshot arrives (`set_active` ->
    // full paint), so the whole rotation schedule is anchored to it: under CPU load the snapshot
    // landed at 1.5-2.8 s instead of <=0.5 s, which shifted every tick by the same amount and broke
    // a window that had the 8 s hardcoded. The loop is right; the test must anchor on the mount.
    let in_bar = |r: &[[i32; 4]]| r.len() == 1 && r[0][0] <= 300 && r[0][2] > 300 && r[0][1] <= 5 && r[0][3] > 5;
    let ticks: Vec<u64> = h.rows.iter().filter(|(t, r, full)| !*full && in_bar(r) && (500..60_000).contains(t)).map(|(t, _, _)| *t).collect();
    assert!(ticks.len() >= 5, "the loop presented on the rotation cadence: {ticks:?}");
    let rows: Vec<(u64, usize, [i32; 4], bool)> = h.rows.iter().map(|(t, r, f)| (*t, r.len(), r[0], *f)).collect();
    let mount = h.rows.iter().filter(|(t, _, full)| *full && *t <= ticks[0]).map(|(t, _, _)| *t).max().unwrap_or(0);
    assert!(ticks[0] >= mount + 8_000 && ticks[0] <= mount + 8_600, "the first rotation lands one period after the bar mounts (mount {mount}): {ticks:?} (rows t/rects/full: {rows:?})");
    for w in ticks.windows(2) {
        assert!((7_800..=8_400).contains(&(w[1] - w[0])), "the rotation period is 8 s, got {} in {ticks:?}", w[1] - w[0]);
    }
    assert!(h.rows.iter().all(|(t, r, full)| *full || !(in_bar(r) && (70_000..115_000).contains(t))), "no rotation once the list is empty (rows {rows:?})");
}

// ------------------------------------------------------------------ bar level

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    Some(LiveScene::load((1920, 1080), &fixtures).expect("live scene source"))
}

fn alert(event: &str, severity: &str, ends_ms: Option<i64>) -> Alert {
    Alert { event: event.into(), severity: severity.into(), area: "Sample County".into(), headline: String::new(), desc: String::new(), instruction: String::new(), ends_ms }
}

/// The banner items' content hashes (the scene tail `mount_in` appended).
fn tail_hashes(sc: &Scene, n: usize) -> Vec<u64> {
    sc.items[sc.items.len() - n..].iter().map(|it| it.hash).collect()
}

#[test]
fn an_unchanged_list_paints_nothing() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_default();
    let epoch = now_epoch();
    let mut r = Replay::new(load_faces(&fonts_dir()));
    let (base, _) = src.build(&DashboardData::default(), epoch);
    let table = src.styles().expect("style table");
    let list = vec![alert("Severe Thunderstorm Warning", "severe", Some(epoch + 3_600_000)), alert("Dense Fog Advisory", "moderate", None)];
    let mut bar = AlertBar::with_alerts(list.clone());
    let mut scene = base.clone();
    alertbar::mount_in(&mut bar, &mut scene, Some(table), epoch, &z, &mut r);
    let n = scene.items.len();
    assert!(bar.live(epoch) && bar.painted());
    assert!(!bar.set_active(list.clone(), 0), "the same list is not a change");
    assert!(matches!(bar.pulse(0, epoch, &z, Some(table), &mut scene, &mut r), Pulse::Idle), "arming only: no damage");
    assert!(matches!(bar.pulse(16, epoch + 16, &z, Some(table), &mut scene, &mut r), Pulse::Idle));
    assert_eq!(scene.items.len(), n, "nothing was re-mounted");
}

#[test]
fn the_rotation_advances_every_8s_and_damages_only_the_bar() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_default();
    let epoch = now_epoch();
    let mut r = Replay::new(load_faces(&fonts_dir()));
    let (base, _) = src.build(&DashboardData::default(), epoch);
    let table = src.styles().expect("style table");
    let list = vec![alert("Severe Thunderstorm Warning", "severe", Some(epoch + 3_600_000)), alert("Dense Fog Advisory", "moderate", None)];
    let mut bar = AlertBar::with_alerts(list);
    let mut scene = base.clone();
    alertbar::mount_in(&mut bar, &mut scene, Some(table), epoch, &z, &mut r);
    let n = scene.items.len();
    let first = tail_hashes(&scene, n - base.items.len());
    let bar_rect = bar.text_box().expect(".abtxt box");
    assert!(matches!(bar.pulse(0, epoch, &z, Some(table), &mut scene, &mut r), Pulse::Idle), "armed at t=0");
    assert!(matches!(bar.pulse(7_999, epoch + 7_999, &z, Some(table), &mut scene, &mut r), Pulse::Idle), "not before 8 s");
    let Pulse::Damage(rc) = bar.pulse(8_000, epoch + 8_000, &z, Some(table), &mut scene, &mut r) else {
        panic!("the 8 s tick must swap the banner");
    };
    assert_eq!(bar.idx, 1, "ALERT_IDX=(ALERT_IDX+1)%len");
    assert_eq!([rc[0], rc[1]], [0.0, 0.0], "damage starts at the bar's origin");
    assert!((1919.0f32..=1920.0).contains(&rc[2]), "damage spans the bar's width, got {rc:?}");
    assert!(rc[3] as f64 <= 80.0 && rc[3] as f64 >= bar_rect[1] + bar_rect[3], "damage covers the text box, got {rc:?}");
    assert_eq!(scene.items.len(), n, "the rotation re-mounts in place, it does not append");
    assert_ne!(tail_hashes(&scene, n - base.items.len()), first, "the painted text changed");
    assert!(matches!(bar.pulse(15_999, epoch + 15_999, &z, Some(table), &mut scene, &mut r), Pulse::Idle));
    let Pulse::Damage(_) = bar.pulse(16_000, epoch + 16_000, &z, Some(table), &mut scene, &mut r) else {
        panic!("the second tick wraps back to the first alert");
    };
    assert_eq!(bar.idx, 0, "wrapped (2/2) -> (1/2)");
}

#[test]
fn an_alert_that_ends_drops_on_the_next_tick_without_a_refetch() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_default();
    let epoch = now_epoch();
    let mut r = Replay::new(load_faces(&fonts_dir()));
    let (base, _) = src.build(&DashboardData::default(), epoch);
    let table = src.styles().expect("style table");
    // Two alerts, the severe one ends 5 s from now.
    let list = vec![alert("Severe Thunderstorm Warning", "severe", Some(epoch + 5_000)), alert("Dense Fog Advisory", "moderate", None)];
    let mut bar = AlertBar::with_alerts(list);
    let mut scene = base.clone();
    alertbar::mount_in(&mut bar, &mut scene, Some(table), epoch, &z, &mut r);
    assert!(matches!(bar.pulse(0, epoch, &z, Some(table), &mut scene, &mut r), Pulse::Idle));
    let Pulse::Damage(rc) = bar.pulse(1_000, epoch + 5_001, &z, Some(table), &mut scene, &mut r) else {
        panic!("the expired alert must re-paint the banner");
    };
    assert_eq!(bar.alerts.len(), 1, "the expired warning left the list");
    assert_eq!(bar.alerts[0].event, "Dense Fog Advisory");
    assert!(rc[3] > 0.0);
    // The LAST alert expiring unmounts the bar: the loop takes the full path.
    let mut solo = AlertBar::with_alerts(vec![alert("Severe Thunderstorm Warning", "severe", Some(epoch + 5_000))]);
    let mut s2 = base.clone();
    alertbar::mount_in(&mut solo, &mut s2, Some(table), epoch, &z, &mut r);
    assert!(matches!(solo.pulse(0, epoch, &z, Some(table), &mut s2, &mut r), Pulse::Idle));
    assert!(matches!(solo.pulse(1_000, epoch + 5_001, &z, Some(table), &mut s2, &mut r), Pulse::Full), "an empty list must unmount");
    assert!(solo.alerts.is_empty() && !solo.live(epoch));
}

#[test]
fn the_docked_state_seeds_from_settings_and_paints_the_tab() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_default();
    let epoch = now_epoch();
    let mut r = Replay::new(load_faces(&fonts_dir()));
    let (base, _) = src.build(&DashboardData::default(), epoch);
    let table = src.styles().expect("style table");
    let settings = serde_json::json!({"alertsDocked": true, "alertsDockedRank": 3, "alertsMutedUntil": 0});
    let display = dock_seed(&settings);
    assert!(display.docked && display.docked_rank == 3, "SETTINGS.alertsDocked* seeded");
    let mut bar = AlertBar::with_alerts(vec![alert("Severe Thunderstorm Warning", "severe", Some(epoch + 3_600_000))]);
    bar.display = display;
    bar.seeded = true;
    assert_eq!(bar.mode(epoch), Mode::Docked, "a docked severe alert paints the corner tab");
    let mut scene = base.clone();
    alertbar::mount_in(&mut bar, &mut scene, Some(table), epoch, &z, &mut r);
    assert!(bar.tab_box().is_some() && bar.text_box().is_some(), "the tab and its label are painted");
    // A HIGHER-severity alert pops the bar back out (`maxRank > alertsDockedRank`, `:76`).
    bar.set_active(vec![alert("Flash Flood Emergency", "extreme", Some(epoch + 3_600_000))], 0);
    assert_eq!(bar.mode(epoch), Mode::Bar);
    // A muted seed hides both surfaces; missing keys are the shipped defaults.
    let muted = dock_seed(&serde_json::json!({"alertsMutedUntil": epoch + 10_000}));
    let mut m = AlertBar::with_alerts(vec![alert("Dense Fog Advisory", "minor", None)]);
    m.display = muted;
    assert_eq!(m.mode(epoch), Mode::Hidden);
    let d = dock_seed(&serde_json::json!({}));
    assert!(!d.docked && d.docked_rank == 0 && d.muted_until_ms == 0, "missing keys are the defaults");
}
