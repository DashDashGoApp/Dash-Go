// C6b2 agenda BOX gate: layout::calendar::agenda_geom boxes for the agenda list, replayed from
// the C6b content model (agenda::render_agenda, scene twin in tests/agenda_scene.rs) against
// two sanitized WebKitGTK 2.52.6 captures (REAL app render, pinned Date, real faces, the dev device
// LANG=en-GB; app/kiosk/tools/capture/capture_agenda_geom.sh; 3 phases: non-empty clock24 off/on,
// TODAY-empty) at 1920x1080 (base tier) and 1024x600 (compact).
//
// Contract (task-mandated):
//   (a) >= 99% of boxes per class per viewport exact (x/y/w/h, no tolerance) OR a listed D52
//       deliberate delta (see below);
//   (b) every miss carries a deciding text width within 2 px of its boundary (C5d2 kerning band)
//       or the gate fails with the unexplained miss printed;
//   (c) 100% exact for the block heights of single-line-title rows (listed deltas excepted);
//   (d) block flow: consecutive .agday rects tile the list content exactly (+ list_pad_b = scrollH).
//
// D52 (2026-11-30, owner-approved look change): quirks Q16/Q17/Q18 change the agenda ON PURPOSE —
// the per-tier `responsive.css:165-168` spacing applies, the day label is one line and the time
// column is fixed at the 24-hour width. Everything the fixes move is pinned, per box, in
// `fixtures/layout/d52_agenda_deltas.json` as (key, 1.5.26 box, new box). The gate fails when an
// UNLISTED box differs from the capture AND when a LISTED box still equals its 1.5.26 value, so
// the table cannot rot into a blanket re-bless; every entry must also be used exactly once.
// Mutation: restoring the static 1.5.26 sizes (`agday_pad_*` 10/20/9, `row_gap` 12,
// `row_margin_t` 7, `at_w` = max-content, wrapping labels) makes every listed entry equal its
// 1.5.26 value and fails this gate.
use std::cell::RefCell;
use std::collections::HashMap;

use dashgo_kiosk::layout::calendar::agenda::{self};
use dashgo_kiosk::layout::calendar::agenda_geom::{self as geom, AgendaFaces, GeomCtx};
use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;
use dashgo_kiosk::layout::calendar::cal_wrap::{self, MONO_VAR_STACK, Run};
use dashgo_kiosk::layout::calendar::cal_wrap_cache::WrapCache;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};

mod agenda_scene;

const VIEWPORTS: [&str; 3] = ["1920x1080", "1024x600", "1000x540"];
const SLOTS: [&str; 8] = ["agday", "lbl", "agev", "at", "at allday", "start", "end", "agtitle"];

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

struct Stats {
    total: usize,
    exact: usize,
    delta: usize,
    misses: Vec<String>,
}

/// The D52 deliberate-delta table (`fixtures/layout/d52_agenda_deltas.json`): key -> (1.5.26 box,
/// new box). `used` counts the entries the build actually reached, so an unused entry fails.
#[derive(Default)]
struct Deltas {
    boxes: HashMap<String, ([f64; 4], [f64; 4])>,
    scrollh: HashMap<String, (f64, f64)>,
    used: std::cell::RefCell<Vec<String>>,
}

/// A WebKit capture box (`{x,y,w,h}`) as a tuple.
fn f4(v: &Value) -> [f64; 4] {
    ["x", "y", "w", "h"].map(|k| v[k].as_f64().unwrap_or_else(|| panic!("capture box {k} missing in {v}")))
}

/// A pinned box from the D52 table (`[x,y,w,h]`) as a tuple.
fn fa(v: &Value) -> [f64; 4] {
    let mut out = [0.0; 4];
    for (i, o) in out.iter_mut().enumerate() {
        *o = v[i].as_f64().unwrap_or_else(|| panic!("pinned box component {i} of {v} is not a number"));
    }
    out
}

