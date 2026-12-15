#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3b-2 — the sidebar WEATHER honours `weatherTextSize` / `weatherTextWeight` /
//! `weatherTextFont` (1.5.26 parity: `settings-runtime.js:127-152` writes the six sizes, the four
//! weights and the two stacks as INLINE `:root` styles, consumed by
//! `app/ui/css/dashboard/sidebar-weather-messages.css:43-69`).
//!
//! Asserts at 1920x1080 (`lite`) and 1024x600 (`balanced`):
//! (a) default settings paint a scene byte-identical to untouched settings, with the runs on the
//!     pinned pre-F3b-2 constants (`.big` = clamp(50, 2.9vw, 54) → 54/50 px at 500, `.meta b`
//!     17/700, `.sub` 15/600, `.dd` 20/600, `.desc` 18/600, `.temps span` 21/600, pill 14/400);
//! (b) `weatherTextSize -1, weatherTextWeight 800, weatherTextFont "readable"`: `.big` =
//!     clamp(47, 2.72vw, 51) (51 px at 1920, 47 px at 1024) at the PRIMARY weight 700 on the
//!     readable SANS stack (the display slot collapses onto the sans slot for a non-mono pick);
//!     `.meta b` 16/900, `.sub` 14/800, `.dd` 19/800, `.desc` 17/800, temps 20/800, pill 14/600;
//! (c) `#wxnow`'s height moves with the sizes and `#wx14` starts exactly that far lower/higher
//!     and absorbs the same height; the row gap (a non-text token) holds and the summed row
//!     heights shrink/grow with the sizes (a single row can floor out on the fixed icon box);
//! (d) a `weatherTextWeight`-only change through `DashboardBuilder::refresh` dirties exactly the
//!     `weather` section.
use std::path::PathBuf;

