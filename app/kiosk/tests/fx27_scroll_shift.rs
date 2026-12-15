#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX27 — SCROLL STEP PIXELS: the gate for "a scroll step costs a band, not the port".
//!
//! Two facts this file holds, both on the surface the owner reported (the weather day popup's
//! `Show hourly` body):
//!
//! 1. **A step is exact.** The loop's own step path (`surfpaint::step_paint`: base pass, alert bar,
//!    surface over the damage) leaves the port byte-identical to a FULL paint of the same state —
//!    with the texture shift OFF and with it ON. This is the invariant every faster step has to
//!    preserve; it is asserted here over the whole port for a run of alternating ±24 px steps (and
//!    for a fractional step, whose damage is nobody's band).
//! 2. **The port is a pure integer TRANSLATION.** Scrolling by an integer number of pixels moves
//!    the port's pixels by that many rows and nothing else: everything that differs between two
//!    offsets is inside the rows the move vacates, plus the rows where the port's own bottom clip
//!    edge cuts a card — which is why a texture-shift step repaints those rows and no others
//!    (`kiosk::popscroll::shift_plan`). This is the property FX27's cheap step rests on; if it ever
//!    stops holding, that lever is void, not merely slow.
//!
//! ## What "a full paint" means here (FX27b — this was the 631-row failure)
//! A full frame of a composed scene is **`Replay::paint`**. That single shipped call is the
//! reference below; the step is `surfpaint::step_paint`, the loop's own call sequence, so the gate
//! drives the loop's code and cannot drift from it.
//!
//! The FX27 walker compared against a hand replay of the loop's REBUILD pass — `paint` ->
//! `blit_all` -> `paint_fades` -> `repaint_over` — and reported 631 of 791 port rows differing. Two
//! separate faults produced that number:
//!
//! * **the comparison direction was inverted.** A positive `scrollTop` step moves the content UP
//!   (`ScrollBox::dy` = base - offset), so the shifted frame's row `y` is the previous frame's row
//!   `y + s`. The walker tested `y - s` (the picture of a step the other way), which differs over
//!   most of the port: 276 208 px wrong way round vs 2 676 px (0.265 % of the compared rows) the
//!   right way on the same pair of frames — and 0.265 % is the figure FX27's probe had measured.
//! * **the reference was not a full paint.** The rebuild pass re-applies three steps `paint` has
//!   already done (re-blit every layer at its live top, the fades, the surface over the whole
//!   frame). With no region scrolled they are pixel-redundant EXCEPT where the surface is
//!   translucent — the panel's rounded bottom corners over the scrim — where the layer blit shows
//!   instead of the direct paint: 1 241 px of a 1920x1080 frame, identical with the shift on and
//!   off (FX23 records the same artifact). That is a property of the rebuild pass, not of a step,
//!   and no step can reproduce it: `surfpaint::full_paint` documents it at the definition.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{layers, regions, surfpaint, wxpop};
use dashgo_kiosk::render::{diff_damage, load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (u32, u32) = (1920, 1080);

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn vis(rel: &str) -> std::path::PathBuf {
    root().join("fixtures/visual").join(rel)
}
fn json(p: &std::path::PathBuf) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn int(r: [f32; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32]
}

fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// One forecast day with 24 synthetic hourly rows — the expanded `Show hourly` list.
fn wx_data(hours: usize) -> DashboardData {
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    let mut w = serde_json::Map::new();
    w.insert("time".into(), serde_json::json!(["2026-11-25"]));
    w.insert("weather_code".into(), serde_json::json!([61]));
    w.insert("temperature_2m_max".into(), serde_json::json!([44.6]));
    w.insert("temperature_2m_min".into(), serde_json::json!([31.2]));
    w.insert("apparent_temperature_max".into(), serde_json::json!([38.0]));
    w.insert("precipitation_probability_max".into(), serde_json::json!([60.0]));
    w.insert("precipitation_sum".into(), serde_json::json!([3.0]));
    w.insert("wind_speed_10m_max".into(), serde_json::json!([12.4]));
    w.insert("uv_index_max".into(), serde_json::json!([4.0]));
    w.insert("sunrise".into(), serde_json::json!(["2026-11-25T06:52"]));
    w.insert("sunset".into(), serde_json::json!(["2026-11-25T16:31"]));
    let mut d = DashboardData::default();
    d.settings.raw = serde_json::json!({ "timezone": "America/Chicago" });
    d.weather.raw = serde_json::json!({
        "daily": w,
        "hourly": {
            "time": time,
            "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours],
        },
    });
    d
}

struct Rig {
    scene: Scene,
    regs: Vec<regions::Region>,
    lyr: layers::Layers,
    slot: OverlaySlot,
    body: [i32; 4],
}

/// The composed frame the loop paints.
fn composed(rig: &Rig) -> Scene {
    overlay::compose_over(&overlay::compose(&rig.scene, &rig.regs, None, "", "", "", &[], None), &rig.slot)
}
/// THE reference frame: a full paint of the composed scene, in one shipped call.
fn full_ref(rp: &mut Replay, rig: &Rig) -> Scene {
    let c = composed(rig);
    rp.paint(&c);
    // The frame's port pixels are now a paint of THIS build at THIS offset: claim exactly what the
    // loop's `repaint_over` claims after its own full paint, so the next step may shift from it.
    if let Some(o) = rig.slot.active() {
        if let Some(sb) = o.scroll() {
            o.paint_rec().note(o.items(), sb.offset);
        }
    }
    c
}
/// The port's own rows out of the frame, as raw RGBA.
fn port_rows(rp: &Replay, body: [i32; 4]) -> Vec<u8> {
    let (w, x0, x1) = (rp.pm.width() as usize, body[0].max(0) as usize, body[2].min(rp.pm.width() as i32) as usize);
    let mut v = Vec::with_capacity((x1 - x0) * (body[3] - body[1]) as usize * 4);
    for y in body[1]..body[3] {
        let o = (y as usize * w + x0) * 4;
        v.extend_from_slice(&rp.pm.data()[o..o + (x1 - x0) * 4]);
    }
    v
}
/// Differing pixels between two port snapshots, and the port-local rows they touch.
fn diff_rows(a: &[u8], b: &[u8], pw: usize) -> (usize, Vec<usize>) {
    let mut n = 0;
    let mut rows = Vec::new();
    for (k, (x, y)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
        if x != y {
            n += 1;
            let r = k / pw;
            if rows.last() != Some(&r) { rows.push(r); }
        }
    }
    (n, rows)
}

fn open_hourly(fonts: &str) -> Option<(Replay, Rig)> {
    let z = Zone::load_named("America/Chicago");
    let payload = json(&vis("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let table = StyleTable::load(&vis("styles_1920x1080.json")).expect("S2 style table");
    let chrome = chrome_for("scenes/dash_1920x1080.json");
    let mut rp = Replay::new(load_faces(fonts));
    let scene = build_dashboard(&data, &seam, (VP.0 as f64, VP.1 as f64), "lite", &clock, &z, &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&scene, &[]);
    let lyr = layers::build(&scene, &regs, &mut rp);
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &wx_data(24), 0, &z, Some(&table), &scene, &mut rp), "the weather popup opens");
    let tog = dashgo_kiosk::scene_build::box_items(&scene.with_items(slot.active().unwrap().painted()))
        .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]")).map(|(_, r)| r).expect("the disclosure paints");
    assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64), "the disclosure takes the tap");
    assert_eq!(slot.active().and_then(|o| o.active_view()), Some(1), "the expanded view is up");
    let bb = slot.active().and_then(|o| o.scroll()).expect("body port").body;
    let body = int([bb[0], bb[1], bb[0] + bb[2], bb[1] + bb[3]]);
    Some((rp, Rig { scene, regs, lyr, slot, body }))
}