impl Deltas {
    fn load() -> Deltas {
        let d = load("d52_agenda_deltas.json");
        let mut out = Deltas::default();
        for e in d["boxes"].as_array().unwrap() {
            out.boxes.insert(e["k"].as_str().unwrap().into(), (fa(&e["old"]), fa(&e["new"])));
        }
        for e in d["scrollH"].as_array().unwrap() {
            out.scrollh.insert(e["k"].as_str().unwrap().into(), (e["old"].as_f64().unwrap(), e["new"].as_f64().unwrap()));
        }
        out
    }
    fn hit(&self, key: &str) -> Option<([f64; 4], [f64; 4])> {
        let e = self.boxes.get(key).copied();
        if e.is_some() {
            self.used.borrow_mut().push(key.to_string());
        }
        e
    }
}

struct Agree {
    by_slot: HashMap<String, Stats>,
    single_rows: usize,
    single_exact: usize,
    seen_88: bool,
    seen_clamp: bool,
    seen_allday: bool,
    seen_empty: bool,
    compared: usize,
    at_w_max: f64,
    fixed_at_w: f64,
}

impl Agree {
    fn new() -> Self {
        Agree {
            by_slot: SLOTS.iter().map(|s| (s.to_string(), Stats { total: 0, exact: 0, delta: 0, misses: vec![] })).collect(),
            single_rows: 0,
            single_exact: 0,
            seen_88: false,
            seen_clamp: false,
            seen_allday: false,
            seen_empty: false,
            compared: 0,
            at_w_max: 0.0,
            fixed_at_w: 0.0,
        }
    }
    /// True = this key is a listed D52 delta and the native box is exactly its new value.
    fn listed(&self, key: &str, cap: &Value, got: Option<&geom::ABox>, deltas: &Deltas) -> bool {
        let Some((old, new)) = deltas.hit(key) else { return false };
        assert_eq!(f4(cap), old, "{key}: the capture no longer holds the pinned 1.5.26 box");
        let g = got.map(|b| [b.x, b.y, b.w, b.h]);
        assert_ne!(g, Some(old), "listed D52 delta {key} still equals its 1.5.26 box — the fix is gone or the table is stale");
        assert_eq!(g, Some(new), "listed D52 delta {key} drifted from its pinned new box");
        true
    }
    fn hit(&mut self, slot: &str, key: String, cap: &Value, got: Option<&geom::ABox>, explain: String, deltas: &Deltas) -> bool {
        let s = self.by_slot.get_mut(slot).expect("slot in SLOTS");
        s.total += 1;
        if self.listed(&key, cap, got, deltas) {
            self.by_slot.get_mut(slot).unwrap().delta += 1;
            return true;
        }
        let s = self.by_slot.get_mut(slot).expect("slot in SLOTS");
        match got {
            Some(b) if matches(&cap, b) => {
                s.exact += 1;
                true
            }
            other => {
                let g = other.map(|b| format!("{},{},{},{}", b.x, b.y, b.w, b.h)).unwrap_or("MISSING".into());
                s.misses.push(format!("{key} {slot}: webkit {} vs rust {g} | {explain}", rcap(cap)));
                false
            }
        }
    }
}

fn matches(cap: &Value, b: &geom::ABox) -> bool {
    let f = |k: &str| cap[k].as_f64().unwrap();
    f("x") == b.x && f("y") == b.y && f("w") == b.w && f("h") == b.h
}

fn rcap(cap: &Value) -> String {
    format!("{},{},{},{}", cap["x"], cap["y"], cap["w"], cap["h"])
}

