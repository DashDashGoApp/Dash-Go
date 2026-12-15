//! FX7 — a message fade must FOLLOW the lane across a sectionwise refresh.
//!
//! A rotation starts its fade with ABSOLUTE scene item indices (`MessageFade::begin` gets
//! `Lane::idxs`). A partial (G2) refresh swaps in a spliced scene and re-detects the lane, so
//! when a section BEFORE the lane changes its item count the lane's indices move. The in-flight
//! fade's tweens kept the old indices, which is the live-device crash:
//!
//! ```text
//! MSG swap #476 at 9246189ms fade=750ms
//! SCENE refresh #19 531.67ms items=1108 dirty=[calendar,clock,agenda,weather,chrome] damage=1 (partial)
//! thread 'main' panicked at src/anim/clock.rs:245:35:
//! index out of bounds: the len is 1109 but the index is 1109
//! ```
//!
//! Shrinking the scene before the lane is the panic. Growing it is the silent twin: the tweens
//! animate whatever item now sits at the old index — and the lane's own pixels come out of a
//! fade cache built for the PRE-refresh scene, so the refresh's new pixels under the lane are
//! reverted too (the item that moved into the lane box disappears).
//!
//! Harness: the real `kiosk::run` loop with a fake host (virtual clock, captured frames) and a
//! `SceneSource` whose `refresh` splices the synthetic scene with rows inserted/removed ahead of
//! the lane while `dirty` does NOT name the lane. All payloads are synthetic (privacy).
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{Messages, Settings};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::host::{Refresh, fonts_dir};
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::kiosk::overlay::compose;
use dashgo_kiosk::kiosk::rotator::lane_multiplier;
use dashgo_kiosk::kiosk::{Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

/// Midday wall clock (2026-06-08T17:33Z): no night dim, no burn-in shift, deterministic pin.
const T0: i64 = 1_781_050_400_000;
/// The message dwell — LONGER than a whole fade, so only one fade is ever in flight. The 60 s
/// data refresh interval is not a multiple of it: the second arrival lands 8 s into the fade that
/// started at 52.1 s (the in leg, 3 s past the text swap) — a genuine MID-fade retarget.
const DWELL_MS: i64 = 13_000;
/// The fade leg length (out 0..5 s, then the in leg with the new text 5..10 s).
const FADE_MS: i64 = 5_000;
/// The run: past the 60 s arrival and the fade's 62.1 s end — and short of the 65.1 s rotation.
///
/// FX52: the fade's own phase is the ROTATION's, which starts `DWELL_MS` after the settings that
/// carry `complimentSeconds` are adopted — the loop adopts the first data snapshot on the first
/// frame after it lands, so a worker that loses the scheduler race shifts every rotation AND the
/// fade's end by that lag. The window is therefore `2 s` of slack on both sides of the 62.1 s
/// end (the quiet gap between the fade and the next swap) instead of an absolute constant: the
/// end of the fade is read off the frames themselves (`FakeHost::last`), never assumed.
const RUN_MS: u64 = 64_600;
/// The refresh's own damage (a calendar/agenda re-render): a tall band that reaches the lane box,
/// so the refreshed pixels under the lane are real and a stale fade background is visible.
const DIRTY: [f32; 4] = [20.0, 800.0, 1800.0, 1000.0];

/// `DASHGO_KIOSK_STATE_DIR` is process-global (the rotator + lifecycle read it), so the two cases
/// run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "dgrun-fx7-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()
    ));
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

fn value_item(pos: i64, y: f64, text: &str, owner: &str) -> Value {
    json!({
        "k": "v", "op": 1.0, "pos": pos, "r": [60.0, y, 1800.0, 40.0],
        "ff": "dejavu sans", "fw": "400", "fs": 34.0, "ls": 0.0,
        "c": "rgb(255, 255, 255)", "text": text, "owner": owner, "ta": "center",
    })
}

/// A solid box painted at `r` (a calendar/agenda row).
fn box_item(pos: i64, r: [f64; 4], rgb: &str, owner: &str) -> Value {
    json!({
        "k": "b", "op": 1.0, "pos": pos, "r": r, "rad": [0.0, 0.0, 0.0, 0.0],
        "bg": rgb, "bw": [0.0, 0.0, 0.0, 0.0],
        "bs": ["none", "none", "none", "none"],
        "bc": ["rgba(0,0,0,0)", "rgba(0,0,0,0)", "rgba(0,0,0,0)", "rgba(0,0,0,0)"],
        "owner": owner,
    })
}

