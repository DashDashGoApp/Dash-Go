#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX26g — the Control console's ONE-BUILD state change: the OPEN-card height probe runs in the
//! DRY painter, and (see `sections_wx`/`sections`) the weather art renders ONCE per pass.
//!
//! This file owns the FRAME-IDENTITY gate the two changes must pass: for every page, CLOSED and
//! with EVERY card open, the display-list digest (item hashes, bboxes, owners, run seams, hits,
//! `content_h`, card frames) and the painted frame (FNV-1a over every pixmap byte) must equal the
//! digests the pre-FX26g tree produced. Zero fixture re-blesses: the numbers below were recorded
//! from base `e8c6a36` with `FX26G_REFRESH=1` on this exact test (the recipe every chunk here
//! uses), then frozen.
//!
//! The per-page build p50 table lives in `tests/control_build_ms.rs` (the same 5-build median);
//! `tests/fx26g_dry_measure.rs --nocapture` prints the closed/open p50 of every page state so a
//! before/after run needs no second harness.
mod common;

use std::time::Instant;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::{Card, ContentState};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::control::{self, ControlBuild, ControlSpec};
use dashgo_kiosk::scene_build::control_display::DisplayModel;

const NOW: i64 = 1_797_000_000_000;
const VP: (f64, f64) = (1920.0, 1080.0);

fn payload(name: &str) -> serde_json::Value {
    let p = format!("{}/fixtures/visual/payload/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(p).expect("payload")).expect("json")
}

/// FNV-1a over the whole pixmap (every byte of the frame the console's items produced).
fn frame_hash(rp: &Replay) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in rp.pm.data() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn mix(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x100_0000_01b3);
}

fn mix_f(h: &mut u64, v: f64) {
    mix(h, v.to_bits());
}

/// The display list a build produced, hashed — the same digest `tests/control_measure_cache.rs`
/// pins, so a moved item, box, run, hit, card frame or content height is visible here.
fn digest(b: &ControlBuild) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    mix(&mut h, b.items.len() as u64);
    for it in &b.items {
        mix(&mut h, it.hash);
        for v in it.bbox {
            mix_f(&mut h, v as f64);
        }
        if let Some(o) = &it.owner {
            for by in o.bytes() {
                mix(&mut h, by as u64);
            }
        }
    }
    mix(&mut h, b.runs.len() as u64);
    for (k, x, y) in &b.runs {
        for by in k.bytes() {
            mix(&mut h, by as u64);
        }
        mix_f(&mut h, *x);
        mix_f(&mut h, *y);
    }
    mix(&mut h, b.hits.len() as u64);
    for hit in &b.hits {
        for by in hit.tag.bytes() {
            mix(&mut h, by as u64);
        }
        for v in hit.rect {
            mix_f(&mut h, v as f64);
        }
    }
    mix(&mut h, b.keys.len() as u64);
    mix_f(&mut h, b.content_h);
    for (tag, r) in &b.cards {
        for by in tag.bytes() {
            mix(&mut h, by as u64);
        }
        for v in r {
            mix_f(&mut h, *v);
        }
    }
    h
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// One page state: `(digest, painted frame, items, content_h, p50_ms)`.
fn state(rp: &mut Replay, tab: Tab, open: Option<usize>, n: usize) -> (u64, u64, usize, f64, f64) {
    let cal = payload("controlcals");
    let disp = payload("controldisplay");
    let msg = payload("messages");
    let status = StatusModel::from_value(&cal["status"], &Fresh::default(), NOW);
    let doctor = DoctorModel::from_value(&cal["doctor"]);
    let manage: Manage = Manage::from_value(&common::device_manage());
    let themes: Vec<String> = disp["themes"]["themes"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false }));
    let dm = DisplayModel {
        themes: &themes,
        current: disp["themes"]["current"].as_str().unwrap_or("basic"),
        base: disp["themes"]["base"].as_str().unwrap_or("basic"),
        seasonal: disp["themes"]["seasonal"].as_bool().unwrap_or(false),
        settings: &settings,
        // FX63-1: a capture renders a card WITH its body, so nothing is owed to the lane.
        owed: 0,
        // FX66-3: the capture is the picker's default (`calendar`) target.
        target: 0,
    };
    let mut cs = ContentState::default();
    let mut cards: [Card; 8] = Default::default();
    for (i, key) in [(0usize, "compliments"), (1, "temp"), (2, "sched"), (3, "birthdays"), (4, "celebrations"), (6, "sources")] {
        cards[i].data = Some(msg["msg"][key].clone());
    }
    cs.cards = cards;
    let cm = cs.model();
    let spec = ControlSpec {
        theme: "basic",
        tab,
        locked: false,
        status: Some(&status),
        doctor: Some(&doctor),
        msg: "",
        pin_notice: "",
        pad_display: "",
        status_open: open == Some(0),
        more_open: false,
        mapcache_details_open: false,
        health_open: open == Some(1),
        qa_open: open == Some(2),
        doctor_stamp: "2h ago",
        profile: "full",
        display_open: open.filter(|_| tab == Tab::Display),
        display: (tab == Tab::Display).then_some(&dm),
        content_open: open.filter(|_| tab == Tab::Content),
        content: (tab == Tab::Content).then_some(&cm),
        cal_open: open.filter(|_| tab == Tab::Calendars),
        cal: (tab == Tab::Calendars).then_some(&manage),
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: open.filter(|_| tab == Tab::System),
        system: None,
        settings_page: None,
        hsc_edit: None,
        scroll: 0.0,
        now_ms: NOW,
        vp: VP,
        weather: None,
        maps: None,
        settings: Some(&settings),
        muted_label: "",
        time_edit: None,
        time_value: "",
    };
    let mut b = control::build(&spec, VP, "full", rp); // warm the caches
    let mut ms = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        b = control::build(&spec, VP, "full", rp);
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let sc = Scene::from_json(&serde_json::json!({ "items": [] })).with_items(b.items.clone());
    rp.paint(&sc);
    (digest(&b), frame_hash(rp), b.items.len(), b.content_h, median(ms))
}