use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::data::typography::WxType;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, text_fonts, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::render::scene::Scene;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn jsonf(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

const WXNOW: &str = "div#wxnow[0]";
const WX14: &str = "div#wx14[1]";
const BIG: &str = "div#wxnow[0]>div.big[1]";
const DESC: &str = "div#wxnow[0]>div.meta[2]>b[0]";
const HUM: &str = "div.meta[2]>span.sub[1]";
const DD: &str = "div.wxday[0]>div.dd[0]";
const RDESC: &str = "div.wxday[0]>div.desc[2]";
const HI: &str = "div.wxday[0]>div.temps[3]>span.hi[0]";
const LO: &str = "div.wxday[0]>div.temps[3]>span.lo[1]";
const PILLS: &str = "div.meta[2]>span.wxpills[2]>";

/// The seam + style fixtures for one viewport, and the Chrome rect `build_dashboard` needs.
struct Ctx {
    vp: (f64, f64),
    profile: String,
    table: StyleTable,
    payload: Value,
    chrome: CalChrome,
}
fn ctx(wh: &str) -> Ctx {
    let (vw, vh): (f64, f64) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
    let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
    let payload = jsonf(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Ctx { vp: (vw, vh), profile: table.profile.clone(), table, payload, chrome }
}

/// `weatherTextSize`/`weatherTextWeight` have no `Settings` field (`model.rs` is at its line
/// budget), so a device sends them in the settings JSON — `WxType::from_settings` reads them from
/// `Settings.raw` exactly like `settings-runtime.js` does.
fn raw_set(s: &mut Settings, k: &str, v: Value) {
    if !s.raw.is_object() {
        s.raw = json!({});
    }
    s.raw.as_object_mut().expect("settings object").insert(k.into(), v);
}

/// Build the dashboard with `apply` mutating the parsed settings before the build.
fn build(c: &Ctx, apply: impl FnOnce(&mut Settings)) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    apply(&mut data.settings);
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    build_dashboard(&data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp).scene
}

/// The full item identity of a scene: every item's content hash, in paint order.
fn hashes(sc: &Scene) -> Vec<u64> {
    sc.items.iter().map(|it| it.hash).collect()
}

fn box_rect(sc: &Scene, tail: &str) -> [f32; 4] {
    box_items(sc).into_iter().find(|(o, _)| o.ends_with(tail)).unwrap_or_else(|| panic!("no box {tail}")).1
}
/// (stack, weight, px) of the first text run whose owner ends with `tail`.
fn font_of(sc: &Scene, tail: &str) -> (String, u32, f32) {
    let (o, stack, w, px) = text_fonts(sc).into_iter().find(|(o, ..)| o.ends_with(tail)).unwrap_or_else(|| panic!("no text run {tail}"));
    let _ = o;
    (stack, w, px)
}
/// The UV/AQI pill runs (their class list comes from the payload, so match on the `wxpills` parent).
fn pill_fonts(sc: &Scene) -> Vec<(String, u32, f32)> {
    text_fonts(sc).into_iter().filter(|(o, ..)| o.contains(PILLS)).map(|(_, s, w, p)| (s, w, p)).collect()
}
/// The `#wx14` row boxes in paint order.
fn row_boxes(sc: &Scene) -> Vec<[f32; 4]> {
    box_items(sc).into_iter().filter(|(o, _)| o.contains("div#wx14[1]>div.wxday[")).map(|(_, r)| r).collect()
}

fn touch(s: &mut Settings) {
    raw_set(s, "weatherTextSize", json!(-1));
    raw_set(s, "weatherTextWeight", json!(800));
    s.weather_text_font = Some("readable".into());
    raw_set(s, "weatherTextFont", json!("readable"));
}

/// (a) Default settings (explicitly written or untouched) paint a byte-identical scene, on the
/// pinned pre-F3b-2 constants.
#[test]
fn defaults_paint_the_pre_f3b2_scene() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let untouched = build(&c, |_| {});
        let explicit = build(&c, |s| {
            raw_set(s, "weatherTextSize", json!(0));
            raw_set(s, "weatherTextWeight", json!(600));
            s.weather_text_font = Some("default".into());
            raw_set(s, "weatherTextFont", json!("default"));
        });
        assert_eq!(hashes(&untouched), hashes(&explicit), "{wh}: explicit defaults must be byte-identical to untouched settings");
        let vw = c.vp.0;
        let big_px = (50.0f64.max(2.9 * vw / 100.0)).min(54.0);
        let (stack, w, px) = font_of(&untouched, BIG);
        assert_eq!((w, px as f64), (500, big_px), "{wh}: default .big must be the pinned clamp {big_px} at weight 500");
        assert!(stack.contains("DM Mono"), "{wh}: the default display slot is the mono stack: {stack}");
        assert_eq!(font_of(&untouched, DESC).1, 700, "{wh}: .meta b = EMPHASIS 700");
        assert_eq!(font_of(&untouched, DESC).2, 17.0, "{wh}: .meta b size = WX_META_FS");
        assert_eq!((font_of(&untouched, HUM).1, font_of(&untouched, HUM).2), (600, 15.0), "{wh}: .sub = SECONDARY 600 / WX_SUB_FS");
        assert_eq!((font_of(&untouched, DD).1, font_of(&untouched, DD).2), (600, 20.0), "{wh}: .dd = WX_DAY_FS");
        assert_eq!((font_of(&untouched, RDESC).1, font_of(&untouched, RDESC).2), (600, 18.0), "{wh}: .desc = WX_DESC_FS");
        assert_eq!((font_of(&untouched, HI).1, font_of(&untouched, HI).2), (600, 21.0), "{wh}: .temps span = WX_TEMP_FS");
        let pills = pill_fonts(&untouched);
        assert!(!pills.is_empty(), "{wh}: the payload paints a UV/AQI pill");
        assert!(pills.iter().all(|(_, w, px)| (*w, *px) == (400, 14.0)), "{wh}: the pill stays 14px at the META weight 400: {pills:?}");
        println!("{wh} (a): {} items byte-identical, big {big_px}px/500, meta b 17/700, sub 15/600, dd 20/600, desc 18/600, temps 21/600, pill 14/400", untouched.items.len());
    }
}