fn cal_row(pos: i64, y: f64) -> Value {
    box_item(pos, [40.0, y, 300.0, 40.0], "rgb(200, 40, 40)", &format!("#calwrap>div.calrow[{y}]"))
}

/// The dashboard as the source `build`s it: two calendar rows above the lane, the lane (two line
/// items), one agenda row below it.
fn base_scene() -> Scene {
    let items = vec![
        cal_row(10, 40.0),
        cal_row(20, 90.0),
        value_item(30, 900.0, "Message one", "#comptext[1]>span[0]"),
        value_item(40, 940.0, "", "#comptext[1]>span[1]"),
        box_item(50, [40.0, 1000.0, 300.0, 40.0], "rgb(40, 40, 200)", "#agenda>div.row[0]"),
    ];
    Scene::from_json(&json!({ "bodyBg": "rgb(10, 10, 13)", "items": items }))
}

/// The colour of the two rows the GROWING scene inserts ahead of the lane. They are laid out
/// INSIDE the lane box (x 60..660, the lane's first two line slots), so a fade that still holds
/// the old lane indices animates THEM and the damage clipping cannot hide it.
const GROWN_ROWS: [(f64, [u8; 3], &str); 2] = [
    (900.0, [180, 180, 60], "rgb(180, 180, 60)"),
    (940.0, [60, 180, 180], "rgb(60, 180, 180)"),
];

/// The spliced scene of the sectionwise refresh: `extra` rows INSERTED before the lane when
/// positive (the calendar grew), rows REMOVED before it when negative (the agenda shrank, at most
/// the two the base scene has). The lane's own items are the same two slots either way.
/// `extra == 0` is the RESTYLE splice: the same item count (the lane does not move), but the
/// second calendar row is re-laid INSIDE the lane box — the refresh changes pixels under the lane
/// without touching the fade cache's key, so only an explicit invalidation keeps them.
fn spliced_scene(extra: i64) -> Scene {
    let mut items: Vec<Value> = Vec::new();
    let mut pos = 10;
    if extra > 0 {
        items.push(cal_row(pos, 40.0));
        items.push(cal_row(pos + 10, 90.0));
        pos += 20;
    } else if extra == 0 {
        let (y, _, c) = GROWN_ROWS[0];
        items.push(cal_row(pos, 40.0));
        items.push(box_item(pos + 10, [60.0, y, 600.0, 40.0], c, "#calwrap>div.calrow[restyled]"));
        pos += 20;
    }
    for k in 0..extra.max(0) as usize {
        let (y, _, c) = GROWN_ROWS[k.min(GROWN_ROWS.len() - 1)];
        items.push(box_item(pos, [60.0, y, 600.0, 40.0], c, &format!("#calwrap>div.overflow[{k}]")));
        pos += 10;
    }
    items.push(value_item(pos, 900.0, "Message one", "#comptext[1]>span[0]"));
    items.push(value_item(pos + 10, 940.0, "", "#comptext[1]>span[1]"));
    items.push(box_item(pos + 20, [40.0, 1000.0, 300.0, 40.0], "rgb(40, 40, 200)", "#agenda>div.row[0]"));
    Scene::from_json(&json!({ "bodyBg": "rgb(10, 10, 13)", "items": items }))
}

fn lane_of(sc: &Scene) -> Lane {
    Lane::detect_scene(sc, &sb_fit(1920.0, 1080.0)).expect("the synthetic scene carries the lane")
}

/// The scene source under test: `build` = the dashboard, the FIRST `refresh` = the same scene
/// (dirty `lane`, which arms the rotation), every later one = the spliced scene with `dirty`
/// naming only `calendar` — never the lane.
struct Splice {
    extra: i64,
    calls: usize,
}

impl SceneSource for Splice {
    fn build(&mut self, _d: &DashboardData, _epoch: i64) -> (Scene, f64) { (base_scene(), 1.0) }
    fn refresh(&mut self, _d: &DashboardData, _epoch: i64) -> Option<Refresh> {
        self.calls += 1;
        let (scene, dirty) = if self.calls == 1 {
            (base_scene(), vec![("lane", [60.0, 890.0, 1860.0, 990.0])])
        } else {
            (spliced_scene(self.extra), vec![("calendar", DIRTY)])
        };
        Some(Refresh { scene, ms: 2.0, dirty })
    }
}

