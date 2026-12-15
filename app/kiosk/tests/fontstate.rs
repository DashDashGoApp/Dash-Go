// T2e runtime font-change tests: (1) settings -> area stack strings exactly like
// settings-runtime.js applyDashboardTypographySettings (incl. the raw-key mono quirk) and the
// stack_changes diff a settings edit implies; (2) the scene seed rewrite (with_stack/with_stacks)
// paints byte-identically to parsing the scene from JSON with the rewritten `ff`; (3) the
// "downloaded" simulation end-to-end: a readable-preset scene rendered with Atkinson MISSING
// (DejaVu fallback, matrix §1/§5), then a synthesized OFL-clean Atkinson (mini_ttf, same
// generation as tests/fontreg.rs) lands in the served dir, FontState rebuilds beside the running
// Replay (a frame painted in that window must be byte-equal to the old-registry frame — no frame
// mixes faces), swap_faces installs the new registry, and the swapped paint must byte-equal a
// full cold paint on a fresh Replay over the new registry (the face-cache flush is complete).
use std::path::PathBuf;

use dashgo_kiosk::render::fontpresets::{self as fp, Area, FontSettings};
use dashgo_kiosk::render::fontreg;
use dashgo_kiosk::render::fontstate::FontState;
use dashgo_kiosk::render::{Face, Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

fn fs(preset: &str, cal: Option<&str>, clock: Option<&str>, wx: Option<&str>, msg: Option<&str>) -> FontSettings {
    FontSettings {
        font_preset: preset.into(),
        calendar_text_font: cal.map(str::to_string),
        clock_text_font: clock.map(str::to_string),
        weather_text_font: wx.map(str::to_string),
        message_text_font: msg.map(str::to_string),
    }
}

/// (1) Settings -> the five slot strings, mirroring applyDashboardTypographySettings:
/// calendar/weather/message always sans; clock/weather-display mono only when the effective RAW
/// key is default/mono; explicit per-area pick beats the global preset.
#[test]
fn area_stacks_match_settings_runtime() {
    let d = fp::preset_stacks("default");
    let r = fp::preset_stacks("readable");
    let m = fp::preset_stacks("mono");

    // all keys default (config-defaults.js:105 + typography defaults): clock + wx-display on mono
    let s = fs("default", Some("default"), Some("default"), Some("default"), Some("default")).area_stacks();
    assert_eq!((s.calendar, s.weather, s.message), (d.0, d.0, d.0));
    assert_eq!((s.clock, s.weather_display), (d.1, d.1));

    // the dev device reality (matrix §1): clock + weather explicitly readable
    let s = fs("default", None, Some("readable"), Some("readable"), None).area_stacks();
    assert_eq!((s.clock, s.weather_display, s.weather), (r.0, r.0, r.0), "readable -> sans slot (readable mono == sans)");
    assert_eq!((s.calendar, s.message), (d.0, d.0), "unpicked areas fall to the global preset");

    // never explicitly picked anywhere: the global preset drives every slot
    let s = fs("mono", None, None, None, None).area_stacks();
    assert_eq!((s.calendar, s.clock, s.weather, s.weather_display, s.message), (m.0, m.1, m.0, m.1, m.0));

    // raw-key mono quirk (tests/fontreg.rs:187-189): unknown key -> default preset stacks, but
    // the RAW key fails ["default","mono"] -> the SANS slot even in the mono slots
    let s = fs("default", None, Some("nope"), None, None).area_stacks();
    assert_eq!(s.clock, d.0, "unknown effective key -> default SANS, not mono");
    assert_eq!(s.weather_display, d.1, "weather-display follows weatherTextFont (None -> global default -> mono slot)");
    let s = fs("nope", None, None, None, None).area_stacks();
    assert_eq!((s.calendar, s.clock), (d.0, d.0), "unknown global key -> default SANS everywhere");

    // stack_changes: only the changed slot's pair, deduplicated across slots
    let old = fs("default", None, None, None, None);
    let new = fs("default", None, Some("readable"), None, None);
    assert_eq!(fp::stack_changes(&old, &new), vec![(d.1, r.0)], "clock (and only clock) moves default-mono -> readable-sans");
    assert_eq!(fp::stack_changes(&old, &old), Vec::<(&str, &str)>::new(), "no edit -> no pairs");
    // a global-preset edit hits all five slots: calendar+message share one pair, clock+wx-display another
    let new = fs("readable", None, None, None, None);
    let ch = fp::stack_changes(&old, &new);
    assert_eq!(ch.len(), 2);
    assert!(ch.contains(&(d.0, r.0)) && ch.contains(&(d.1, r.0)));
    // area_stack remains the single-slot source of truth used above
    assert_eq!(fp::area_stack(Area::Clock, Some("mono"), "default"), m.1);
}

/// (2) The seed rewrite paints byte-identically to parsing the scene from JSON with `ff` already
/// rewritten, and untouched items keep their original hash (so damage/overlay diffing still works).
#[test]
fn scene_stack_retag_equals_source_rewrite() {
    let readable = fp::preset_stacks("readable").0;
    let raw = load("main");
    let base = Scene::from_json(&raw);
    let stacks = base.font_stacks();
    assert!(!stacks.is_empty());

    // retagged scene (simple string mapping over item `ff`)
    let pairs: Vec<(&str, &str)> = stacks.iter().map(|s| (*s, readable)).collect();
    let retagged = base.with_stacks(&pairs);

    // the same page parsed from JSON with every ff replaced at the source
    let mut rew = raw.clone();
    for it in rew["items"].as_array_mut().unwrap() {
        if matches!(it["k"].as_str(), Some("t") | Some("v")) { it["ff"] = Value::String(readable.into()); }
    }
    let from_json = Scene::from_json(&rew);

    let mut r = Replay::new(dashgo_kiosk::render::load_faces(&fonts()));
    r.paint(&retagged);
    let a = r.pm.data().to_vec();
    r.paint(&from_json);
    let b = r.pm.data().to_vec();
    assert_eq!(a, b, "seed retag must paint byte-identically to the source rewrite");

    // with_stack: a matching old stack rewrites (new hash), a non-matching scene is untouched
    let one = base.with_stack(stacks[0], readable);
    assert_ne!(one.items.iter().map(|i| i.hash).collect::<Vec<_>>(), base.items.iter().map(|i| i.hash).collect::<Vec<_>>());
    let none = base.with_stack("__not_a_stack__", readable);
    assert!(base.same_as(&none), "no match -> same scene, all items shared");
    // rewritten items are NOT hash-equal to the source-rewritten parse (different hash recipe is fine;
    // what must never happen is two items with different stacks sharing a runs key — enforced by
    // construction: the retag hash folds (old hash, new stack)). Sequential with_stack over every
    // distinct stack must land where with_stacks did (the fold is what stack_changes + T3 feed):
    let mut one = base.clone();
    for s in &stacks { one = one.with_stack(s, readable); }
    r.paint(&one);
    let c = r.pm.data().to_vec();
    assert_eq!(a, c, "stack-by-stack retag equals the batched retag");
}

/// (3) "Downloaded" simulation, matrix §1 (readable preset, Atkinson missing -> DejaVu Sans) and
/// the no-flash swap contract.
#[test]
fn downloaded_font_swaps_without_mixing_faces() {
    let tmp = PathBuf::from(std::env::temp_dir()).join(format!("dg-fontstate-dl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // the served runtime font dir starts WITHOUT Atkinson (the dev device truth: ~/dashboard/fonts empty)
    let state = FontState::with_sys_dirs(tmp.to_str().unwrap().to_string(), vec![fonts()]);
    let readable = fp::preset_stacks("readable").0;

    let faces1 = state.build();
    assert!(!faces1.iter().any(|f| f.name == "atkinson hyperlegible"), "prerequisite: Atkinson absent");
    assert_eq!(pick_name(&faces1, readable, 700, '8'), ("dejavu sans".to_string(), 700), "readable clock renders DejaVu Sans Bold (matrix §5 device truth)");

    // a readable-preset clock/main scene: every text item on the readable stack
    let raw = load("main");
    let base = Scene::from_json(&raw);
    let pairs: Vec<(&str, &str)> = base.font_stacks().iter().map(|s| (*s, readable)).collect();
    let scene = base.with_stacks(&pairs);

    let mut r = Replay::new(faces1);
    r.paint(&scene);
    let frame1 = r.pm.data().to_vec();
    // warm the caches a running kiosk would hold (shadow/svg/mask land too)
    r.prewarm(&scene);

    // the download lands: SHA-verified pack staged -> the faces exist in the served dir
    std::fs::write(tmp.join("AtkinsonHyperlegible-Regular.ttf"), &mini_ttf("Atkinson Hyperlegible", 400)).unwrap();
    std::fs::write(tmp.join("AtkinsonHyperlegible-Bold.ttf"), &mini_ttf("Atkinson Hyperlegible", 700)).unwrap();
    let faces2 = state.build(); // reloadDashboardFontFaces re-fetch: built OFF TO THE SIDE
    assert!(faces2.iter().any(|f| f.name == "atkinson hyperlegible" && f.weight == 400));
    assert!(faces2.iter().any(|f| f.name == "atkinson hyperlegible" && f.weight == 700));

    // the window between rebuild and swap still paints the OLD registry, byte-equal (no frame can
    // mix faces: faces2 is not installed, and a rebuild never mutates a live registry)
    r.paint(&scene);
    assert_eq!(r.pm.data().to_vec(), frame1, "mid-reload frame must be byte-equal to the pre-download frame");

    // snapshot cache usage right before the swap to prove the flush is selective
    let before: Vec<_> = r.cache_usage().into_iter().map(|(n, b, ..)| (n, b)).collect();
    let get = |v: &[(&'static str, usize)], n: &str| v.iter().find(|(x, _)| *x == n).unwrap().1;

    r.swap_faces(faces2);
    let after: Vec<_> = r.cache_usage().into_iter().map(|(n, b, ..)| (n, b)).collect();
    for n in ["glyph", "run", "measure", "group"] {
        assert_eq!(get(&after, n), 0, "{n} cache is face-keyed and must be flushed by the swap");
    }
    for n in ["shadow", "svg", "mask"] {
        assert_eq!(get(&after, n), get(&before, n), "{n} cache is face-independent and must survive the swap");
    }

    // after the swap the clock resolves to the real Atkinson faces (400 regular + 700 bold, no
    // synthesis at 700/800 — matrix §1: exactly the faces the web @font-face declares)
    let faces_now = r.font_faces();
    assert_eq!(pick_name(faces_now, readable, 700, '8'), ("atkinson hyperlegible".to_string(), 700));
    assert_eq!(pick_name(faces_now, readable, 800, '8'), ("atkinson hyperlegible".to_string(), 700), "800 -> 700 real face, no synthesis");
    assert_eq!(pick_name(faces_now, readable, 400, '8'), ("atkinson hyperlegible".to_string(), 400));

    r.paint(&scene);
    let frame2 = r.pm.data().to_vec();
    // the paint after the swap equals a full cold paint on a fresh Replay over the same registry:
    // nothing face-keyed survived (and nothing pre-swap leaked in)
    let mut r2 = Replay::new(state.build());
    r2.paint(&scene);
    assert_eq!(frame2, r2.pm.data().to_vec(), "swapped paint must byte-equal a cold paint under the new registry");
    assert_ne!(frame1, frame2, "the swap must actually change the rendered faces");
    // deterministic run-to-run on the swapped registry
    r.paint(&scene);
    assert_eq!(r.pm.data().to_vec(), frame2, "post-swap repaints are stable");

    let _ = std::fs::remove_dir_all(&tmp);
}

fn pick_name(faces: &[Face], stack: &str, weight: u32, ch: char) -> (String, u32) {
    let (i, _synth) = fontreg::pick(faces, stack, weight, ch).expect("stack resolves");
    (faces[i].name.to_string(), faces[i].weight)
}

// ----------------------------------------------------------------------------- mini TTF
// Same synthesized minimal-valid-TTF approach as tests/fontreg.rs (our own generated fonts,
// MIT-clean; duplicate because cargo integration tests cannot share modules).
fn mini_ttf(family: &str, weight: u16) -> Vec<u8> {
    fn u16b(v: u16) -> [u8; 2] { v.to_be_bytes() }
    fn u32b(v: u32) -> [u8; 4] { v.to_be_bytes() }
    fn i16b(v: i16) -> [u8; 2] { v.to_be_bytes() }
    let mut head = Vec::new();
    head.extend(u32b(0x0001_0000)); head.extend(u32b(0x0001_0000)); head.extend(u32b(0)); head.extend(u32b(0x5F0F_3CF5));
    head.extend(u16b(0x0003)); head.extend(u16b(1000)); head.extend([0u8; 16]);
    head.extend(i16b(-200)); head.extend(i16b(-200)); head.extend(i16b(1000)); head.extend(i16b(800));
    head.extend(u16b(if weight >= 700 { 1 } else { 0 })); head.extend(u16b(6)); head.extend(u16b(2)); head.extend(u16b(0)); head.extend(u16b(0));
    let mut hhea = Vec::new();
    hhea.extend(u32b(0x0001_0000)); hhea.extend(i16b(800)); hhea.extend(i16b(-200)); hhea.extend(i16b(0));
    hhea.extend(u16b(600)); hhea.extend(i16b(-100)); hhea.extend(i16b(-100)); hhea.extend(i16b(600));
    hhea.extend(i16b(1)); hhea.extend(i16b(0)); hhea.extend(i16b(0)); hhea.extend([0u8; 8]); hhea.extend(i16b(0)); hhea.extend(u16b(1));
    let maxp: Vec<u8> = [u32b(0x0000_5000).to_vec(), u16b(1).to_vec()].concat();
    let hmtx: Vec<u8> = [u16b(600).to_vec(), i16b(0).to_vec()].concat();
    let mut os2 = vec![0u8; 96];
    os2[0..2].copy_from_slice(&u16b(4)); os2[2..4].copy_from_slice(&i16b(500)); os2[4..6].copy_from_slice(&u16b(weight));
    os2[8..10].copy_from_slice(&u16b(5)); os2[52..54].copy_from_slice(&u16b(0x20)); os2[54..56].copy_from_slice(&u16b(0xFFFF));
    os2[56..58].copy_from_slice(&i16b(800)); os2[58..60].copy_from_slice(&i16b(-200));
    os2[62..64].copy_from_slice(&u16b(if weight >= 700 { 0x0020 } else { 0x0040 }));
    os2[64..66].copy_from_slice(&u16b(0x20)); os2[66..68].copy_from_slice(&u16b(0xFFFF));
    os2[68..70].copy_from_slice(&u16b(800)); os2[70..72].copy_from_slice(&u16b(200));
    let utf16: Vec<u8> = family.encode_utf16().flat_map(u16b).collect();
    let sub: &str = if weight >= 700 { "Bold" } else { "Regular" };
    let sub16: Vec<u8> = sub.encode_utf16().flat_map(u16b).collect();
    let mut name_body = Vec::new();
    let strs: [(&[u8], u16); 2] = [(&utf16, 1), (&sub16, 2)];
    let mut storage: Vec<u8> = Vec::new();
    for (s, id) in strs {
        name_body.extend(u16b(3)); name_body.extend(u16b(1)); name_body.extend(u16b(0x409)); name_body.extend(u16b(id));
        name_body.extend(u16b(s.len() as u16)); name_body.extend(u16b(storage.len() as u16));
        storage.extend(s);
    }
    let mut name = Vec::new();
    name.extend(u16b(0)); name.extend(u16b(strs.len() as u16)); name.extend(u16b((6 + 12 * strs.len()) as u16));
    name.extend(name_body); name.extend(storage);
    let mut cmap_sub = Vec::new();
    cmap_sub.extend(u16b(4)); cmap_sub.extend(u16b(24)); cmap_sub.extend(u16b(0));
    cmap_sub.extend(u16b(2)); cmap_sub.extend(u16b(2)); cmap_sub.extend(u16b(0)); cmap_sub.extend(u16b(0));
    cmap_sub.extend(u16b(0xFFFF));
    cmap_sub.extend(u16b(0));
    cmap_sub.extend(u16b(0x0020));
    cmap_sub.extend(i16b((1u16.wrapping_sub(0x0020)) as i16));
    cmap_sub.extend(u16b(0));
    let mut cmap = Vec::new();
    cmap.extend(u16b(0)); cmap.extend(u16b(1)); cmap.extend(u16b(3)); cmap.extend(u16b(1)); cmap.extend(u32b(12));
    cmap.extend(cmap_sub); cmap.extend(u16b(0));
    let mut tables: [(&[u8; 4], &[u8]); 7] = [
        (b"head", &head), (b"hhea", &hhea), (b"maxp", &maxp), (b"OS/2", &os2), (b"hmtx", &hmtx), (b"name", &name), (b"cmap", &cmap),
    ];
    tables.sort_by_key(|(t, _)| *t);
    let n = tables.len() as u16;
    let mut off = 12 + 16 * tables.len();
    let mut body = Vec::new();
    let mut dir = Vec::new();
    for (tag, d) in tables {
        dir.extend(tag); dir.extend(u32b(0)); dir.extend(u32b(off as u32)); dir.extend(u32b(d.len() as u32));
        body.extend(d);
        let pad = (4 - d.len() % 4) % 4;
        body.extend(std::iter::repeat(0u8).take(pad));
        off += d.len() + pad;
    }
    let mut out = Vec::new();
    out.extend(u32b(0x0001_0000)); out.extend(u16b(n));
    let sr = 16 * 2usize.pow((n as f64).log2() as u32);
    out.extend(u16b(sr as u16)); out.extend(u16b((n as f64).log2() as u16)); out.extend(u16b(16 * n - sr as u16));
    out.extend(dir); out.extend(body);
    out
}
