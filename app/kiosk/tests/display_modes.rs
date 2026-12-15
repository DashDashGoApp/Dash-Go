#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3g-display — the two display modes the settings ledger marked UNMAPPED, as POST-COMPOSE
//! behaviours: night dim (`nightDim.start/end/level` + `nightDimEnabled`) and burn-in pixel shift
//! (`pixelShift` + `pixelShiftEnabled`).
//!
//! 1.5.26 behaviour matched (sources read, not inferred):
//! * `display-health.js:130-136` — `nightDimOpacity(hour,alerts)`: 0 when the switch is off, when
//!   `nightDim` is missing, when `level` is falsy or `>=1`, or outside the window; otherwise
//!   `max(0,min(.92,1-level))`. Window: `start>end ? (hour>=start||hour<end) : (hour>=start&&hour<end)`
//!   — WRAPS past midnight, start inclusive, end exclusive, `start===end` never active.
//! * `base.css:136-137` — the overlay is `#nightdim{position:fixed;inset:0;background:#000;
//!   opacity:var(--nightdim-opacity)}`, shown only when the opacity is > 0. Not a page filter.
//! * `display-health.js:146-165` — pixel shift is `body.style.transform="translate(x px,y px)"`,
//!   `SHIFT_PATTERN[step%20]` clamped to ±`max(1,pixelShift|0)`, one step per minute (`boot.js:122`).
//!   The background does NOT move with it (`body{background:var(--bg)}` propagates to the canvas),
//!   so the vacated strip shows the page background — the fill rule asserted below.
//!
//! Fixtures + a FIXED `now`: no test here reads the wall clock or the settings file.
use dashgo_kiosk::data::displaytype::{DisplayType, SHIFT_PATTERN};
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::kiosk::Host;
use dashgo_kiosk::kiosk::display_modes::Modes;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use dashgo_kiosk::time::tz::LocalTime;
use serde_json::json;
use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};

/// A fixed local time — every window/boundary assertion below names its own hour.
fn at(hour: u32, min: u32) -> LocalTime {
    LocalTime { year: 2026, month: 11, day: 25, hour, min, sec: 0, offset: -21_600, isdst: false }
}

fn fonts() -> Option<String> {
    let f = std::env::var("DASHGO_KIOSK_FONTS").ok();
    if f.is_none() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
    }
    f
}

/// The captured 1920x1080 dashboard: a real frame, so "byte-identical" means byte-identical.
fn scene() -> Scene {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json");
    let dl: serde_json::Value = serde_json::from_slice(&std::fs::read(p).expect("scene fixture")).expect("json");
    Scene::from_json(&dl)
}

#[derive(Default)]
struct Rec {
    frame: Option<Pixmap>,
    rects: Vec<[i32; 4]>,
}

impl Host for Rec {
    fn now_ms(&self) -> u64 { 0 }
    fn wait_input(&mut self, _t: Option<u64>) -> Vec<InputEvent> { Vec::new() }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        self.frame = Some(pm.clone());
        self.rects.extend_from_slice(rects);
    }
}

fn settings(v: serde_json::Value) -> Settings { Settings::from_value(&v) }

/// The shipped night window, switched on.
fn night_on() -> Settings {
    settings(json!({ "nightDimEnabled": true, "nightDim": { "start": 23, "end": 4, "level": 0.45 } }))
}
fn shift_on(px: i32) -> Settings {
    settings(json!({ "pixelShiftEnabled": true, "pixelShift": px }))
}

/// An 8x8 page: `bg` fill with a 2x2 `mark` block in the top-left corner (moves by whole pixels).
fn tile(bg: [u8; 4], mark: [u8; 4]) -> Pixmap {
    let mut pm = Pixmap::new(8, 8).unwrap();
    pm.fill(Color::from_rgba8(bg[0], bg[1], bg[2], 255));
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(mark[0], mark[1], mark[2], 255));
    pm.fill_rect(Rect::from_ltrb(0.0, 0.0, 2.0, 2.0).unwrap(), &p, Transform::identity(), None);
    pm
}

fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let i = (y as usize * pm.width() as usize + x as usize) * 4;
    let d = &pm.data()[i..i + 4];
    [d[0], d[1], d[2], d[3]]
}

/// (a) An absent settings payload resolves the SHIPPED defaults (both modes ON), but at a daytime
/// clock with no minute tick yet both are idle, so the presented frame is byte-identical: the same
/// pixmap, the same rects. An explicit `false` on both switches is the other way to that frame, and
/// the same harness at 01:10 (inside 23→4) must move the bytes — so the equality is not vacuous.
#[test]
fn default_modes_at_noon_are_byte_identical() {
    let Some(fdir) = fonts() else { return };
    let sc = scene();
    let bg = sc.bg_bytes();
    let mut r = Replay::new(load_faces(&fdir));
    r.paint(&sc);
    let painted = r.pm.clone();

    // DEFAULTS, pinned to a fixed daytime instant: no dim, and no shift step before the first tick.
    let mut dm = Modes::from_settings(&Settings::default(), &at(12, 0));
    assert_eq!((dm.dim(), dm.offset()), (0.0, (0, 0)), "at noon the shipped defaults are idle");
    assert_eq!(DisplayType::default(), dm.dt);
    assert!(dm.dt.night.enabled && dm.dt.shift.enabled, "…and both switches are ON");

    let full = [[0, 0, 1920, 1080]];
    let mut host = Rec::default();
    dm.present(&mut host, &mut r.pm, &full, bg);
    assert_eq!(r.pm.data(), painted.data(), "the frame pixmap must not be touched");
    assert_eq!(host.frame.expect("presented").data(), painted.data(), "the host gets the same bytes");
    assert_eq!(host.rects, full.to_vec(), "and the same rects");

    // A partial present is a verbatim passthrough too (the clock-tick path).
    let mut host = Rec::default();
    let dmg = [[1200, 40, 1700, 200]];
    dm.present(&mut host, &mut r.pm, &dmg, bg);
    assert_eq!(host.rects, dmg.to_vec());
    assert_eq!(r.pm.data(), painted.data());

    // The same passthrough from an explicitly disabled pair — the two ways to an untouched frame.
    let both_off = settings(json!({ "nightDimEnabled": false, "pixelShiftEnabled": false }));
    let mut off = Modes::from_settings(&both_off, &at(1, 10)); // 01:10 sits inside the shipped window
    assert_eq!((off.dim(), off.offset()), (0.0, (0, 0)), "an explicit false disables the mode");
    let mut r3 = Replay::new(load_faces(&fdir));
    r3.paint(&sc);
    off.present(&mut Rec::default(), &mut r3.pm, &full, bg);
    assert_eq!(r3.pm.data(), painted.data(), "both modes off must not touch the frame");

    // Control: the DEFAULTS at 01:10 DO change the bytes — so the equality above cannot pass by
    // the mode being dead code.
    let mut on = Modes::from_settings(&Settings::default(), &at(1, 10));
    let mut r2 = Replay::new(load_faces(&fdir));
    r2.paint(&sc);
    on.present(&mut Rec::default(), &mut r2.pm, &full, bg);
    assert!(r2.pm.data() != painted.data(), "the shipped default night dim must move the frame");
}