/// One presented frame: its virtual time, the damage rects, and a copy of the frame buffer.
struct Frame {
    t: u64,
    px: Vec<u8>,
    w: u32,
    rects: Vec<[i32; 4]>,
}

struct FakeHost {
    t: u64,
    epoch: i64,
    /// FX52: set once a loader answer exists (see `settle`).
    fetches: Arc<Fetches>,
    /// the lane box: a present reaching outside it is the refresh's own damage, not a fade step
    lane: [i32; 4],
    /// the present that carried the 60 s refresh (the baseline the fade starts from) ...
    mid: Option<Frame>,
    /// ... and the last fade step before `FADE_END` (the new message's final state)
    last: Option<Frame>,
    /// every present's time + damage (the "damage stays inside the lane" check)
    times: Vec<(u64, Vec<[i32; 4]>)>,
}

/// FX52 — the loader's answers are not ordered against this fake clock, which advances a whole
/// deadline per 300 us of real time. The rotation's phase (hence the fade's end) is a function of
/// when the FIRST snapshot is adopted, and the refresh that re-points the fade in flight is the
/// second one; so the host holds the clock for both instead of assuming either arrived by a
/// virtual deadline.
#[derive(Default)]
struct Fetches {
    answers: std::sync::atomic::AtomicUsize,
}

impl Fetches {
    fn answers(&self) -> usize {
        self.answers.load(std::sync::atomic::Ordering::Acquire)
    }
    /// No virtual time passes until the fetch this loop started has answered (bounded, so a
    /// broken loader fails the case instead of hanging it).
    fn settle(&self, want: usize) {
        let wall = std::time::Instant::now();
        while self.answers() < want {
            assert!(wall.elapsed() < std::time::Duration::from_secs(20), "the loader never answered ({want} snapshots)");
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    }
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.epoch }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        // FX52: the BOOT snapshot carries `complimentSeconds`, and the loop fixes the rotation's
        // phase from the frame that adopts it — the whole flake. So no virtual time passes until
        // that answer exists. The 60 s refresh needs no gate of its own: it only has to land in
        // the 2.1 s+ of in-leg that is left, and `last` is read off the frames.
        if limit > self.t {
            self.fetches.settle(1);
        }
        std::thread::sleep(std::time::Duration::from_micros(300)); // let the fetch thread run
        if limit != u64::MAX { self.t = limit; }
        Vec::new()
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        self.times.push((self.t, rects.to_vec()));
        let f = || Frame { t: self.t, px: pm.data().to_vec(), w: pm.width(), rects: rects.to_vec() };
        let l = self.lane;
        let full = rects.iter().any(|r| r[2] - r[0] >= 1900 && r[3] - r[1] >= 1060);
        let inside = |r: &[i32; 4]| r[0] >= l[0] && r[1] >= l[1] && r[2] <= l[2] && r[3] <= l[3];
        let outside = !full && rects.iter().any(|r| !inside(r));
        if self.t >= 60_000 && outside && self.mid.is_none() { self.mid = Some(f()); }
        // FX52: the fade's last step is the LAST lane-only present after the refresh — the next
        // rotation is past `RUN_MS`, so nothing else can paint inside the lane box before the run
        // ends. Reading the end off the frames keeps the assertion exact whatever the phase.
        if self.mid.as_ref().is_some_and(|m| self.t > m.t) && !full && !rects.is_empty() && rects.iter().all(inside) {
            self.last = Some(f());
        }
    }
}

fn data(texts: &[&str]) -> DashboardData {
    let mut d = DashboardData::default();
    let mut m = Messages::compliments_from_value(&json!({
        "total": texts.len(),
        "messages": texts.iter().map(|t| json!({ "text": t, "origin": "custom" })).collect::<Vec<_>>(),
    }));
    m.raw_message_cache = json!({ "items": [] });
    d.messages = m;
    d.settings = Settings::from_value(&json!({
        "complimentSeconds": DWELL_MS / 1000,
        "complimentMaxSeconds": 20,
        "complimentFadeMs": FADE_MS,
        "refreshCalMinutes": 1,
        "refreshWxMinutes": 1,
    }));
    d.events.raw = json!({ "events": [] });
    d
}

