// C5e gates for the multi-day SPAN BAR contents + inner boxes.
//
// (a) DECISION REPLAY (must be 100%): every fillSpanBar/spanSegmentTime case of
//     fixtures/layout/cal_spanbar.json (128 = contL/contR x allDay x start/end x title x
//     clock24, recorded through the REAL bundle JS incl. buildFormatters() for the 12-hour
//     FMT.time path) re-decided by cal_spanbar::fill_span_bar and deep-equal'd against the
//     recorded {kids:[{cls,text}],txt} output — no tolerance.
//
// (b) WEBKIT BOX GATE: two sanitized WebKitGTK 2.52.6 captures of the REAL app rendering a
//     synthetic deterministic span scene (tools/capture/capture_cal_spanbar.sh +
//     wk_cal_spanbar.py; pinned Date, fonts asserted loaded, geometry-only: rects + classes +
//     text LENGTHS, titles re-derived from tests/cal_wrap_generator.rs). Per bar: the kid
//     CLASS sequence must match 100% (that is (a) proven against a real DOM), the bar HEIGHT
//     must be exact 100%, and every kid box (x,y,w,h) must be exact >= 99%; each miss must be
//     explained by a deciding kid's natural text width agreeing with WebKit within 2px (the
//     C5d2 kerning band). Bar left/width/top geometry itself is C5a-gated (cal_plan/cal_geom);
//     this gate anchors children to the CAPTURED bar box so it isolates the C5e model.
//
// Cascade echo: in 1.5.26 `probe.spantitle.fontSize` was the FULL tier title size at BOTH
// viewports (the @media(max-width:1500px) -2px .spantitle rule at calendar.css:22 was DEAD against
// :124). Q1 (owner D52) applies that -2px, so at 1024x600 `.spantitle` is 15px, not 17px:
// `SPANTITLE_DELTAS` records the capture's value and the new one, and `DELTAS` records the kid-box
// offset it produces (the bar height itself does not move — the 29px min-height floor holds).
mod cal_wrap_generator;
use cal_wrap_generator as generator;

use dashgo_kiosk::layout::calendar::cal_chip::chip_sizes;
use dashgo_kiosk::layout::calendar::cal_dates::{add_days, start_of_day, start_of_week};
use dashgo_kiosk::layout::calendar::cal_spanbar::{self as sb, KidKind, SpanBarItem};
use dashgo_kiosk::layout::calendar::cal_spans::{build_span_layout, CalEvent};
use dashgo_kiosk::layout::calendar::cal_wx_geom::R;
use dashgo_kiosk::layout::calendar::cal_wrap::Run;
use dashgo_kiosk::layout::calendar::cal_wrap_cache::WrapCache;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::Value;
use std::collections::BTreeMap;

const VP: [&str; 2] = ["1920x1080", "1024x600"];

/// Q1 (owner D52, DELIBERATE DELTA): `(viewport, 1.5.26 .spantitle px, new px)`.
const SPANTITLE_DELTAS: &[(&str, f64, f64)] = &[("1024x600", 17.0, 15.0)];

/// Q1/Q3 (owner D52, DELIBERATE DELTAS): per `(viewport, kid class)` the box footprint the fixed
/// typography may produce against the same model run on 1.5.26's own typography, as
/// `[|dx| bound, dy exact, |dw| bound, dh exact]`.
///
/// * Q3 gives `.spantitle`/`.spancont` the resolved weight 700 instead of the inherited 400, so
///   the `‹`/`›` continuation glyph widens 5 → 6 px at 1920 (its x moves by ≤1 px when the flex
///   remainder absorbs it) and the grown title loses that 1 px.
/// * Q1 shrinks `.spantitle` 17 → 15 px at 1024: its line box 20 → 17, re-centred by
///   `align-items:center` (+1.5 px y). The bar stays 29 px (the min-height floor) at both tiers.
const DELTAS: &[(&str, &str, [f64; 4])] = &[
    ("1920x1080", "spancont", [1.0, 0.0, 1.0, 0.0]),
    ("1920x1080", "spantitle", [1.0, 0.0, 1.0, 0.0]),
    ("1920x1080", "", [0.0, 0.0, 8.0, 0.0]),
    ("1024x600", "spantitle", [0.0, 1.5, 0.0, -3.0]),
    ("1024x600", "", [0.0, 0.0, 8.0, 0.0]),
];

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