/// (b) A window containing the frame's clock dims to `1-level`, as a translucent black overlay:
/// the overlay's opacity, the blend it produces, and the `level` value domain (falsy / >= 1 off,
/// negative saturating on the 0.92 ceiling).
#[test]
fn night_window_dims_to_the_resolved_level() {
    let mut dm = Modes::from_settings(&night_on(), &at(1, 10)); // 01:10 = inside 23→4 (wrapped)
    assert_eq!(dm.dim(), 0.55_f32, "level 0.45 → a 0.55 black overlay (display-health.js:135)");

    let white = [255u8, 255, 255, 255];
    let mut pm = tile(white, white);
    let mut host = Rec::default();
    dm.present(&mut host, &mut pm, &[[0, 0, 8, 8]], white);
    let p = px(&pm, 5, 5);
    assert_eq!(p[3], 255, "the page stays opaque");
    assert!((p[0] as f64 - 255.0 * 0.45).abs() <= 1.0, "black at 0.55 leaves 45% of the page: {p:?}");
    assert_eq!(p[0], p[1], "a black overlay is neutral");
    assert_eq!(host.rects, vec![[0, 0, 8, 8]]);

    // The value domain: 1 (and above) disables, 0 disables, a negative level saturates at 0.92.
    let level = |v: serde_json::Value| settings(json!({ "nightDimEnabled": true, "nightDim": { "start": 23, "end": 4, "level": v } }));
    assert_eq!(Modes::from_settings(&level(json!(1)), &at(1, 0)).dim(), 0.0);
    assert_eq!(Modes::from_settings(&level(json!(0)), &at(1, 0)).dim(), 0.0);
    assert_eq!(Modes::from_settings(&level(json!(-0.5)), &at(1, 0)).dim(), 0.92_f32);
    // The switch itself: ON unless literally false (`!== false`), so an absent key dims…
    assert_eq!(Modes::from_settings(&settings(json!({ "nightDim": { "start": 23, "end": 4, "level": 0.45 } })), &at(1, 0)).dim(), 0.55);
    // …and an explicit false does not.
    assert_eq!(Modes::from_settings(&settings(json!({ "nightDimEnabled": false, "nightDim": { "start": 23, "end": 4, "level": 0.45 } })), &at(1, 0)).dim(), 0.0);
}

/// (c) The window's boundaries, including the wrap past midnight and the `start===end` empty case
/// — and the once-a-minute tick that first applies them at the minute the hour rolls over.
#[test]
fn window_boundary_and_wrap_are_respected() {
    let on = |s: i32, e: i32| settings(json!({ "nightDimEnabled": true, "nightDim": { "start": s, "end": e, "level": 0.45 } }));
    let wrapped = on(23, 4);
    for h in [23, 0, 1, 2, 3] {
        assert_eq!(Modes::from_settings(&wrapped, &at(h, 0)).dim(), 0.55, "wrapped window covers {h}:00");
    }
    for h in [4, 5, 12, 22] {
        assert_eq!(Modes::from_settings(&wrapped, &at(h, 0)).dim(), 0.0, "…and not {h}:00 (end exclusive)");
    }
    let day = on(8, 17);
    assert_eq!(Modes::from_settings(&day, &at(8, 0)).dim(), 0.55, "start hour is inclusive");
    assert_eq!(Modes::from_settings(&day, &at(16, 59)).dim(), 0.55);
    assert_eq!(Modes::from_settings(&day, &at(17, 0)).dim(), 0.0, "end hour is exclusive");
    assert_eq!(Modes::from_settings(&on(6, 6), &at(6, 0)).dim(), 0.0, "start===end is never active");

    // The tick: dim is decided at boot and re-decided once per minute, never per second.
    let mut dm = Modes::from_settings(&wrapped, &at(3, 59));
    assert_eq!(dm.dim(), 0.55);
    assert!(!dm.clock(&at(3, 59)), "a per-second tick inside the same minute changes nothing");
    assert!(dm.clock(&at(4, 0)), "the 04:00 tick closes the window…");
    assert_eq!(dm.dim(), 0.0, "…and the frame must be repainted undimmed");
    assert!(!dm.clock(&at(4, 0)));
}