/// Exactly two messages: the picker's cooldown drops the one just shown while any other remains
/// (`fairMessageCandidates`), so consecutive rotations ALTERNATE — which is what makes "the lane
/// shows the NEW message, not the old one" a meaningful pixel assertion.
const TEXTS: [&str; 2] = ["Message one", "Message two"];

/// Drive the real loop once with `extra` rows spliced in (or removed) ahead of the lane.
/// Returns the host's frames, the spliced scene and the message the last rotation picked.
fn drive(tag: &str, extra: i64) -> (FakeHost, Scene, String) {
    let dir = tmpdir(tag);
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &dir) };
    let set = TEXTS;
    let fetches = Arc::new(Fetches::default());
    let gate = Arc::clone(&fetches);
    let loader: Loader = Arc::new(move || {
        let d = data(&set);
        gate.answers.fetch_add(1, std::sync::atomic::Ordering::Release);
        d
    });
    let mut src = Splice { extra, calls: 0 };
    let lane0 = lane_px(&lane_of(&base_scene()));
    let mut h = FakeHost { t: 0, epoch: T0, fetches, lane: lane0, mid: None, last: None, times: Vec::new() };
    let opts = RunOpts { port: None, seconds: Some(RUN_MS), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    let n = sum.msg_texts.len();
    assert!(n >= 2 && sum.msg_texts[n - 1] != sum.msg_texts[n - 2],
        "the last two rotations must differ, else the pixel assertion cannot tell them apart: {:?}",
        sum.msg_texts);
    (h, spliced_scene(extra), sum.msg_texts[n - 1].clone())
}

/// Do two RGBA frames differ anywhere inside (or outside) `r`?
fn same_px(a: &[u8], b: &[u8], w: usize, r: [i32; 4], inside: bool) -> bool {
    let h = (a.len() / (w * 4)) as i32;
    for y in 0..h {
        for x in 0..w as i32 {
            let in_r = x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
            if in_r != inside { continue; }
            let o = ((y as usize * w + x as usize) * 4) as usize;
            if a[o..o + 4] != b[o..o + 4] { return false; }
        }
    }
    true
}

fn same_region(a: &Frame, b: &Frame, r: [i32; 4], inside: bool) -> bool {
    same_px(&a.px, &b.px, a.w as usize, r, inside)
}

/// The bounding box of pixels that differ (the failure evidence).
fn diff_bbox(a: &[u8], b: &[u8], w: usize) -> String {
    let h = (a.len() / (w * 4)) as i32;
    let (mut u, mut n) = ([i32::MAX, i32::MAX, i32::MIN, i32::MIN], 0u32);
    for y in 0..h {
        for x in 0..w as i32 {
            let o = ((y as usize * w + x as usize) * 4) as usize;
            if a[o..o + 4] != b[o..o + 4] {
                u = [u[0].min(x), u[1].min(y), u[2].max(x), u[3].max(y)];
                n += 1;
            }
        }
    }
    format!("{n} px differ in {u:?}")
}

/// The lane box in pixels, rounded OUTWARD (a text's AA ring must never fall outside it).
fn lane_px(l: &Lane) -> [i32; 4] {
    [l.rect[0].floor() as i32 - 2, l.rect[1].floor() as i32 - 2, l.rect[2].ceil() as i32 + 2, l.rect[3].ceil() as i32 + 2]
}

/// The pixel at `(x, y)` of a frame, as RGB.
fn px_at(f: &Frame, x: i32, y: i32) -> [u8; 3] {
    let o = ((y as usize * f.w as usize + x as usize) * 4) as usize;
    [f.px[o], f.px[o + 1], f.px[o + 2]]
}

/// A full paint of the spliced scene showing `text` in the lane: the frame the fade must land on.
fn expected_lane_paint(text: &str, spliced: &Scene, lane: &Lane, mult: f64) -> Vec<u8> {
    let mut rp = Replay::new(load_faces(&fonts_dir()));
    let items = lane.items_plan(&mut rp, text, false, mult);
    let sc = compose(spliced, &[], None, "", "", "", &items, Some(lane));
    rp.paint(&sc);
    rp.pm.data().to_vec()
}