/// `(page, tab, cards on the page)` — the six pages and the card count the build table sweeps.
const PAGES: [(&str, Tab, usize); 6] = [
    ("Overview", Tab::Overview, 3),
    ("Display", Tab::Display, 6),
    ("Calendars", Tab::Calendars, 6),
    ("Messages", Tab::Content, 6),
    ("Settings", Tab::Settings, 5),
    ("System", Tab::System, 5),
];

/// BASE (`e8c6a36`) digests: `(page, open-at, display digest, painted frame)` — `open-at` `-1` is
/// the closed page. Recorded with `FX26G_REFRESH=1` on this test, frozen here.
/// EXCEPTION: the `Display` open-at 1/2 rows were re-recorded at `integ-m46` — those two states
/// open the theme-preview group, whose `span.tpbar`/`span.tpchip` tiles FX26o started painting
/// their captured horizontal gradients (they were flat fills at base). Every other row is still
/// the untouched `e8c6a36` digest: FX26g itself changes no pixels on any page, which is the claim
/// this table guards.
///
/// FX90 (`fx90-ctlmenu`) re-recorded TEN more rows — Overview 1/2, Display 1/2/4/5, Calendars 0/1/2
/// and System 4 — and the cause is measured, not assumed (each FX90 commit reverted in place on this
/// tree; the table above it returns to these BASE values exactly):
/// * `ba250228` "the fill pair follows the TIER, not lite-always" moved all ten. A non-lite build
///   (this test's `full` profile) was painting `.cbtn.actionbtn` with `--ctrl-fill-quiet` and
///   `.actiongroup` with `--ctrl-fill` — the LITE pair — for every card that carries an action
///   button row; the 1.5.26 captures paint the opposite pair on the balanced tier
///   (`lite-performance.css:42-50` only applies under `body.ctrl-lite`). Every page that changed is
///   a page whose open cards carry `.actiongroup`/`.actionbtn` units; the pages and states without
///   them (Display 0/3, Calendars 3/4/5, Messages, Settings) are byte-identical, and the 1024 (lite)
///   rows are untouched because `lite_tier` keeps the old pair there.
/// * `7bec1142` "the Visual style card ends at its last child, and centres a choice's content" then
///   moved `Display` open-at 1 again: `#ctrlvisualstyle{gap:10px}` no longer pays a gap after its
///   last child (the card stands 10 px shorter) and `.visualchoice` centres a one-line `Off` choice.
///   `713b5476` (the lock-timing metrics) moves nothing in this table — its page states are pinned
///   by `tests/control_surface.rs`, not here.
///
/// Both are the intended 1.5.26 parity fixes (the FX90 Control cleanup §1 rows
/// 1 and 4, measured against the frozen captures at 1920x1080 and 1024x600). FX26g's own subject —
/// the OPEN-card probe painting the console the paint pass paints — is proven where it is built,
/// not here: `control_dry_tests::a_measuring_pass_emits_nothing_and_the_probe_runs_the_body_once`
/// runs the probe and the paint on one build and asserts `h_dry == h_paint`.
// FX96 RE-BLESS (owner-approved items 1/2/4/7/9/12/13, 2026-12-01): the console's dimmer token,
// the four-up Device-status grid, the tile radius, the footer strip, the 48 px tab rail, the one
// uppercase level and the scrollbar thumb all change what these frames paint. The identity these
// digests WITNESS — that the open-card probe's dry pass paints the same console as the base build
// — is unchanged; only the frame it hashes moved. Re-derived with FX26G_REFRESH=1.
const BASE: &[(&str, i32, u64, u64)] = &[
    ("Overview", -1, 0xb912588af0fa4242, 0x8803bd2591eebb14),
    // FX108: the closed more strip lays no tiles (item list changed; the clipped tiles never
    // affected the painted frame), and the QA card's second row repainted its open state.
    ("Overview", 0, 0xffaeae63bcf24c6b, 0x120db20813853c0c),
    ("Overview", 1, 0x0dcc3e1595d76191, 0x91bafb7f8a49dfd6),
    ("Overview", 2, 0x2144614d80573d38, 0xba7ef61b0c770f25),
    ("Display", -1, 0x05bb1edfa973657b, 0x3454346adfa1a00f),
    ("Display", 0, 0xb88d2dc994b1cdca, 0xc22428a2b93d781c),
    // FX98: `Display` open-at 1 alone moves on the DIGEST, not the frame — item 9 put
    // `.visualchoice-title` at weight 750 (`control_disp_visual.rs:163`, was 900). The rig's font
    // dir ships Libre Franklin 400/600/700/800, so `fontreg::weight_score` picks the SAME
    // LibreFranklin-800 face for 900 and 750 (`synthetic_bold` needs a match below 600): the glyphs,
    // the bboxes and the whole pixmap are bit-identical (px `22b38a2a608c4424`, unchanged), while
    // the item hash folds the declared weight. Proven on this tree by pinning line 163 back to 900:
    // the digest returns to 0x3497d5e03e868a58 with the same pixels. Re-derived with FX26G_REFRESH=1.
    // 2.0.0 copy: the Seasonal décor group/density summaries state the FX106/FX107 behaviour
    // (eight SVGs, density placement) — this row's text moved, every other row is unchanged.
    ("Display", 1, 0xb479b2cf7dd3a20f, 0x91f8c4f6fe898d92),
    ("Display", 2, 0x60446578731292b3, 0xff6b8fa9449b7ba9),
    ("Display", 3, 0x089da93a28c096e1, 0x38b37a27e62da8fb),
    ("Display", 4, 0x8cc43d720eb4c709, 0x1e9f35e5197afedf),
    ("Display", 5, 0xf16d6e8df286614d, 0x6c943c286a917c5a),
    ("Calendars", -1, 0x82f71059caf3d759, 0x1b5dc5e548b70c07),
    ("Calendars", 0, 0xcebe46abbbc1ba89, 0xe0f8ff83387df337),
    // OT6/D52: the Calendars layout card's `.cbtn.actionbtn` fills are the BASE pair now
    // (`theme-weather.css:41-46` `--ctrl-fill`, where lite's `lite-performance.css:42-50` kept the
    // quiet pair in every state), so this state's display list and its frame both moved.
    ("Calendars", 1, 0xbbb7fcc6e8318a45, 0xd14e9658b7961335),
    ("Calendars", 2, 0x632f6861d80e8786, 0x2c17a7ceb6ff24b1),
    ("Calendars", 3, 0x740e89b3f9f09a0b, 0xc7a0237914f84580),
    ("Calendars", 4, 0xe54e01ec3690d920, 0x8f26320af87c212d),
    ("Calendars", 5, 0xb87c4b74e9fd1cdb, 0xd801c54424d65452),
    ("Messages", -1, 0x6b7cf15da10627d1, 0xa85716ce5293f166),
    ("Messages", 0, 0xe7c3af26af505eee, 0x3c4db550bfc46208),
    ("Messages", 1, 0x71d61f4ce94e5dc1, 0xca8cb7d74393df97),
    ("Messages", 2, 0x3e80d8371333acf3, 0x0beb5a1fc30a1129),
    ("Messages", 3, 0xfba6e2e5b1cd2bf0, 0xe7ddb8b55a1e5bd5),
    ("Messages", 4, 0x8573583a597eca0c, 0x05f9e3be51e1c2fd),
    ("Messages", 5, 0x4feb2c696f7bdf3d, 0xc8c0eb3dec69b40c),
    // OT6/D52: the Settings page carries FOUR cards (the Performance-profile card retired), so the
    // rail's page body — and this probe, which never loads the page's own models — paints the
    // four-card stack instead of the five-card one. Re-derived with FX26G_REFRESH=1.
    // 2.0.1: the Lists card's summary is `Lists` (was `Lists / optional Microsoft To Do`), so
    // every Settings state's display list and frame moved together.
    ("Settings", -1, 0x9ea1a56a9750dd5b, 0x63e6fdd57c2040d5),
    ("Settings", 0, 0x9ea1a56a9750dd5b, 0x63e6fdd57c2040d5),
    ("Settings", 1, 0x9ea1a56a9750dd5b, 0x63e6fdd57c2040d5),
    ("Settings", 2, 0x9ea1a56a9750dd5b, 0x63e6fdd57c2040d5),
    ("Settings", 3, 0x9ea1a56a9750dd5b, 0x63e6fdd57c2040d5),
    ("Settings", 4, 0x9ea1a56a9750dd5b, 0x63e6fdd57c2040d5),
    ("System", -1, 0x8bb6783bde532a99, 0x545c11f0dc54ba32),
    ("System", 0, 0x85156c33318c19c4, 0xa5d61c3e0d278bc2),
    ("System", 1, 0x0914b6d87af888cd, 0x860f398f35c813a6),
    ("System", 2, 0x81847a859c0b62e9, 0x200a84c8564ffae2),
    ("System", 3, 0x5a6fcda8ead9ddb8, 0xbd5a1ed053217cc2),
    // OT6/D52: the doctor card's `Run safe repairs` button now resolves its paint through
    // `cbtn_paint`'s `--ctrl-safe-repair-{bg,border}` branch (`consistency.css:44`), which folds a
    // different style into the item hash; the RASTERISED frame is bit-identical (px `0161091956a5a620`).
    ("System", 4, 0x03c39adc24408397, 0x0161091956a5a620),
];