/// (d) Pixel shift: the documented integer offset (pattern, wrap-back, ±clamp) and the frame move
/// itself — the whole frame translates and the vacated strip is the page background, because the
/// canvas background does not move with `body`'s transform.
#[test]
fn pixel_shift_moves_the_frame_and_fills_the_vacated_strip() {
    let d = DisplayType::from_settings(&shift_on(2));
    assert_eq!(d.shift.offset(0), (0, 0), "step 0 = the untranslated frame");
    assert_eq!(SHIFT_PATTERN[1], (1, 0));
    assert_eq!(d.shift.offset(1), (1, 0));
    assert_eq!(d.shift.offset(2), (2, 0));
    assert_eq!(d.shift.offset(3), (2, 1));
    assert_eq!(d.shift.offset(4), (2, 2));
    assert_eq!(d.shift.offset(10), (-2, 0));
    assert_eq!(d.shift.offset(19), (-1, -1));
    assert_eq!(d.shift.offset(20), (0, 0), "the 20-step loop returns to the origin");

    // The ±clamp: `Math.max(-maxPx,Math.min(maxPx,v))` for every step of the pattern.
    let one = DisplayType::from_settings(&shift_on(1)).shift;
    for s in 0..40u64 {
        let (x, y) = one.offset(s);
        let (px, py) = SHIFT_PATTERN[(s % 20) as usize];
        assert_eq!((x, y), (px.clamp(-1, 1), py.clamp(-1, 1)), "step {s} clamps to ±1");
    }
    // `0` still shifts by 1 px (`Math.max(1, pixelShift|0)`).
    assert_eq!(DisplayType::from_settings(&shift_on(0)).shift.max_px, 1);
    assert_eq!(DisplayType::from_settings(&shift_on(7)).shift.max_px, 7);
    // An empty payload ships the switch ON with the 2 px default; only `false` stops it.
    let shipped = DisplayType::from_settings(&settings(json!({}))).shift;
    assert_eq!((shipped.enabled, shipped.max_px), (true, 2), "settings-runtime.js:9 / config-defaults.js:111");
    assert_eq!(DisplayType::from_settings(&settings(json!({ "pixelShiftEnabled": false }))).shift.enabled, false);

    let (bg, mark) = ([10u8, 20, 30, 255], [200u8, 100, 50, 255]);
    let mut pm = tile(bg, mark);
    let mut dm = Modes::from_settings(&shift_on(2), &at(12, 0));
    assert_eq!(dm.offset(), (0, 0), "no transform before the first minute tick (boot.js:104 vs :122)");
    dm.clock(&at(12, 1)); // step 1 → (1,0)
    assert_eq!(dm.offset(), (1, 0));
    let mut host = Rec::default();
    dm.present(&mut host, &mut pm, &[[0, 0, 8, 8]], bg);
    let f = host.frame.clone().expect("presented");
    assert_eq!(px(&f, 0, 0), bg, "the vacated left column is the page background (the canvas does not translate)");
    assert_eq!(px(&f, 1, 0), mark, "the page moved +1 px in x");
    assert_eq!(px(&f, 3, 1), bg, "…and the 2x2 marker is now [1,0,3,2]");
    assert_eq!(px(&f, 2, 0), mark, "…the marker's right half lands on x=2");
    assert_eq!(px(&f, 3, 0), bg, "…and x=3 is the page again");
    assert_eq!(host.rects, vec![[0, 0, 8, 8]], "a shifted frame is presented whole");
    assert_eq!(px(&pm, 0, 0), mark, "the canonical frame is NOT mutated by the shift");

    // A partial present lands at rect+offset (the clock-tick path while shifted).
    let mut host = Rec::default();
    dm.present(&mut host, &mut pm, &[[4, 4, 6, 6]], bg);
    assert_eq!(host.rects, vec![[5, 4, 7, 6]], "damage is presented translated, not re-composited");
    assert_eq!(px(&host.frame.unwrap(), 5, 4), bg);

    // Step 20 comes back to the origin: the next full present is the untranslated frame again.
    for m in 2..=21u32 {
        dm.clock(&at(12, m));
    }
    assert_eq!(dm.offset(), (1, 0), "step 21 = pattern[1]");
    for m in 22..=40u32 {
        dm.clock(&at(12, m));
    }
    assert_eq!(dm.offset(), (0, 0), "40 minutes = step 40 = pattern[0]");
}