/// Wall token "W y-m-d-h-hi[-x]" -> ms (recorder contract, same as tests/layout_cal.rs).
fn wall(z: &dashgo_kiosk::time::tz::Zone, tok: &str) -> i64 {
    let p: Vec<&str> = tok.strip_prefix('W').expect("wall token").split('-').collect();
    let num = |i: usize| p.get(i).map(|s| s.parse::<i64>().unwrap()).unwrap_or(0);
    z.utc_from_local_pick(num(0), num(1), num(2), num(3), num(4), 0, p.len() > 5 && p[5] == "x")
}

// ---------------------------------------------------------------- (a) decision replay
#[test]
fn fill_span_bar_replays_cal_spanbar_fixture_exactly() {
    let fx = load("cal_spanbar.json");
    assert_eq!(fx["engine"], "node v26.8.1");
    let z = dashgo_kiosk::time::tz::Zone::load_named("America/Chicago");
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), 128);
    let mut mism = vec![];
    for (i, (inp, want)) in inputs.iter().zip(output).enumerate() {
        let a = &inp["a"];
        let item = SpanBarItem {
            all_day: a["allDay"].as_bool().unwrap(),
            start_ms: a["start"].as_str().map(|t| wall(&z, t)),
            end_ms: a["end"].as_str().map(|t| wall(&z, t)),
            title: a["title"].as_str().unwrap(),
            cont_l: a["contL"].as_bool().unwrap(),
            cont_r: a["contR"].as_bool().unwrap(),
        };
        let got = sb::content_json(&sb::fill_span_bar(&z, a["clock24"].as_bool().unwrap(), &item));
        if got != *want {
            mism.push(format!("#{i}: in {a} got {got} want {want}"));
        }
    }
    assert!(mism.is_empty(), "fillSpanBar decision replay mismatches:\n{}", mism.join("\n"));
    // Coverage sanity: the grid really recorded fallback bars, both arrows, both clock modes.
    let mut seen = [0usize; 4];
    for w in output {
        if w["txt"].is_string() {
            seen[0] += 1;
        }
        let t = serde_json::to_string(w).unwrap();
        if t.contains('\u{2039}') {
            seen[1] += 1;
        }
        if t.contains('\u{203A}') {
            seen[2] += 1;
        }
        if t.contains("AM") || t.contains("PM") {
            seen[3] += 1;
        }
    }
    assert!(seen[0] > 0 && seen[1] > 0 && seen[2] > 0 && seen[3] > 0, "grid coverage: {seen:?}");
    eprintln!("cal_spanbar fixture: 128/128 decisions exact (fallback {} /L {} /R {} clock12 {})", seen[0], seen[1], seen[2], seen[3]);
}