/// (b) size -1 / weight 800 / readable: every run kind on its resolved size, weight and stack.
#[test]
fn dev_device_weather_type_repaints_every_run() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let new = build(&c, touch);
        let vw = c.vp.0;
        // clamp(47px, 2.72vw, 51px): 2.72vw is 52.224 at 1920 (-> 51) and 27.8528 at 1024 (-> 47).
        let big_px = (47.0f64.max(2.72 * vw / 100.0)).min(51.0);
        let d = WxType::default();
        let t = {
            let mut s = Settings::default();
            touch(&mut s);
            WxType::from_settings(&s)
        };
        assert_eq!((t.big, t.meta_fs, t.sub_fs, t.day_fs, t.desc_fs, t.temp_fs), ((47.0, 2.72, 51.0), 16.0, 14.0, 19.0, 17.0, 20.0), "the -1 row");
        assert_eq!((t.primary_w, t.meta_w, t.emph_w, t.secondary_w), (700, 600, 900, 800), "the 800 weight maps");
        assert_ne!(t.stack_sans, d.stack_sans, "readable must replace the sans slot");
        assert_eq!(t.stack_sans, t.stack_display, "a non-mono pick collapses the display slot onto the sans slot");
        let read = |t: &str| font_of(&new, t);
        let (bs, bw, bpx) = read(BIG);
        assert_eq!((bw, bpx as f64), (700, big_px), "{wh}: .big = clamp(47,2.72vw,51) at PRIMARY 700");
        assert!(bs.contains("Atkinson Hyperlegible"), "{wh}: the display slot must be the readable SANS stack: {bs}");
        assert!(!bs.contains("DM Mono"), "{wh}: the mono slot must NOT survive a readable pick: {bs}");
        assert_eq!((read(DESC).1, read(DESC).2), (900, 16.0), "{wh}: .meta b = EMPHASIS 900 at 16");
        assert!(read(DESC).0.contains("Atkinson Hyperlegible"), "{wh}: .meta b stack");
        assert_eq!((read(HUM).1, read(HUM).2), (800, 14.0), "{wh}: .sub = SECONDARY 800 at 14");
        assert_eq!((read(DD).1, read(DD).2), (800, 19.0), "{wh}: .dd = SECONDARY 800 at 19");
        assert!(read(DD).0.contains("Atkinson Hyperlegible"), "{wh}: .dd display slot = readable sans");
        assert_eq!((read(RDESC).1, read(RDESC).2), (800, 17.0), "{wh}: .desc = SECONDARY 800 at 17");
        assert_eq!((read(HI).1, read(HI).2), (800, 20.0), "{wh}: .temps span = SECONDARY 800 at 20");
        assert_eq!((read(LO).1, read(LO).2), (800, 20.0), "{wh}: the .lo temp too");
        let pills = pill_fonts(&new);
        assert!(pills.iter().all(|(_, w, px)| (*w, *px) == (600, 14.0)), "{wh}: the pill keeps its fixed 14px (`weather-alerts.css:59` declares no --dash-weather-* size) and takes the META weight 600: {pills:?}");
        println!("{wh} (b): big {big_px}px/700, meta b 16/900, sub 14/800, dd 19/800, desc 17/800, temps 20/800 — all six on the readable sans stack; pill 14/600 on its fixed mono family");
    }
}

/// Geometry-only variant: `weatherTextSize` alone, so the box deltas below are size-driven and not
/// confounded by the weight or by the readable stack's different line box.
fn sized(s: &mut Settings, size: i64) {
    raw_set(s, "weatherTextSize", json!(size));
}