// ---------------------------------------------------------------------------------------------
// FX78: the burn-in shift keeps no frame-sized buffer. The FX73 algorithm (a frame-sized mirror,
// `display_modes::Modes::present` before FX78) is reproduced BELOW as the oracle, verbatim, and the
// in-place shift must present the same bytes at the same rects while holding only the strips it
// destroys. The oracle is never called by the product.
// ---------------------------------------------------------------------------------------------

/// `display_modes::shifted` before FX78 (the dest rect of `rc` translated and clipped).
fn oracle_shifted(rc: [i32; 4], off: (i32, i32), w: i32, h: i32) -> Option<[i32; 4]> {
    let d = [rc[0] + off.0, rc[1] + off.1, rc[2] + off.0, rc[3] + off.1];
    let d = [d[0].max(0), d[1].max(0), d[2].min(w), d[3].min(h)];
    (d[2] > d[0] && d[3] > d[1]).then_some(d)
}

/// `display_modes::move_rect` before FX78 (copy `rc` of `src` into `dst` at `rc+off`).
fn oracle_move_rect(src: &Pixmap, dst: &mut Pixmap, rc: [i32; 4], off: (i32, i32)) {
    let (w, h) = (dst.width() as i32, dst.height() as i32);
    let Some(d) = oracle_shifted(rc, off, w, h) else { return };
    let n = (d[2] - d[0]) as usize * 4;
    let stride = w as usize * 4;
    let (sd, dd) = (src.data(), dst.data_mut());
    for y in d[1]..d[3] {
        let sy = (y - off.1) as usize;
        let sx = (d[0] - off.0) as usize;
        let so = sy * stride + sx * 4;
        let dof = y as usize * stride + d[0] as usize * 4;
        dd[dof..dof + n].copy_from_slice(&sd[so..so + n]);
    }
}

/// The FX73 present: a frame-sized mirror, filled with `bg` on a whole-frame present.
fn oracle_present(pm: &Pixmap, rects: &[[i32; 4]], off: (i32, i32), bg: [u8; 4], whole: bool) -> (Pixmap, Vec<[i32; 4]>) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let full = [0, 0, w, h];
    let mut m = Pixmap::new(pm.width(), pm.height()).expect("mirror");
    if whole {
        m.fill(Color::from_rgba8(bg[0], bg[1], bg[2], 255));
        oracle_move_rect(pm, &mut m, full, off);
        return (m, vec![full]);
    }
    let mut moved = Vec::new();
    for rc in rects {
        oracle_move_rect(pm, &mut m, *rc, off);
        if let Some(d) = oracle_shifted(*rc, off, w, h) {
            moved.push(d);
        }
    }
    (m, moved)
}

/// The bytes `frame` holds inside `rc` (row by row), for an exact per-rect comparison.
fn rect_bytes(frame: &Pixmap, rc: [i32; 4]) -> Vec<u8> {
    let stride = frame.width() as usize * 4;
    let mut out = Vec::new();
    for y in rc[1]..rc[3] {
        let o = y as usize * stride + rc[0] as usize * 4;
        out.extend_from_slice(&frame.data()[o..o + (rc[2] - rc[0]) as usize * 4]);
    }
    out
}