// ---------------------------------------------------------------- (b) scene re-derivation
// The wk_cal_spanbar.py scene, point-for-point in Rust: pinned today 2026-11-19, wa/wb 2/4 ->
// 7 week rows from Sunday 2026-11-01. Day offsets d are from 2026-11-01, all local wall times.
fn scene(z: &dashgo_kiosk::time::tz::Zone) -> (Vec<CalEvent>, i64) {
    let d_ms = |d: i64, h: i64, mi: i64| z.utc_from_local(2026, 11, 1 + d, h, mi, 0);
    let cal = |ci: usize| -> (&'static str, &'static str, &'static str) {
        match ci {
            1 => ("holiday", "#d18a8a", ""),
            2 => ("birthday", "#9a8fb0", ""),
            3 => ("", "#8ab4d4", "chore-wheel"),
            4 => ("", "#c9b458", "maintenance"),
            _ => ("", "#7fd6a8", ""),
        }
    };
    let mk = |s: (i64, i64, i64), e: Option<(i64, i64, i64)>, all_day: bool, title: String, ci: usize| -> CalEvent {
        let (tag, color, owner) = cal(ci);
        CalEvent {
            start_ms: d_ms(s.0, s.1, s.2),
            end_ms: e.map(|(d, h, m)| d_ms(d, h, m)),
            all_day,
            title,
            cal_tag: tag.into(),
            cal_color: color.into(),
            uid_len: 0,
            cal_name_len: 5,
            owner_for_sig: owner.into(),
            owner_raw: owner.into(),
        }
    };
    let t = generator::title;
    let evs = vec![
        mk((1, 0, 0), Some((4, 0, 0)), true, t(7), 0), // E0 all-day single row -> plain fallback
        mk((2, 0, 0), Some((9, 0, 0)), true, "Event B0".into(), 1), // E1 all-day cross-row conts
        mk((1, 9, 0), Some((3, 7, 0)), false, "Event C0".into(), 0), // E2 timed both times
        mk((4, 20, 0), Some((9, 6, 0)), false, "Event D0".into(), 2), // E3 timed cross-row
        mk((15, 0, 0), Some((17, 0, 0)), true, String::new(), 0), // E4 empty title -> (no title)
        mk((14, 9, 0), Some((16, 17, 0)), false, t(159), 0), // E5 120-char shrink case
        mk((8, 22, 0), Some((10, 0, 0)), false, "Event E0".into(), 3), // E9 end -> "00:00"
        mk((22, 0, 0), Some((27, 0, 0)), true, "Event F0".into(), 1), // lane pack row 3, 3 lanes
        mk((22, 8, 0), Some((24, 18, 0)), false, "Event G0".into(), 0),
        mk((23, 0, 0), Some((28, 0, 0)), true, "Event H0".into(), 2),
    ];
    let today = d_ms(18, 0, 0); // 2026-11-19
    let first_week = add_days(z, start_of_week(z, start_of_day(z, today), 0), -14);
    (evs, first_week)
}

#[derive(Default)]
struct Tally {
    per: BTreeMap<String, (usize, usize, Vec<String>)>, // exact, explained (band<=2px), details
    miss_unexplained: Vec<String>,
    height_exact: usize,
    height_n: usize,
    cls_exact: usize,
    cls_n: usize,
    /// Q1 deltas applied, per kid class (anti-rot: a listed class must be exercised).
    delta_seen: BTreeMap<String, usize>,
}