/// One step, exactly as the loop runs it: the shift is decided first (a frame-time call in
/// `frame_step::step`), then the FX22 presented-scene diff adds its own damage, then the loop's
/// paint helper runs over both. `(damage, shift fired)`.
fn step(rp: &mut Replay, rig: &mut Rig, p: &mut Vec<f64>, prev: &Scene, cur: &Scene, shift: bool) -> (Vec<[i32; 4]>, bool) {
    let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
    rp.shift = None; // `frame_step` owns the field each frame
    let mut dmg = Vec::new();
    let mut fired = false;
    if shift {
        let pinned = overlay::pinned_rects(&rig.scene);
        if let Some(d) = overlay::shift_step(rp, &rig.slot, &pinned) { dmg.extend(d); fired = true; }
    }
    dmg.extend(diff_damage(prev, cur));
    let d = surfpaint::step_paint(rp, cur, &rig.slot, &mut rig.lyr, &rig.regs, p, dmg, &tops);
    (d, fired)
}

fn npx_all(a: &[u8], b: &[u8]) -> usize { a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count() }

/// Walk the same ±24 px plan twice — once with the shift OFF (the pre-FX27 step, the oracle) and
/// once ON — and compare every frame with a FRESH FULL PAINT of the same state, byte for byte.
///
/// FX27c: both arms are exact over the whole port for all 8 steps. The ON arm's last 98 px were the
/// two faults `shifted_bbox_contains_the_geometry_it_moves` pins: a shifted item's bbox sat one
/// step ABOVE its ink (`popscroll::shift` added `dy` to a `dy`-shifted extent, so the hourly
/// icons' bbox bottom was 5 px above the band the step repairs), and `overpaint::window_paint`
/// then filtered items on a 32 px-grown window but handed `paint_items` the ungrown one, dropping
/// the very items the filter had rescued.
#[test]
fn wx_hourly_scroll_step_is_byte_identical() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("fx27: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    let (mut rp, mut rig) = open_hourly(&fonts).expect("popup");
    let pw = (rig.body[2] - rig.body[0]) as usize;
    let steps = [24.0f32, 24.0, -24.0, 24.0, -24.0, -24.0, 12.5, 24.0];
    let mut checked = 0;
    // FX27c: the lever is DEFAULT-ON, so the shifted arm runs here (and the oracle arm with it —
    // one run proves both agree with a fresh full paint). `DASHGO_FX27_OFF` pins the old path alone.
    let arms: &[bool] = if std::env::var_os("DASHGO_FX27_OFF").is_some() { &[false] } else { &[false, true] };
    for &shift in arms {
        // Restart the walk from the top for each arm, off a full paint.
        rig.slot.scroll_by(-1e6);
        let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
        let mut prev = full_ref(&mut rp, &rig);
        let mut fired = 0;
        for d in steps {
            if !rig.slot.scroll_by(d) { continue }
            let cur = composed(&rig);
            let (dmg, f) = step(&mut rp, &mut rig, &mut p, &prev, &cur, shift);
            fired += f as usize;
            let got = port_rows(&rp, rig.body);
            let want = { full_ref(&mut rp, &rig); port_rows(&rp, rig.body) };
            let (n, rows) = diff_rows(&got, &want, pw);
            if n != 0 { println!("fx27: shift={shift} step {d:+.1} px: {n} px differ, rows {:?}", &rows[..rows.len().min(20)]); }
            assert_eq!(n, 0, "shift={shift} step {d:+.1} px left {n} port px different from a full paint (rows {:?})", &rows[..rows.len().min(20)]);
            prev = cur;
            checked += 1;
        }
        // The shifted arm must actually have used the lever: every integer step, and not the
        // fractional one (whose damage is nobody's band).
        assert_eq!(fired, if shift { steps.iter().filter(|d| d.round() == **d).count() } else { 0 },
            "shift={shift}: the lever fired on {fired} steps");
    }
    println!("fx27: {checked} steps (incl. a fractional one), port {}x{}, shift off and on — each a full paint",
        rig.body[2] - rig.body[0], rig.body[3] - rig.body[1]);
}