/// FX78-3: at every offset of the shipped pattern, for a whole-frame and for four partial damage
/// sets, the in-place shift presents the SAME BYTES AT THE SAME RECTS as the frame-sized mirror did,
/// leaves the canonical frame byte-identical, and holds only the strips (never an 8.29 MB frame).
#[test]
fn the_in_place_shift_matches_the_frame_mirror_and_holds_only_strips() {
    let Some(fdir) = fonts() else { return };
    let sc = scene();
    let bg = sc.bg_bytes();
    let mut r = Replay::new(load_faces(&fdir));
    r.paint(&sc);
    let painted = r.pm.clone();
    let cases: [&[[i32; 4]]; 6] = [
        &[[0, 0, 1920, 1080]],                                  // the whole frame
        &[[600, 200, 1500, 300]],                               // one band (a scroll/lane damage)
        &[[0, 0, 300, 1080], [1700, 0, 1920, 1080]],            // two disjoint columns
        &[[0, 900, 200, 1080]],                                 // the frame's bottom-left corner
        &[[1780, 1000, 1920, 1080]],                            // …and its bottom-right (clip at the edge)
        &[[820, 380, 1100, 700], [830, 390, 1090, 690]],        // two overlapping rects
    ];
    let mut checks = 0;
    for step in 1..=20u32 {
        let mut dm = Modes::from_settings(&shift_on(2), &at(12, 0));
        for m in 1..=step {
            dm.clock(&at(12, m));
        }
        let off = dm.offset();
        if off == (0, 0) {
            continue; // the untranslated pass is the passthrough arm (covered above)
        }
        for case in cases {
            // (1) the WHOLE-FRAME present that follows a minute tick (dirty) — the mirror filled
            //     with the page background, the bytes the device shows every minute.
            let full = [[0, 0, 1920, 1080]];
            let mut dm_whole = Modes::from_settings(&shift_on(2), &at(12, 0));
            for m in 1..=step {
                dm_whole.clock(&at(12, m));
            }
            let mut before = r.pm.clone();
            let mut host = Rec::default();
            dm_whole.present(&mut host, &mut r.pm, &full, bg);
            assert_eq!(r.pm.data(), before.data(), "step {step} off {off:?}: the frame must be restored");
            let (oracle, rects) = oracle_present(&before, &full, off, bg, true);
            assert_eq!(host.rects, rects, "step {step}: the presented rects must match the mirror's");
            let got = host.frame.as_ref().expect("presented");
            for rc in &rects {
                assert_eq!(rect_bytes(got, *rc), rect_bytes(&oracle, *rc), "step {step} off {off:?} whole: presented bytes");
            }
            assert!(dm_whole.shift_bytes() <= 64 << 10, "the shift must hold strips, not a frame: {} B", dm_whole.shift_bytes());

            // (2) a PARTIAL present with `dirty` already consumed (the per-frame path).
            let mut host = Rec::default();
            dm.present(&mut host, &mut r.pm, case, bg); // consumes `dirty`
            let before = r.pm.clone();
            let mut host = Rec::default();
            dm.present(&mut host, &mut r.pm, case, bg);
            assert_eq!(r.pm.data(), before.data(), "step {step} off {off:?} case {case:?}: the frame must be restored");
            // `whole` also fires for a single rect that covers the frame — the product's rule.
            let covers = case.len() == 1 && case[0][0] <= 0 && case[0][1] <= 0 && case[0][2] >= 1920 && case[0][3] >= 1080;
            let (oracle, rects) = oracle_present(&before, case, off, bg, covers);
            assert_eq!(host.rects, rects, "step {step} case {case:?}: presented rects");
            let got = host.frame.as_ref().expect("presented");
            for rc in &rects {
                assert_eq!(rect_bytes(got, *rc), rect_bytes(&oracle, *rc), "step {step} off {off:?} case {case:?}: presented bytes");
            }
            assert!(dm.shift_bytes() <= 64 << 10, "case {case:?}: {} B held", dm.shift_bytes());
            checks += 1;
        }
    }
    assert!(checks >= 60, "the gate must actually run: {checks} presents compared");
    // Non-vacuity: the painted frame is the one the mirror gates use.
    assert_eq!(r.pm.data(), painted.data(), "no present may leave a pixel of the frame changed");
}