fn base_of(page: &str, open: i32) -> Option<(u64, u64)> {
    BASE.iter().find(|(p, o, _, _)| *p == page && *o == open).map(|(_, _, d, px)| (*d, *px))
}

#[test]
fn the_open_card_probe_paints_the_same_console_as_base() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let refresh = std::env::var("FX26G_REFRESH").is_ok();
    let mut rp = Replay::new(load_faces(&dir));
    let mut bad: Vec<String> = Vec::new();
    println!("FX26g frame identity (digest | pixmap FNV-1a, per page state)");
    println!("{:<10} {:>7} {:>18} {:>18} {:>6} {:>8}", "page", "open-at", "digest", "px", "items", "p50 ms");
    for (name, tab, cards) in PAGES {
        for open in -1..cards as i32 {
            let st = if open < 0 { None } else { Some(open as usize) };
            let (d, px, items, _ch, p50) = state(&mut rp, tab, st, 5);
            println!("{name:<10} {open:>7} {d:>18x} {px:>18x} {items:>6} {p50:>8.2}");
            if refresh {
                println!("    (\"{name}\", {open}, 0x{d:016x}, 0x{px:016x}),");
                continue;
            }
            // Non-vacuity: every state paints a display list.
            assert!(items > 20, "{name} open-at {open}: only {items} items — the build is empty?");
            match base_of(name, open) {
                Some((bd, bpx)) => {
                    if (d, px) != (bd, bpx) {
                        bad.push(format!("{name} open-at {open}: digest/pixels moved ({d:016x}/{px:016x} != {bd:016x}/{bpx:016x})"));
                    }
                }
                None => bad.push(format!("{name} open-at {open}: no BASE digest recorded")),
            }
        }
    }
    assert!(bad.is_empty(), "FX26g frame identity:\n{}", bad.join("\n"));
}
// ---------------------------------------------------------------------------------------------
// The weather half: ONE `weathered` render per pass.
// ---------------------------------------------------------------------------------------------