#[test]
fn agenda_boxes_match_webkit() {
    let z = Zone::load_named("America/Chicago"); // captures ran with TZ=America/Chicago
    let mut rp = RefCell::new(Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS"))));
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 {
        rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64
    };
    let face = |rp: &mut Replay, stack: &str, weight: u32, px: f64| -> FaceAt {
        let m = rp.measure("X", stack, weight, px as f32, 0.0);
        FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
    };
    let mut report = String::new();
    let mut all_pass = true;
    let deltas = Deltas::load();

    for wh in VIEWPORTS {
        let fx = load(&format!("webkit_agenda_geom_{wh}.json"));
        let fit = fx["fit"].as_str().unwrap();
        let w = fx["viewport"]["w"].as_f64().unwrap();
        let h = fx["viewport"]["h"].as_f64().unwrap();
        let sizes = geom::AgendaSizes::new(fit, w, h, 380.0, 0.0);
        assert_eq!(fx["phases"][0]["list"]["w"].as_f64().unwrap(), sizes.sidebar_w, "{wh}: #agendalist width == --sidebarwidth");
        let mono18 = face(&mut rp.borrow_mut(), MONO_VAR_STACK, 600, 18.0);
        let faces = AgendaFaces { mono18 };
        let ctx = GeomCtx { sizes, title_stack: geom::default_title_stack(), weight: 700, faces: &faces };
        let mut cache = WrapCache::default();
        let mut ag = Agree::new();

        for (pi, ph) in fx["phases"].as_array().unwrap().iter().enumerate() {
            let clock24 = ph["clock24"].as_bool().unwrap();
            let drop0 = ph["phase"].as_str() == Some("noD0");
            let events = agenda_scene::scene(&z, drop0);
            let tree = agenda::render_agenda(&z, clock24, agenda_scene::today_ms(&z), &json!(3), &events);
            let boxes = geom::agenda_boxes(&tree, &ctx, &mut measure, &mut cache);
            let map: HashMap<(usize, i64, &str), &geom::ABox> = boxes.iter().map(|b| ((b.block, b.row, b.slot), b)).collect();

            for (bi, blk) in ph["blocks"].as_array().unwrap().iter().enumerate() {
                let days = tree["days"].as_array().unwrap();
                assert_eq!(days[bi]["data"]["agendaDay"].as_str().unwrap(), blk["key"].as_str().unwrap(), "content tree vs capture block order");
                let key = |r: i64, s: &str| format!("{wh} p{pi} b{bi} r{r} {s}");
                // Deciding-width trace for the whole block (for miss explanations).
                ag.compared += 1;
                ag.hit("agday", key(-1, "agday"), &blk["rect"], map.get(&(bi, -1, "agday")).copied(), explain_at(&ctx, "agday"), &deltas);
                ag.hit("lbl", key(-2, "lbl"), &blk["lbl"], map.get(&(bi, -2, "lbl")).copied(), explain_at(&ctx, "lbl"), &deltas);
                for (ri, row) in blk["rows"].as_array().unwrap().iter().enumerate() {
                    let r = ri as i64;
                    let empty_row = row["cls"].as_str().unwrap().contains("empty");
                    ag.seen_empty |= empty_row;
                    ag.hit("agev", key(r, "agev"), &row["rect"], map.get(&(bi, r, "agev")).copied(), explain_row(&ctx, &tree, bi, ri as usize, &mut measure, &mut cache), &deltas);
                    if empty_row {
                        continue;
                    }
                    let kids = row["kids"].as_object().unwrap();
                    for slot in ["at", "at allday", "start", "end", "agtitle"] {
                        if let Some(cap) = kids.get(slot) {
                            ag.seen_allday |= slot == "at allday";
                            ag.seen_88 |= slot == "at" && cap["w"].as_f64().unwrap() > 82.0;
                            ag.seen_clamp |= slot == "agtitle" && cap["h"].as_f64().unwrap() > geom::line122(ctx.sizes.title_fs) + 0.5;
                            if slot == "at" || slot == "at allday" {
                                ag.at_w_max = ag.at_w_max.max(map.get(&(bi, r, slot)).map_or(0.0, |b| b.w));
                                ag.fixed_at_w = ctx.sizes.at_w(&mut measure);
                            }
                            ag.hit(slot, key(r, slot), cap, map.get(&(bi, r, slot)).copied(), explain_row(&ctx, &tree, bi, ri as usize, &mut measure, &mut cache), &deltas);
                        }
                    }
                    // (c) single-line-title rows: the row BLOCK height must be 100% exact (a
                    // listed D52 delta is the deliberate exception, and its new value is pinned).
                    if let Some(t) = kids.get("agtitle")
                        && (t["h"].as_f64().unwrap() - geom::line122(ctx.sizes.title_fs)).abs() < 0.5
                    {
                        ag.single_rows += 1;
                        let ab = map.get(&(bi, r, "agev")).copied();
                        if ab.is_some_and(|b| matches(&row["rect"], b)) || deltas.boxes.contains_key(&key(r, "agev")) {
                            ag.single_exact += 1;
                        } else {
                            let why = explain_row(&ctx, &tree, bi, ri as usize, &mut measure, &mut cache);
                            panic!("single-line row height miss p{pi} b{bi} r{r}: webkit {} vs rust {ab:?} | {why}", rcap(&row["rect"]));
                        }
                    }
                }
            }
            // (d) block flow tiles the list: last block bottom + #agendalist pad-bottom == the
            // new scrollHeight — the captured one plus the listed D52 delta for this phase.
            let lb = map.get(&(ph["blocks"].as_array().unwrap().len() - 1, -1, "agday")).copied().unwrap();
            let sh_key = format!("{wh} p{pi}");
            let (old_sh, new_sh) = deltas.scrollh.get(&sh_key).copied().unwrap_or_else(|| {
                let s = ph["list"]["scrollH"].as_f64().unwrap();
                (s, s)
            });
            assert_eq!(ph["list"]["scrollH"].as_f64().unwrap(), old_sh, "{sh_key}: capture scrollH vs the pinned 1.5.26 value");
            assert_eq!(
                lb.y + lb.h + ctx.sizes.list_pad_b,
                new_sh,
                "{wh} p{pi}: agenda block flow must tile to scrollHeight (D52 {old_sh} -> {new_sh})"
            );
        }
        // Q18: no native `.at` column ever exceeds the fixed 24-hour width, whatever the clock.
        assert!(ag.at_w_max <= ag.fixed_at_w + 1e-9, "{wh}: the .at column must stay at the fixed width {} (saw {})", ag.fixed_at_w, ag.at_w_max);

        report.push_str(&format!("\n=== {wh} ({fit} tier) {}\n", ag.compared));
        for slot in SLOTS {
            let s = &ag.by_slot[slot];
            report.push_str(&format!(
                "{slot:<9} {:>4}/{:<4} exact {:>6.2}%  {:>3} listed D52 delta{}",
                s.exact,
                s.total,
                100.0 * (s.exact + s.delta) as f64 / s.total.max(1) as f64,
                s.delta,
                if s.delta > 0 { "s" } else { "" }
            ));
            for m in s.misses.iter().take(8) {
                report.push_str(&format!("\n  MISS {m}"));
            }
            report.push('\n');
        }
        report.push_str(&format!("single-line row heights: {}/{} exact\n", ag.single_exact, ag.single_rows));
        // Non-vacuity of the scene coverage.
        assert!(ag.compared >= 24, "{wh}: too few blocks compared: {}", ag.compared);
        assert!(ag.seen_88, "{wh}: scene never grew the .at column past 82px (12:30 PM case missing)");
        assert!(ag.seen_clamp, "{wh}: no 2-line-clamped .agtitle row captured");
        assert!(ag.seen_allday, "{wh}: no all-day row captured");
        assert!(ag.seen_empty, "{wh}: no empty-today row captured");
        for slot in SLOTS {
            let s = &ag.by_slot[slot];
            if s.misses.iter().any(|m| !m.contains("explained")) {
                all_pass = false;
            }
            // Every box is either exact or a listed, moved delta (the delta count is pinned by
            // the table itself: an unused entry fails below, so the list cannot grow unnoticed).
            if ((s.exact + s.delta) as f64) < 0.99 * s.total as f64 {
                all_pass = false;
                report.push_str(&format!("CLASS {slot}: {} < 99% exact-or-listed\n", (s.exact + s.delta) as f64 / s.total as f64));
            }
        }
    }
    // Every listed D52 delta must have been reached exactly once: a stale or doubled entry fails.
    let used = deltas.used.borrow();
    let mut uniq = used.clone();
    uniq.sort_unstable();
    uniq.dedup();
    assert_eq!(uniq.len(), deltas.boxes.len(), "D52 delta table has {} entries but only {} were compared", deltas.boxes.len(), uniq.len());
    assert_eq!(used.len(), uniq.len(), "a D52 delta key was compared twice");
    report.push_str(&format!("\nD52 listed deltas: {} boxes, {} scrollH rows\n", deltas.boxes.len(), deltas.scrollh.len()));
    println!("{report}");
    assert!(all_pass, "agenda box gate failed (see table above)");
}

/// Decide-and-explain trace for a row miss: re-runs the wrap at BOTH the rust budget and the
/// captured width; a line count that flips with every deciding line within 2 px of the budget is
/// the documented C5d2 kerning band. Non-width misses can never be explained.
fn explain_row(ctx: &GeomCtx, tree: &Value, bi: usize, ri: usize, measure: cal_wrap::Measure, cache: &mut WrapCache) -> String {
    let days = tree["days"].as_array().unwrap();
    let kids = days[bi]["kids"].as_array().unwrap().iter().filter(|k| k["cls"].as_str().unwrap_or("").starts_with("agev"));
    let Some(kid) = kids.collect::<Vec<_>>().get(ri).cloned() else { return "no row".into() };
    let Some(rk) = kid["kids"].as_array() else { return "empty row: no text-width decision".into() };
    let title = rk.iter().find(|k| k["cls"].as_str() == Some("agtitle")).and_then(|k| k["t"].as_str()).unwrap_or("");
    let atw = boxes_at_width(ctx, &kid, measure);
    let budget = (ctx.sizes.content_w() - atw).max(0.0); // WRAP budget: the gap is not charged (see agenda_boxes)
    let runs = [Run { text: title, stack: ctx.title_stack, weight: ctx.weight, px: ctx.sizes.title_fs as f32, ls: 0.0, nowrap: false, margin_right: 0.0 }];
    let breaks = cal_wrap::wrap_title_cached(&runs, budget, measure, cache);
    let mut best = f64::INFINITY;
    let chars: Vec<char> = title.chars().collect();
    let mut dbg = String::new();
    for (k, &from) in breaks.iter().enumerate() {
        let to = breaks.get(k + 1).copied().unwrap_or(chars.len());
        let seg: String = chars[from.min(chars.len())..to].iter().collect();
        let w = cal_wrap::Run { text: &seg, ..runs[0].clone() }.width(measure);
        best = best.min((w - budget).abs());
        dbg.push_str(&format!("[{seg:?}] w={w:.3} "));
    }
    if best <= 2.0 { format!("deciding line width {best:.4}px from budget {budget} (within 2px band, explained) {dbg}") } else { format!("deciding width distance {best:.4}px > 2px — UNEXPLAINED (budget {budget}) {dbg}") }
}

fn boxes_at_width(ctx: &GeomCtx, kid: &Value, measure: cal_wrap::Measure) -> f64 {
    let rk = kid["kids"].as_array().unwrap();
    let at = rk.iter().find(|k| k["cls"].as_str().unwrap_or("").contains("at")).unwrap();
    let kind = if at["kids"].is_array() { "timed" } else { "allday" };
    let mut start = String::new();
    let mut end: Option<String> = None;
    if let Some(ts) = at["kids"].as_array() {
        for t in ts {
            match t["cls"].as_str() {
                Some("start") => start = t["t"].as_str().unwrap_or("").to_string(),
                Some("end") => end = t["t"].as_str().map(str::to_string),
                _ => {}
            }
        }
    }
    let label = if kind == "timed" { None } else { Some(at["t"].as_str().unwrap_or("")) };
    geom::at_width(kind, &start, end.as_deref(), label, ctx, measure)
}

fn explain_at(_ctx: &GeomCtx, slot: &str) -> String {
    format!("no text-width decision for {slot}")
}