#[test]
fn spanbar_kid_boxes_match_webkit_gtk() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let (sans, _) = dashgo_kiosk::render::fontpresets::preset_stacks("default");
    let z = dashgo_kiosk::time::tz::Zone::load_named("America/Chicago");
    let (events, first_week) = scene(&z);
    let mut report: Vec<(String, Tally)> = vec![];

    for vp in VP {
        let cap = load(&format!("webkit_cal_spanbar_{vp}.json"));
        assert_eq!(cap["engine"], "WebKitGTK 2.52.6", "{vp}: engine pin");
        assert_eq!(cap["sanitized"], Value::Bool(true), "{vp}: sanitized");
        for need in ["dm mono/500:loaded", "libre franklin/700:loaded"] {
            assert!(cap["fontFaces"].as_array().unwrap().iter().any(|f| f.as_str().unwrap() == need), "{vp}: {need} must be loaded");
        }
        assert_eq!(cap["cfg"]["wa"], 2);
        assert_eq!(cap["cfg"]["wb"], 4);
        assert_eq!(cap["cfg"]["clock24"], true);
        let vw = cap["innerW"].as_f64().unwrap();
        let tier = cap["fit"].as_str().unwrap();
        let sizes = chip_sizes(tier, vw, 0.0);
        // Q1: `.spantitle` is the schedule's title size; at ≤1500 px the media −2px applies.
        let cap_spantitle: f64 = cap["probe"]["spantitle"]["fontSize"].as_str().unwrap().trim_end_matches("px").parse().unwrap();
        match SPANTITLE_DELTAS.iter().find(|(v, _, _)| *v == vp) {
            Some((_, old, new)) => {
                assert_eq!(cap_spantitle, *old, "{vp}: the capture's own .spantitle size");
                assert_eq!(sizes.etitle, *new, "{vp}: Q1 must shrink .spantitle to {new}px");
                assert_ne!(sizes.etitle, cap_spantitle, "{vp}: listed as a Q1 delta but still 1.5.26's size");
            }
            None => assert_eq!(cap_spantitle, sizes.etitle, "{vp}: .spantitle size"),
        }
        assert_eq!(cap["probe"]["spantime"]["fontSize"], format!("{}px", sizes.time), "{vp}: .spantime size");

        let layout = build_span_layout(&z, first_week, 7, &events);
        let bars: Vec<&Value> = cap["bars"].as_array().unwrap().iter().collect();
        assert_eq!(bars.len(), 12, "{vp}: scene bar count");
        let mut rp = Replay::new(faces.clone());
        let mut cache = WrapCache::new();
        let mut t = Tally::default();
        let mut bi = 0usize;
        for (wi, wk) in layout.weeks.iter().enumerate() {
            for it in &wk.items {
                let bar = bars[bi];
                bi += 1;
                let tag = format!("{vp} bar#{bi} w{wi}");
                let ev = &events[it.ev];
                let bb = bar["box"].as_array().unwrap();
                let bbar = R { x: bb[0].as_f64().unwrap(), y: bb[1].as_f64().unwrap(), w: bb[2].as_f64().unwrap(), h: bb[3].as_f64().unwrap() };
                assert_eq!(bar["w"].as_i64().unwrap() as usize, wi, "{tag}: week walk");
                assert_eq!(bar["c0"].as_str().unwrap(), it.c0.to_string(), "{tag}: c0 (scene drift?)");
                assert_eq!(bar["c1"].as_str().unwrap(), it.c1.to_string(), "{tag}: c1 (scene drift?)");
                let item = SpanBarItem { all_day: ev.all_day, start_ms: Some(ev.start_ms), end_ms: ev.end_ms, title: &ev.title, cont_l: it.cont_l, cont_r: it.cont_r };
                let content = sb::fill_span_bar(&z, true, &item);
                t.height_n += 1;
                let h_pred = sb::spanbar_height(&sizes);
                if (h_pred - bb[3].as_f64().unwrap()).abs() < 1e-9 {
                    t.height_exact += 1;
                } else {
                    t.miss_unexplained.push(format!("{tag}: bar height want {} got {}", bb[3], h_pred));
                }
                // fallback bar: no element children, text length = title (or "(no title)")
                let wk_kids = bar["kids"].as_array().unwrap();
                let mine_cls: Vec<&str> = match &content {
                    sb::SpanBarContent::Kids(k) => k.iter().map(|k| k.cls).collect(),
                    sb::SpanBarContent::Plain(p) => {
                        assert_eq!(bar["tl"].as_u64().unwrap() as usize, p.chars().count(), "{tag}: fallback text length");
                        vec![]
                    }
                };
                t.cls_n += 1;
                if wk_kids.len() == mine_cls.len() && wk_kids.iter().zip(&mine_cls).all(|(k, c)| k["cls"].as_str().unwrap() == *c) {
                    t.cls_exact += 1;
                } else {
                    panic!("{tag}: kid class sequence mismatch: capture {:?} vs port {mine_cls:?}", wk_kids.iter().map(|k| k["cls"].as_str().unwrap()).collect::<Vec<_>>());
                }
                // Two models of the same bar, through the SAME C5d3b cached fast path:
                //  (b1) the 1.5.26 typography of the capture — title/cont at the body weight 400
                //       and `.spantitle` at the captured size — must reproduce WebKit exactly;
                //  (b2) the fixed typography (`CalType` weight, Q3; the Q1-shrunk `.spantitle`)
                //       may differ from (b1) only inside the footprint `DELTAS` declares.
                let cal = dashgo_kiosk::data::caltype::CalType::default();
                let cal_cap = dashgo_kiosk::data::caltype::CalType { weight: 400, ..cal };
                let sizes_cap = dashgo_kiosk::layout::calendar::cal_chip::ChipSizes { etitle: cap_spantitle, ..sizes };
                let mut naturals: Vec<f64> = Vec::new();
                let mut nat_cap = |text: &str, kind: KidKind| -> f64 {
                    let w = match kind {
                        KidKind::TimeStart | KidKind::TimeEnd => {
                            let mut m = |s: &str, st: &str, wt: u32, p: f32, l: f32| rp.measure(s, st, wt, p, l).width as f64;
                            Run::time(text, sizes_cap.time).width_cached(&mut m, &mut cache)
                        }
                        KidKind::Title => {
                            let mut m = |s: &str, st: &str, wt: u32, p: f32, l: f32| rp.measure(s, st, wt, p, l).width as f64;
                            cache.pen(text, cal_cap.stack, cal_cap.weight, sizes_cap.etitle as f32, 0.0, text.chars().count(), &mut m)
                        }
                        _ => {
                            let mut m = |s: &str, st: &str, wt: u32, p: f32, l: f32| rp.measure(s, st, wt, p, l).width as f64;
                            cache.pen(text, cal_cap.stack, cal_cap.weight, sizes_cap.title as f32, 0.0, text.chars().count(), &mut m)
                        }
                    };
                    naturals.push(w);
                    w
                };
                let boxes = sb::spanbar_boxes(bbar, &content, &sizes_cap, &mut nat_cap);
                for (j, ((cls, got), want)) in boxes.iter().zip(wk_kids).enumerate() {
                    let wb = want["box"].as_array().unwrap();
                    let want4 = [wb[0].as_f64().unwrap(), wb[1].as_f64().unwrap(), wb[2].as_f64().unwrap(), wb[3].as_f64().unwrap()];
                    let mine = [got.x, got.y, got.w, got.h];
                    let dmax = (0..4).map(|k| (want4[k] - mine[k]).abs()).fold(0.0f64, f64::max);
                    let e = t.per.entry(cls.to_string()).or_default();
                    if dmax == 0.0 {
                        e.0 += 1;
                        continue;
                    }
                    // Explained iff some FIXED kid in this bar has |natural − WebKit laid width|
                    // within the 2px band — the title width IS the remainder `content − Σ others
                    // − gaps`, so a kid AFTER the title decides it too. Fixed kids are the only
                    // text-driven input this model takes.
                    let mut band = f64::MAX;
                    let mut who = String::new();
                    for i2 in 0..mine_cls.len() {
                        if mine_cls[i2] == "spantitle" {
                            continue;
                        }
                        let wweb = wk_kids[i2]["box"][2].as_f64().unwrap();
                        let d = (naturals[i2] - wweb).abs();
                        if d < band {
                            band = d;
                            who = format!("'{}@{i2}' natural {} vs webkit {wweb}", mine_cls[i2], naturals[i2]);
                        }
                    }
                    let detail = format!("{tag} kid{j} .{cls} want {want4:?} got {mine:?} dmax {dmax:.4}; nearest band {band:.4} via {who}");
                    if band <= 2.0 {
                        e.1 += 1;
                        if e.2.len() < 4 {
                            e.2.push(detail);
                        }
                    } else {
                        t.miss_unexplained.push(detail);
                    }
                }
                // (b2) the fixed typography's footprint, measured against (b1) per kid.
                let mut nat_fix = |text: &str, kind: KidKind| -> f64 {
                    match kind {
                        KidKind::TimeStart | KidKind::TimeEnd => {
                            let mut m = |s: &str, st: &str, wt: u32, p: f32, l: f32| rp.measure(s, st, wt, p, l).width as f64;
                            Run::time(text, sizes.time).width_cached(&mut m, &mut cache)
                        }
                        KidKind::Title => {
                            let mut m = |s: &str, st: &str, wt: u32, p: f32, l: f32| rp.measure(s, st, wt, p, l).width as f64;
                            cache.pen(text, cal.stack, cal.weight, sizes.etitle as f32, 0.0, text.chars().count(), &mut m)
                        }
                        _ => {
                            let mut m = |s: &str, st: &str, wt: u32, p: f32, l: f32| rp.measure(s, st, wt, p, l).width as f64;
                            cache.pen(text, cal.stack, cal.weight, sizes.title as f32, 0.0, text.chars().count(), &mut m)
                        }
                    }
                };
                let boxes_fix = sb::spanbar_boxes(bbar, &content, &sizes, &mut nat_fix);
                for ((cls, a), (_, b)) in boxes.iter().zip(&boxes_fix) {
                    let d = [b.x - a.x, b.y - a.y, b.w - a.w, b.h - a.h];
                    let zero = [0.0; 4];
                    let r = DELTAS.iter().find(|(v, c, _)| *v == vp && *c == *cls).map(|(_, _, r)| *r).unwrap_or(zero);
                    // dy/dh are EXACT projected values; dx/dw are bounded allowances (where the
                    // flex remainder lands depends on the kid's position in the bar).
                    assert!((d[1] - r[1]).abs() < 1e-6 && (d[3] - r[3]).abs() < 1e-6,
                        "{tag} .{cls}: dy/dh {:?} vs the declared Q1/Q3 footprint {:?}", [d[1], d[3]], [r[1], r[3]]);
                    assert!(d[0].abs() <= r[0] + 1e-6 && d[2].abs() <= r[2] + 1e-6,
                        "{tag} .{cls}: dx/dw {:?} outside the declared Q1/Q3 footprint |dx|<={}, |dw|<={}", [d[0], d[2]], r[0], r[2]);
                    if d.iter().any(|v| v.abs() > 1e-6) {
                        *t.delta_seen.entry(cls.to_string()).or_default() += 1;
                    }
                }
            }
        }
        assert_eq!(bi, bars.len(), "{vp}: Rust scene produced {bi} bars, capture has {}", bars.len());
        // Anti-rot: every deliberate delta this viewport declares must have been applied to a real
        // kid (a fix that silently reverts leaves the class unmatched and fails here).
        for (_, c, _) in DELTAS.iter().filter(|(v, _, _)| *v == vp) {
            let n = t.delta_seen.get(*c).copied().unwrap_or(0);
            assert!(n > 0, "{vp}: the DELIBERATE delta for .{c} never applied — did the fix revert?");
        }
        report.push((vp.to_string(), t));
    }

    let mut hard = false;
    for (vp, t) in &report {
        let total: usize = t.per.values().map(|e| e.0 + e.1).sum();
        let exact: usize = t.per.values().map(|e| e.0).sum();
        println!(
            "{vp}: bars {} | kid boxes {}/{} exact ({:.1}%) + explained {} | bar heights {}/{} exact | class sequences {}/{}",
            t.height_n,
            exact,
            total,
            100.0 * exact as f64 / total.max(1) as f64,
            total - exact,
            t.height_exact,
            t.height_n,
            t.cls_exact,
            t.cls_n
        );
        for (cls, e) in &t.per {
            println!("  .{cls}: exact {} explained {} misses {:?}", e.0, e.1, e.2);
        }
        if t.height_exact != t.height_n {
            hard = true;
        } // 100% bar heights
        if t.cls_exact != t.cls_n {
            hard = true;
        } // 100% decision sequences
        if (exact as f64) < 0.99 * (total as f64) {
            hard = true;
        } // 99% kid boxes
        if !t.miss_unexplained.is_empty() {
            hard = true;
            for d in &t.miss_unexplained {
                println!("  UNEXPLAINED {d}");
            }
        }
    }
    assert!(!hard, "C5e spanbar gate targets missed (see table above)");
}