use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, sections::DashboardBuilder};
use dashgo_kiosk::scene_build::sections_wx;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

const WVP: (f64, f64) = (1024.0, 600.0);
const WLABEL: &str = "1024x600";
const EPOCH: i64 = 1_765_000_000_000;

fn vis(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string())).join("fixtures/visual").join(rel)
}

fn chrome_for() -> CalChrome {
    let fs = FeedScene::load(vis(&format!("scenes/dash_{WLABEL}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// The frame window's pixel hash (the same unit `tests/refresh_sections.rs` pins).
fn window_hash(rp: &Replay) -> u64 {
    let (pw, _ph) = (rp.pm.width() as usize, rp.pm.height());
    let (fw, fh) = (WVP.0 as usize, WVP.1 as usize);
    let d = rp.pm.data();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for y in 0..fh {
        for &b in &d[y * pw * 4..y * pw * 4 + fw * 4] { h ^= b as u64; h = h.wrapping_mul(0x100_0000_01b3); }
    }
    h
}

/// A synthetic weather arrival: one daily high moves (`calendar` chips paint temps too).
fn wx_bump(data: &mut DashboardData) {
    let mut raw = if data.weather.raw.is_null() { serde_json::json!({}) } else { data.weather.raw.clone() };
    let t = raw["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(20.0);
    raw["daily"]["temperature_2m_max"][0] = serde_json::json!(t + 7.0);
    data.weather.raw = raw;
}

#[test]
fn one_refresh_renders_the_weather_art_once() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let payload = serde_json::from_slice::<serde_json::Value>(&std::fs::read(vis("payload/dash.json")).expect("payload fixture")).expect("payload json");
    let mut d = data_from_payload(&payload);
    let table = StyleTable::load(&vis(&format!("styles_{WLABEL}.json"))).expect("style table");
    let chrome = chrome_for();
    let profile = table.profile.clone();
    let mut inc = DashboardBuilder::new();
    let mut rp_full = Replay::new(load_faces(&fonts));
    let mut rp_inc = Replay::new(load_faces(&fonts));

    // Full build (the boot path) — one render, and the pixels it paints are the reference.
    // `(full-build render count, refresh render count, dirty names)` for one state.
    let mut one = |data: &mut DashboardData| -> ([u64; 4], Vec<&'static str>) {
        let seam = seam_from(data, &z, EPOCH);
        let clock = seam.clock(data.settings.clock24);
        let a = sections_wx::renders();
        let full = build_dashboard(data, &seam, WVP, &profile, &clock, &z, &chrome, &table, &mut rp_full).scene;
        let b = sections_wx::renders();
        rp_full.paint(&full);
        let want = window_hash(&rp_full);
        let (out, dirty) = inc.refresh(data, &seam, WVP, &profile, &clock, &z, &chrome, &table, &mut rp_inc);
        let c = sections_wx::renders();
        rp_inc.paint(&out.scene);
        assert_eq!(window_hash(&rp_inc), want, "the incremental refresh no longer paints the full build's frame");
        assert_eq!(b - a, 1, "the whole-page build rendered the weather tree {} times (must be 1)", b - a);
        let mut names: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        ([a, c, b - a, c - b], names)
    };

    // Boot: every fingerprint is unset, so the sidebar geometry runs — still ONE render.
    let (boot_r, boot) = one(&mut d);
    assert_eq!(boot_r[3], 1, "a boot pass rendered the weather tree {} times (must be 1)", boot_r[3]);
    assert!(boot.len() >= 6, "boot refresh must dirty (nearly) every section: {boot:?}");

    // No change: still one render (the fingerprint folds the tree the paint would use).
    let (none_r, none) = one(&mut d);
    assert_eq!(none, Vec::<&str>::new(), "a no-change refresh must dirty nothing");
    assert_eq!(none_r[3], 1, "a no-change refresh rendered the weather tree {} times (must be 1)", none_r[3]);

    // Weather arrival: `calendar` + `weather` rebuild, and the weather tree is rendered ONCE for
    // BOTH the fingerprint and the geometry/paint pass — FX26g removed the second render.
    wx_bump(&mut d);
    let (wx_r, names) = one(&mut d);
    assert_eq!(names, ["calendar", "weather"], "a weather arrival dirties calendar chips + weather only");
    assert_eq!(wx_r[3], 1, "a weather-dirty refresh rendered the weather tree {} times (must be 1)", wx_r[3]);
    println!("weather renders per pass: boot {} no-change {} weather-dirty {} (one each)", boot_r[3], none_r[3], wx_r[3]);
}