/// The assertions shared by both growth directions.
fn assert_fade_followed_the_lane(h: &FakeHost, lane: &Lane, spliced: &Scene, text: &str, mult: f64, rows: &[(f64, [u8; 3], &str)]) {
    let lp = lane_px(lane);
    let mid = h.mid.as_ref().expect("the frame the 60 s refresh presented");
    let after = h.last.as_ref().expect("the fade's final in-leg step");

    // 1. Nothing outside the lane box moved during the fade (a non-lane item was NOT faded).
    assert!(
        same_region(mid, after, lp, false),
        "the fade painted OUTSIDE the lane box {lp:?} (a non-lane item was faded): {}",
        diff_bbox(&mid.px, &after.px, mid.w as usize)
    );

    // 2. The refreshed rows the scene grew INSIDE the lane box are still on screen: a fade
    //    background cached for the pre-refresh scene (or a tween aimed at their old index)
    //    erases them.
    for (y, rgb, _) in rows {
        let (x, yy) = (100, *y as i32 + 10);
        assert_eq!(px_at(mid, x, yy), *rgb, "precondition: the refresh painted the new row at ({x},{yy})");
        assert_eq!(
            px_at(after, x, yy), *rgb,
            "the calendar row the scene grew into the lane box at y={y} was faded away ({x},{yy})"
        );
    }

    // 3. The lane itself reaches the NEW message's final state — not the old text, and not a
    //    blend of the two (the stale-index twin paints the new text at the OLD slot while the
    //    lane's own slots keep the old text).
    let want = expected_lane_paint(text, spliced, lane, mult);
    assert!(
        same_px(&after.px, &want, after.w as usize, lp, true),
        "the lane does not show the new message {text:?} after the fade: {}",
        diff_bbox(&after.px, &want, after.w as usize)
    );

    // 4. Every present between the refresh and the end of the fade is a lane-only fade step.
    for (t, rects) in h.times.iter().filter(|(t, _)| *t > mid.t && *t <= after.t) {
        for r in rects {
            if r[2] - r[0] >= 1900 && r[3] - r[1] >= 1060 { continue; } // full-frame present
            assert!(
                r[0] >= lp[0] && r[1] >= lp[1] && r[2] <= lp[2] && r[3] <= lp[3],
                "fade frame at t={t} presented {r:?}, outside the lane box {lp:?}"
            );
        }
    }
}

#[test]
fn a_shrinking_scene_ahead_of_the_lane_does_not_panic_the_fade() {
    let _g = serial();
    let (h, spliced, text) = drive("shrink", -2);
    // 5 items -> 3: the lane's indices move [2,3] -> [0,1] and the stale tweens are out of range
    assert_eq!(spliced.items.len(), 3, "the shrunk scene drops both rows above the lane");
    let lane = lane_of(&spliced);
    assert_fade_followed_the_lane(&h, &lane, &spliced, &text, lane_multiplier(&data(&TEXTS).settings), &[]);
}

#[test]
fn a_refresh_that_repaints_under_an_unmoved_lane_is_not_reverted_by_the_fade_cache() {
    let _g = serial();
    let (h, spliced, text) = drive("restyle", 0);
    assert_eq!(spliced.items.len(), 5, "the restyle keeps the item count");
    let lane = lane_of(&spliced);
    assert_eq!(lane.idxs, vec![2, 3], "the lane did not move: the fade cache's key is unchanged");
    assert_fade_followed_the_lane(&h, &lane, &spliced, &text, lane_multiplier(&data(&TEXTS).settings), &GROWN_ROWS[..1]);
}

#[test]
fn a_growing_scene_ahead_of_the_lane_fades_the_lane_not_the_old_index() {
    let _g = serial();
    let (h, spliced, text) = drive("grow", 2);
    // 5 items -> 7: the lane's indices move [2,3] -> [4,5] and 2,3 are the new calendar rows
    assert_eq!(spliced.items.len(), 7, "the grown scene adds both rows above the lane");
    let lane = lane_of(&spliced);
    assert_eq!(lane.idxs, vec![4, 5], "the lane moved down by the two inserted rows");
    assert_fade_followed_the_lane(&h, &lane, &spliced, &text, lane_multiplier(&data(&TEXTS).settings), &GROWN_ROWS);
}
