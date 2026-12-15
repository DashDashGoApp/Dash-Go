//! F3g-blitclip — an OPEN overlay survives the scroll-layer blits.
//!
//! `layers::{blit, blit_all, paint_damage}` row-copy a region's content layer over its WHOLE port
//! rect. The day popup's panel sits inside the calendar port, so before this chunk a scroll notch
//! (or a sectionwise refresh, or any damage rect that touched the port) left the popup OPEN but
//! INVISIBLE until the next rebuild: the dashboard's scroll content was painted over the panel.
//! The frame path now calls `overlay::repaint_over` after the blits and after the fades pass, and
//! `layers::blit_all` (the full-repaint path) has the same hole, so it is covered too.
//!
//! These are PIXEL tests on the real parts: a synthetic dashboard with one `div#calscroll` region,
//! the REAL `layers::build`/`blit_all`/`paint_damage`/`paint_fades`, and the REAL day popup
//! (`daypop::open` over the S2 style table). The frame is composed and repainted the way
//! `frame.rs` does it; the reference is a plain composed paint of the same scene
//! (`Replay::paint`), i.e. the popup's own rendering — never a hard-coded colour.
//!
//! Non-vacuity rides inside the tests: the scrolled band OUTSIDE the panel must really differ from
//! the reference (the blit happened and moved content), the popup's panel must really overlap the
//! port, and the snapback button (which `layers::paint_fades` repaints) sits under the panel so a
//! surface repainted BEFORE the fades pass is caught.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::kiosk::daypop;
use dashgo_kiosk::kiosk::layers;
use dashgo_kiosk::kiosk::overlay::{self, compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

/// The calendar port every test scrolls: `[x0, y0, x1, y1]`. Wide enough to hang out from under
/// the day popup's panel on the left (the scrolled-band probe) and under it on the right.
const PORT: [f64; 4] = [300.0, 200.0, 1000.0, 800.0];
/// Panel inset for the pixel comparison: past the 14 px radius and the 1 px border, so the
/// comparison never lands on an antialiased corner that legitimately blends with the scrim.
const INSET: f64 = 24.0;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

/// The replay, or None when the rig-local fonts are not configured (same posture as daypop_open).
fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn box_item(owner: &str, r: [f64; 4], bg: &str, clip: Option<[f64; 4]>) -> Value {
    let mut v = json!({
        "k": "b", "r": r, "owner": owner, "pos": 0, "op": 1, "bg": bg,
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0],
        "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    });
    if let Some(c) = clip {
        v["clip"] = json!(c);
    }
    v
}

/// The dashboard the popup opens over: a body box (viewport + the V2 owner root `build_popup_day`
/// needs) and one `div#calscroll` port whose six 170 px rows are taller than the viewport, so the
/// region is genuinely scrollable. `snap`, when given, adds the pinned `#snapback` button — the
/// item `layers::paint_fades` repaints inside the presented rects.
fn base_scene(snap: Option<[f64; 4]>) -> Scene {
    let mut items = vec![
        box_item("html>body[0]", [0.0, 0.0, 1920.0, 1080.0], "rgb(10,10,13)", None),
        box_item("html>body[0]>div.app[0]", [0.0, 0.0, 1920.0, 1080.0], "rgb(10,10,13)", None),
    ];
    for i in 0..6 {
        let bg = if i % 2 == 0 { "rgb(22,25,32)" } else { "rgb(38,42,52)" };
        items.push(box_item(&format!("html>body[0]>div.app[0]>div#calscroll[0]>div.weekrow#r{i}[0]"),
            [PORT[0] + 10.0, PORT[1] + i as f64 * 180.0, PORT[2] - PORT[0] - 20.0, 170.0], bg, Some(PORT)));
    }
    if let Some(r) = snap {
        items.push(box_item("html>body[0]>div.app[0]>button.show#snapback[0]", r, "rgb(240,120,30)", None));
    }
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

fn ev(title: &str, start: i64, dur_min: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: Some(start + dur_min * 60_000),
        all_day: false,
        uid: format!("uid-{title}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

/// The day the popup shows (today + 1) carries two events — a day with no timeline builds no
/// popup at all, so the tests would be vacuous.
fn data_for(z: &Zone, today_ms: i64) -> DashboardData {
    let h = 3_600_000;
    let d1 = z.add_days_ms(today_ms, 1);
    let mut cache = EventsCache::default();
    cache.version = 11;
    cache.events = vec![ev("Standup", d1 + 9 * h, 30), ev("Dentist", d1 + 14 * h, 60)];
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago" });
    d.events = cache;
    d
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table") }

/// The real day popup over `base`, opened through the loop's own builder (`daypop::open`).
fn open_popup(rp: &mut Replay, base: &Scene) -> OverlaySlot {
    let z = Zone::load_named("America/Chicago");
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let data = data_for(&z, today_ms);
    let date = dashgo_kiosk::kiosk::actions::Date::new(2026, 11, 20);
    let mut slot = OverlaySlot::new();
    let ok = daypop::open(&mut slot, &data, &z, date, today_ms, &table(), base, (1920.0, 1080.0), rp);
    assert!(ok, "the day popup builds over this dashboard");
    slot
}

/// `[x, y, w, h]` -> `[x0, y0, x1, y1]` in integer px.
fn ints(r: [f64; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, (r[0] + r[2]).ceil() as i32, (r[1] + r[3]).ceil() as i32]
}

fn overlap(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// Bytes of `src`/`dst` inside `r` that differ.
fn diff(src: &[u8], dst: &[u8], r: [i32; 4], w: usize) -> usize {
    let mut n = 0;
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let o = (y as usize * w + x as usize) * 4;
            if src[o..o + 4] != dst[o..o + 4] { n += 1; }
        }
    }
    n
}

/// Pixels of `r` painted the snapback button's orange (240,120,30).
fn orange(pm: &[u8], r: [i32; 4], w: usize) -> usize {
    let mut n = 0;
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let o = (y as usize * w + x as usize) * 4;
            if pm[o] == 240 && pm[o + 1] == 120 && pm[o + 2] == 30 { n += 1; }
        }
    }
    n
}

/// The popup's panel, inset past its radius/border, plus the parts of the test that must not be
/// vacuous: the panel really covers the port, and the port reaches out from under it.
struct Geom { panel: [i32; 4], port: [i32; 4], under: [i32; 4], band: [i32; 4] }

fn geom(slot: &OverlaySlot) -> Geom {
    let panel = ints(slot.active().expect("open").rect());
    let inset = [panel[0] + INSET as i32, panel[1] + INSET as i32, panel[2] - INSET as i32, panel[3] - INSET as i32];
    let port = [PORT[0] as i32, PORT[1] as i32, PORT[2] as i32, PORT[3] as i32];
    let under = overlap(inset, port);
    assert!(under[2] - under[0] > 100 && under[3] - under[1] > 100,
        "the panel must sit ON the calendar port for this test to mean anything: panel {panel:?} port {port:?}");
    // A column of the port the panel does NOT cover: the scrolled-band probe.
    let band = [port[0] + 8, port[1] + 8, (panel[0] - 8).min(port[2] - 8), port[3] - 8];
    assert!(band[2] - band[0] > 40, "the port must reach out from under the panel on the left: panel {panel:?} port {port:?}");
    Geom { panel: inset, port, under, band }
}

/// A frame painted the way `frame.rs` presents one with no scroll movement: compose, blit the
/// regions at their top, then the fades pass.
fn composed(r: &mut Replay, lyr: &mut layers::Layers, regs: &[regions::Region], slot: &OverlaySlot, base: &Scene, top: f64) -> Scene {
    let cur = compose_over(base, slot);
    r.paint(&cur);
    let mut painted = vec![top];
    layers::blit_all(lyr, &regs, &mut painted, &[top], &mut r.pm, None);
    let full = [[0, 0, r.pm.width() as i32, r.pm.height() as i32]];
    layers::paint_fades(r, &cur, &full, &full);
    cur
}

#[test]
fn a_scroll_keeps_the_open_panel_on_screen() {
    let Some(mut r) = replay() else { return };
    let base = base_scene(None);
    let mut regs = regions::detect_scene(&base, &[]);
    assert_eq!(regs.iter().map(|g| g.name).collect::<Vec<_>>(), vec!["calendar"], "one scroll region");
    let mut lyr = layers::build(&base, &regs, &mut r);
    let slot = open_popup(&mut r, &base);
    let g = geom(&slot);
    let w = r.pm.width() as usize;

    // The reference: a plain composed paint — the popup's OWN rendering, popup on top.
    let mut refr = replay().expect("fonts");
    let cur = compose_over(&base, &slot);
    refr.paint(&cur);
    let want = refr.pm.data().to_vec();

    // Frame 1 (the loop's first frame under an open surface): blits + fades, then the surface.
    let cur = composed(&mut r, &mut lyr, &regs, &slot, &base, 0.0);
    let full = [[0, 0, r.pm.width() as i32, r.pm.height() as i32]];
    overlay::repaint_over(&mut r, &cur, &slot, &full);
    assert_eq!(diff(&want, r.pm.data(), g.panel, w), 0, "the full-repaint path painted the blitted rows over the panel");

    // Frame 2: a scroll notch — the damage path (`frame.rs`: paint_damage, then the surface).
    regs[0].scroller.scroll_to(300.0, false);
    assert!((regs[0].scroller.top() - 300.0).abs() < 0.01, "the scroller moved");
    let mut painted = vec![0.0];
    let tops = vec![300.0];
    let dmg = layers::paint_damage(&mut r, &cur, &mut lyr, &regs, &mut painted, Vec::new(), &tops, None);
    overlay::repaint_over(&mut r, &cur, &slot, &dmg);

    assert!(!dmg.is_empty(), "a scroll notch presents damage");
    assert!(dmg.iter().any(|d| overlap(*d, g.port) == g.port), "the port was presented: {dmg:?}");
    // NON-VACUITY: the blit really moved the port's content — the band the panel does not cover
    // differs from the un-scrolled reference by thousands of pixels.
    let moved = diff(&want, r.pm.data(), g.band, w);
    assert!(moved > 5_000, "the scroll did not change the port's content: {moved} px differ in {:?}", g.band);
    // ... and the panel is byte-identical to its own rendering.
    assert_eq!(diff(&want, r.pm.data(), g.panel, w), 0, "a scroll notch painted the region content over the open panel");
    // The pixels under the panel's overlap with the port are the panel's, byte for byte.
    assert_eq!(diff(&want, r.pm.data(), g.under, w), 0, "the panel's overlap with the port was not restored");
}

/// `layers::paint_fades` runs last in `paint_damage`; the surface is a dialog ABOVE the panes, so
/// the surface must be painted after the fades pass — the `#snapback` button it repaints sits
/// under the panel and must not show through it.
#[test]
fn the_surface_stays_above_the_fades_pass() {
    let Some(mut r) = replay() else { return };
    // Place the pinned button in the middle of where the panel will be (the panel's geometry is
    // read back from a throwaway build, like `daypop::open` does for its tap rect).
    let probe = base_scene(None);
    let mut rp = replay().expect("fonts");
    let probe_slot = open_popup(&mut rp, &probe);
    let u = geom(&probe_slot).under;
    // The button must sit ENTIRELY inside the port ∩ panel: `layers::paint_fades` repaints a
    // whole item that touches a presented rect (it is not clipped to it), so a button straddling
    // the port's edge would show outside the rect the surface repaint covers.
    let snap = [((u[0] + u[2]) / 2 - 90) as f64, ((u[1] + u[3]) / 2 - 90) as f64, 180.0, 120.0];
    assert!(snap[0] >= u[0] as f64 && snap[0] + snap[2] <= u[2] as f64, "button inside the port ∩ panel: {snap:?} vs {u:?}");
    let base = base_scene(Some(snap));

    let mut regs = regions::detect_scene(&base, &[]);
    let mut lyr = layers::build(&base, &regs, &mut r);
    let slot = open_popup(&mut r, &base);
    let g = geom(&slot);
    let w = r.pm.width() as usize;

    let mut refr = replay().expect("fonts");
    let cur = compose_over(&base, &slot);
    refr.paint(&cur);
    let want = refr.pm.data().to_vec();
    assert_eq!(orange(&want, g.panel, w), 0, "the reference panel hides the button");

    let cur = composed(&mut r, &mut lyr, &regs, &slot, &base, 0.0);
    regs[0].scroller.scroll_to(300.0, false);
    let mut painted = vec![0.0];
    let dmg = layers::paint_damage(&mut r, &cur, &mut lyr, &regs, &mut painted, Vec::new(), &[300.0], None);
    overlay::repaint_over(&mut r, &cur, &slot, &dmg);

    assert_eq!(orange(r.pm.data(), g.panel, w), 0,
        "the #snapback box (repainted by the fades pass) is showing through the open panel — the surface was repainted BEFORE the fades");
    assert_eq!(diff(&want, r.pm.data(), g.panel, w), 0, "the fades pass painted over the open panel");
}

/// A closed slot touches nothing: the dashboard's own frame stays byte-identical (the posture
/// every fold witness in tests/geom_prefs.rs depends on).
#[test]
fn a_closed_slot_leaves_every_byte_alone() {
    let Some(mut r) = replay() else { return };
    let base = base_scene(None);
    r.paint(&base);
    let before = r.pm.data().to_vec();
    let full = [[0, 0, r.pm.width() as i32, r.pm.height() as i32]];
    overlay::repaint_over(&mut r, &base, &OverlaySlot::new(), &full);
    assert_eq!(r.pm.data(), &before[..], "a closed slot must not repaint a single pixel");
}

/// The CALLERS, not the function: `repaint_over` on its own is half the fix — a frame path that
/// blits and presents without calling it leaves the popup invisible again. Pins the one line in
/// each path that decides it (same idiom as daypop_open's `the_refresh_path_writes_cur_...`).
#[test]
fn every_present_path_repaints_the_surface_after_its_blits() {
    // FX27b moved the loop's paint sequence into surfpaint::{step_paint, full_paint} — the gates
    // call the same helpers the loop calls, so THIS pin belongs on them, not on frame.rs.
    let s = include_str!("../src/kiosk/surfpaint.rs");
    let sl: Vec<&str> = s.lines().collect();
    let after = |i: usize| sl[i + 1..(i + 3).min(sl.len())].join(" | ");
    let i = sl.iter().position(|l| l.contains("layers::paint_damage("))
        .expect("the step path blits the regions (surfpaint::step_paint)");
    assert!(after(i).contains("overlay::repaint_over"),
        "step_paint must repaint the open surface after paint_damage:\n{}", after(i));
    let f = include_str!("../src/kiosk/frame.rs");
    let fl: Vec<&str> = f.lines().collect();
    assert!(fl.iter().any(|l| l.contains("surfpaint::step_paint(")),
        "frame.rs must present steps THROUGH surfpaint::step_paint — a lane that re-inlines the \
         sequence here drifts from every pixel gate that calls the helper");
    let fades: Vec<usize> = (0..fl.len()).filter(|&i| fl[i].contains("layers::paint_fades(&mut r, &cur, &full)")).collect();
    assert!(fades.len() <= 1, "the full-frame blit+fades sequence belongs in full_paint, not inline twice: {fades:?}");
    let full = sl.iter().position(|l| l.contains("layers::paint_fades("))
        .expect("the full path runs the fades (surfpaint::full_paint)");
    assert!(after(full).contains("overpaint::repaint_over"),
        "full_paint must repaint the open surface after blits + fades:\n{}", after(full));

    let rf = include_str!("../src/kiosk/refresh.rs");
    let rl: Vec<&str> = rf.lines().collect();
    let j = rl.iter().position(|l| l.contains("layers::paint_damage(")).expect("the refresh path blits the regions");
    assert!(rl[j + 1..(j + 3).min(rl.len())].join(" | ").contains("overlay::repaint_over"),
        "refresh.rs must repaint the open surface after paint_damage, got:\n{}", rl[j + 1..(j + 3).min(rl.len())].join(" | "));
}