/// FX27c, the mechanism at its source: a shifted item's bbox must CONTAIN the ink it moves.
///
/// `popscroll::shift` rebuilds an item whose bbox is "its own geometry, clipped to the port". It
/// read that geometry from the ALREADY-SHIFTED item and then added `dy` again, so every moved
/// item's bbox sat one step above its ink (24 px on the weather list, where a row is 49 px tall).
/// Nothing paints from a bbox, so the lie was invisible to the full-port repaint that shipped — but
/// every bbox CULL in the kiosk (`render::damage::repaint`, `overpaint::window_paint`,
/// `diff_damage`) drops an item whose bbox misses its rect, and a step's damage band is a thin
/// strip. The hourly icons' bbox bottom landed 5 px above the band's top, the icon was dropped, and
/// its top 5 rows of ink went missing: FX27's last 98 px.
///
/// A bbox may be too large, never too small. This test builds the three cases out of a display
/// list and asserts the moved bbox encloses the moved geometry — with the double shift it is 24 px
/// short (152 for a 176 top), so this fails.
#[test]
fn shifted_bbox_contains_the_geometry_it_moves() {
    use dashgo_kiosk::kiosk::popscroll;
    let chrome = ["none", "none", "none", "none"];
    let dl = serde_json::json!({
        "bodyBg": "rgb(10,10,13)",
        "items": [
            // scrolled content: an inline svg (its extent IS its box, no pad at all)
            {"k": "s", "r": [100.0, 200.0, 20.0, 20.0], "owner": "#popbody>div.row>span.icon[0]>svg[0]",
             "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><rect width=\"20\" height=\"20\"/></svg>"},
            // scrolled content: a box (its extent keeps a shadow's reach — generous, by design)
            {"k": "b", "r": [100.0, 200.0, 300.0, 40.0], "bg": "rgb(16,16,19)", "owner": "#popbody>div.row[1]",
             "bs": chrome, "bc": ["", "", "", ""], "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0]},
            // port chrome: NOT under `#popbody>`, must not move at all
            {"k": "s", "r": [100.0, 200.0, 20.0, 20.0], "owner": "#popbody",
             "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"/>",
             "id": "chrome"}
        ]
    });
    let sc = Scene::from_json(&dl);
    let sb = popscroll::ScrollBox { body: [0.0, 100.0, 400.0, 300.0], content_h: 900.0, base: 0.0, offset: 24.0, key: "#popbody".to_string() };
    let out = popscroll::painted(&sc.items, Some(&sb));
    let by_owner = |want: &str| out.iter().find(|it| it.owner.as_deref() == Some(want)).map(|it| it.bbox).expect("item survives");
    // content moved UP by 24: its ink now spans y 176..196 — and the bbox must say so
    let svg = by_owner("#popbody>div.row>span.icon[0]>svg[0]");
    assert!(svg[1] <= 176.0 && svg[3] >= 196.0, "svg bbox {svg:?} does not contain its shifted ink 176..196");
    assert_eq!(svg[1], 176.0, "svg bbox top must be the shifted top (24 px twice = 152)");
    let bx = by_owner("#popbody>div.row[1]");
    assert!(bx[1] <= 176.0 && bx[3] >= 216.0, "box bbox {bx:?} does not contain its shifted box 176..216");
    // chrome keeps the build's own bbox: 200..220 was the svg's, unchanged
    let ch = by_owner("#popbody");
    assert!(ch[1] <= 200.0 && ch[3] >= 220.0, "chrome bbox {ch:?} moved with the content");
    assert_eq!(ch[1], 199.0, "chrome bbox top must be the build's own (199)");
    println!("fx27c: shifted bbox holds the ink — svg {svg:?}, box {bx:?}, chrome {ch:?}");
}

/// (2) THE property the cheap step rests on: an integer scroll is a pure row translation of the
/// port. A positive step scrolls the content UP, so the new row `y` is the old row `y + s`.
/// Everything that differs sits in the rows the move vacates and at the port's bottom clip edge,
/// which is why the shift repaints `|dy| + SHIFT_MARGIN` rows and no others.
#[test]
fn wx_hourly_port_is_a_row_translation() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("fx27: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    let (mut rp, mut rig) = open_hourly(&fonts).expect("popup");
    let (pw, ph) = ((rig.body[2] - rig.body[0]) as usize, (rig.body[3] - rig.body[1]) as usize);
    let shot = |rp: &mut Replay, rig: &mut Rig, d: f32| -> Vec<u8> {
        rig.slot.scroll_by(d);
        full_ref(rp, rig);
        port_rows(rp, rig.body)
    };
    for d in [24.0f32, -24.0, 24.0] {
        let a = shot(&mut rp, &mut rig, 0.0);
        let b = shot(&mut rp, &mut rig, d);
        let s = d as i32;
        // new(y) must equal old(y + s) for every row the move does not vacate
        let (mut n, mut worst_row) = (0usize, 0usize);
        let rows = if s > 0 { 0..ph - s as usize } else { s.unsigned_abs() as usize..ph };
        for y in rows {
            let src = (y as i32 + s) as usize;
            if b[y * pw * 4..(y + 1) * pw * 4] != a[src * pw * 4..(src + 1) * pw * 4] {
                n += pw;
                worst_row = worst_row.max(y);
            }
        }
        let vacated = s.unsigned_abs() as usize;
        println!("fx27: step {d:+.0} px — rows differing outside the vacated band: {} (worst row {worst_row} of {ph})", n / pw);
        assert!(n / pw <= 16, "step {d:+.0} px moved {} rows that a row translation cannot explain (limit 16, the repair margin)", n / pw);
        assert!(vacated <= ph);
    }
}