/// (c) the `#wxnow`/`#wx14` boxes follow the new sizes consistently: `#wxnow`'s height moves with
/// the sizes, `#wx14` starts exactly that far lower/higher and absorbs the same height (flex
/// remainder); the `#wx14` rows stack with a fixed gap that never moves; and the row HEIGHT is
/// `2*row_pad + max(dd, icon, desc, temps) + 1`, i.e. content-driven but FLOORED by the fixed
/// `1.18em × --sidebar-weather-row-icon` icon box (not a text token), so the smaller `-1` row can
/// leave the rows identical while `+2` must make them taller and re-centre the runs inside.
#[test]
fn dev_device_weather_type_moves_the_14_day_rows() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let (base, small, big) = (build(&c, |_| {}), build(&c, |s| sized(s, -1)), build(&c, |s| sized(s, 2)));
        for (tag, sc) in [("size -1", &small), ("size +2", &big)] {
            let (wn0, wn1) = (box_rect(&base, WXNOW), box_rect(&sc, WXNOW));
            let (w0, w1) = (box_rect(&base, WX14), box_rect(&sc, WX14));
            let d = wn1[3] as f64 - wn0[3] as f64;
            println!("{wh} (c) {tag}: #wxnow h {:.3}->{:.3} (Δ {d:+.3}); #wx14 y {:.3}->{:.3} (Δ {:+.3}), h {:.3}->{:.3} (Δ {:+.3})",
                wn0[3], wn1[3], w0[1], w1[1], w1[1] as f64 - w0[1] as f64, w0[3], w1[3], w1[3] as f64 - w0[3] as f64);
            assert!((w1[1] as f64 - w0[1] as f64 - d).abs() < 1e-3, "{wh} {tag}: #wx14 y must follow #wxnow's height exactly");
            assert!((w1[3] as f64 + d - w0[3] as f64).abs() < 1e-3, "{wh} {tag}: #wx14 h must absorb it exactly (flex remainder)");
        }
        assert!(box_rect(&small, WXNOW)[3] < box_rect(&base, WXNOW)[3], "{wh}: the -1 row of the table must shrink #wxnow");
        assert!(box_rect(&big, WXNOW)[3] > box_rect(&base, WXNOW)[3], "{wh}: the +2 row of the table must grow #wxnow");
        let (rb, rs, rbig) = (row_boxes(&base), row_boxes(&small), row_boxes(&big));
        assert!(rb.len() >= 2 && rb.len() == rs.len() && rb.len() == rbig.len(), "{wh}: the row count must not change: {} / {} / {}", rb.len(), rs.len(), rbig.len());
        // The rows stack as `y_i = y_{i-1} + h_{i-1} + wx_row_gap`: the gap is the fixed
        // `clamp(6px, .75vw, 10px)` token, identical for every row and every build.
        let mut gap = None;
        for rr in [&rb, &rs, &rbig] {
            for i in 1..rr.len() {
                let g = rr[i][1] as f64 - (rr[i - 1][1] as f64 + rr[i - 1][3] as f64);
                let g0 = *gap.get_or_insert(g);
                assert!((g - g0).abs() < 1e-3, "{wh}: the row gap must be one constant across rows/builds: {g:.3} vs {g0:.3}");
            }
        }
        let sum = |rr: &[[f32; 4]]| rr.iter().map(|r| r[3] as f64).sum::<f64>();
        println!("{wh} (c): rows {} gap {:.3}; row0 h {:.3}->{:.3} (-1) / {:.3} (+2); Σ rows {:.3}->{:.3} (-1) / {:.3} (+2)",
            rb.len(), rb[1][1] as f64 - (rb[0][1] as f64 + rb[0][3] as f64), rb[0][3], rs[0][3], rbig[0][3], sum(&rb), sum(&rs), sum(&rbig));
        // Heights are content-driven (`2*row_pad + max(dd, icon, desc, temps) + 1`): bigger sizes
        // never shrink a row, smaller sizes never grow one, and the whole strip moves — individual
        // rows can stay put because the fixed icon box floors the content.
        for i in 0..rb.len() {
            assert!(rs[i][3] <= rb[i][3] + 1e-3, "{wh}: row {i} must not grow while the sizes shrink ({:.3} -> {:.3})", rb[i][3], rs[i][3]);
            assert!(rbig[i][3] >= rb[i][3] - 1e-3, "{wh}: row {i} must not shrink with the +2 sizes ({:.3} -> {:.3})", rb[i][3], rbig[i][3]);
        }
        assert!(sum(&rbig) > sum(&rb), "{wh}: the +2 rows must be taller in total ({:.3} -> {:.3})", sum(&rb), sum(&rbig));
        assert!(sum(&rs) < sum(&rb), "{wh}: the -1 rows must be shorter in total ({:.3} -> {:.3})", sum(&rb), sum(&rs));
        // …and the scrollable content (the last row's top) follows the sizes.
        let (l0, ls, lb) = (rb[rb.len() - 1][1], rs[rs.len() - 1][1], rbig[rbig.len() - 1][1]);
        println!("{wh} (c): last row top {l0:.3} -> {ls:.3} (-1) / {lb:.3} (+2); row0 top {:.3} -> {:.3} (+2)", rb[0][1], rbig[0][1]);
        assert!((lb as f64) > (l0 as f64), "{wh}: the +2 strip content must end lower ({l0:.3} -> {lb:.3})");
        assert!((ls as f64) < (l0 as f64), "{wh}: the -1 strip content must end higher ({l0:.3} -> {ls:.3})");
    }
}

/// (d) a weather-weight-only change refreshes the weather section and nothing else.
#[test]
fn weight_change_dirties_only_the_weather_section() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let wh = "1920x1080";
    let c = ctx(wh);
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&fonts));
    let mut inc = DashboardBuilder::new();
    macro_rules! names {
        () => {{
            let (_out, dirty) = inc.refresh(&data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp);
            let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
            v.sort_unstable();
            v
        }};
    }
    let boot = names!();
    assert!(boot.contains(&"weather"), "boot refresh dirties (nearly) everything: {boot:?}");
    let none = names!();
    assert!(none.is_empty(), "no-change refresh must dirty nothing: {none:?}");
    raw_set(&mut data.settings, "weatherTextWeight", json!(800));
    let after = names!();
    println!("(d): weatherTextWeight-only dirty = {after:?}");
    assert_eq!(after, vec!["weather"], "a weatherTextWeight change must dirty exactly the weather section");
}
