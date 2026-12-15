// C7c sidebar BOX gate: layout::sidebar_geom boxes for #sidebar/#clock/#agenda/#agendalist/
// #weather/#wxnow(+children)/#wx14 rows against the WebKitGTK 2.52.6 captures
// (tools/capture/wk_sidebar_geom.py; four viewports x profile(balanced/lite) x typography
// (default/readable-without-Atkinson)). Content comes from the REAL content models:
// weather_now::render_weather (C7b) + agenda::render_agenda/agenda_boxes (C6/C6b2) on the
// pinned synthetic scene — never from the capture (the fixture is geometry-only).
//
// Contract (task-mandated, three tiers, no other loosening):
//  (a) structural classes (sidebar, agenda, clock, agendalist rect/ch, weather rect/ch) must
//      be 100% exact; a structural miss is unexplained unless a KNOWN_OPEN entry names it;
//  (b) text-driven classes (wxnow*/wxday*/wx14 + the content-driven sh fields) pass a miss
//      only when it is <= 2 px AND carries a printed cause (synthetic-bold advance skew on
//      the readable fallback, or the quantized-width kerning band on the mono/default lane);
//  (c) everything else lives in the KNOWN_OPEN table below, by name, with a one-line cause.
//      The gate FAILS on any miss not exactly covered (class+key+phase, |d| <= the entry's
//      recorded max) and on any KNOWN_OPEN entry that starts passing, so the list can't rot.
// Fixture-shape handling: boxes dumped WITHOUT the sidebar-relative `r` sub-object carry the
// page-absolute x (the scene renders the sidebar column right-side, x = viewport - sidebar
// width); we normalize those by the captured sidebar absolute x. `#wx14` rows are
// content-visibility virtualized: rows carry a truthy string `cull:"1"` — only rows that are
// laid AND not culled are compared, and `laid:false` rows are never compared.
use std::cell::RefCell;
use std::collections::HashMap;

use dashgo_kiosk::layout::calendar::agenda::{self};
use dashgo_kiosk::layout::calendar::agenda_geom::{self as geom, AgendaFaces, GeomCtx};
use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;
use dashgo_kiosk::layout::calendar::cal_wrap::MONO_VAR_STACK;
use dashgo_kiosk::layout::calendar::cal_wrap_cache::WrapCache;
use dashgo_kiosk::layout::sidebar_geom::{self as sg, Classes, SbFaces};
use dashgo_kiosk::render::fontpresets::FontSettings;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};

mod agenda_scene;

const VIEWPORTS: [&str; 4] = ["1920x1080", "1024x600", "1000x540", "800x480"];

fn load(name: &str) -> Value {
    let p = format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).expect("fixture")).expect("json")
}

fn dayz() -> Vec<String> {
    ["2026-11-19", "2026-11-20", "2026-11-21", "2026-11-22", "2026-11-23", "2026-11-24", "2026-11-25", "2026-11-26",
     "2026-11-27", "2026-11-28", "2026-11-29", "2026-11-30", "2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// The synthetic WX/AQI payload the harness injects (wk_sidebar_geom.py `_WX`/`_AQI`).
fn wx_payload(limit: f64) -> Value {
    json!({
      "id": "c7c", "pres": {"now": true, "strip": true}, "limit": limit, "pinnedNowKey": "2026-11-19",
      "aqi": {"current": {"us_aqi": 55}},
      "wx": {
        "_weatherLocalDay": "2026-11-19",
        "current": {"temperature_2m": 66.6, "apparent_temperature": 61.3, "wind_speed_10m": 12.4, "relative_humidity_2m": 58, "weather_code": 2},
        "daily": {"time": dayz(),
          "weather_code": [3,2,61,45,96,0,63,80,99,51,71,3,1,65,48,95],
          "temperature_2m_max": [68,71,64,59,62,70,66,63,61,58,67,72,69,65,60,66],
          "temperature_2m_min": [45,48,44,41,43,47,46,42,40,39,44,49,46,43,40,45],
          "uv_index_max": [6.4,5.2,7.1,3.3,8.8,1.2,4.4,9.9,0.4,2.2,5.5,6.6,10.5,7.7,3.1,4.9]}
      }
    })
}

/// Per-phase `#wx14` day limit at render time (the C7a dock day-limit re-render): the boot
/// render is unlimited; a later non-lite render while `fit-dock-weather` is applied renders 3;
/// lite renders unlimited.
fn phase_limit(pi: usize, prev_dock_weather: bool, lite: bool) -> f64 {
    if pi > 0 && prev_dock_weather && !lite { 3.0 } else { 0.0 }
}

fn parse_classes(s: &str) -> Classes {
    Classes { dock_weather: s.contains("fit-dock-weather"), dock_sidebar: s.contains("fit-dock-sidebar"), stack: s.contains("fit-stack") }
}

/// A JSON value treated as WebKit-truthy (the harness dumps `cull:"1"` as a STRING).
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_none_or(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty() && s != "0",
        Some(_) => true,
    }
}

/// Tier-(b) classes: text/wrap-driven boxes. Structural everything else (a). wx14 is
/// text-driven because its y/ch follow #wxnow's content height; agendalist/weather are split
/// by field (rect/ch pure flex-LU vs sh = content sum).
fn text_driven(cls: &str, key: &str) -> bool {
    cls == "wxnow" || cls.starts_with("wxnow-") || cls.starts_with("wxday")
        || cls == "wx14"
        || matches!((cls, key), ("agendalist", "sh") | ("weather", "sh"))
}

/// Tier (c): the COMPLETE named anomaly ledger. Each entry: phases (viewport, phase), the
/// classes/fields it covers, the largest deviation observed, and a one-line cause. The gate
/// fails on any miss not exactly covered here and on any entry that no longer misses.
struct Known {
    name: &'static str,
    phases: &'static [(&'static str, &'static str)],
    covers: fn(cls: &str, key: &str) -> bool,
    max_abs: f64,
    cause: &'static str,
}

const KNOWN_OPEN: [Known; 0] = [];

/// D52 (2026-11-30, owner-approved look change) — the deliberate deltas against the captures,
/// `fixtures/layout/d52_sidebar_deltas.json`: key `cls/key/viewport/phase` -> (1.5.26 value, new
/// value); one component = a scalar (scrollHeight). They are the agenda list's per-tier spacing and
/// one-line labels (Q16/Q17 -> `agendalist/sh`) and the `.wxday .desc` whole-word wrap (Q34:
/// a too-wide word keeps one line, ellipsized, so the rows below it move up). The gate fails when
/// an UNLISTED box differs AND when a LISTED box still equals its 1.5.26 value, and every entry
/// must be used exactly once. Mutation: restoring the break-word `.desc` model (or the static
/// 1.5.26 agenda sizes) makes every listed entry equal its old value and fails this gate.
#[derive(Default)]
struct D52 {
    boxes: HashMap<String, (Vec<f64>, Vec<f64>)>,
    used: std::cell::RefCell<Vec<String>>,
}

impl D52 {
    fn load() -> D52 {
        let p = format!("{}/fixtures/layout/d52_sidebar_deltas.json", env!("CARGO_MANIFEST_DIR"));
        let d: Value = serde_json::from_slice(&std::fs::read(p).expect("D52 sidebar delta table")).expect("json");
        let n = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<f64>>();
        D52 { boxes: d["boxes"].as_array().unwrap().iter().map(|e| (e["k"].as_str().unwrap().to_string(), (n(&e["old"]), n(&e["new"])))).collect(), ..Default::default() }
    }
    /// True = a listed delta whose native value is exactly the pinned new value.
    fn listed(&self, cls: &str, key: &str, tag: &str, got: &[f64], want: &[f64]) -> bool {
        let k = format!("{cls}/{key}/{tag}");
        let Some((old, new)) = self.boxes.get(&k) else { return false };
        self.used.borrow_mut().push(k.clone());
        assert_eq!(want, old.as_slice(), "{k}: the capture no longer holds the pinned 1.5.26 value");
        assert_ne!(got, old.as_slice(), "listed D52 delta {k} still equals its 1.5.26 value — the fix is gone or the table is stale");
        assert_eq!(got, new.as_slice(), "listed D52 delta {k} drifted from its pinned new value");
        true
    }
}

#[derive(Debug)]
struct Miss {
    cls: String,
    key: String,
    vp: String,
    phase: String,
    maxd: f64,
    line: String,
}

#[derive(Default)]
struct Agree {
    hit: HashMap<String, u32>,
    delta: HashMap<String, u32>,
    tot: HashMap<String, u32>,
    misses: Vec<Miss>,
    d52: D52,
}
impl Agree {
    fn tally(&mut self, cls: &str) {
        *self.tot.entry(cls.to_string()).or_default() += 1;
    }
    fn miss(&mut self, cls: &str, key: &str, tag: &str, maxd: f64, line: String) {
        let (vp, phase) = tag.split_once('/').unwrap_or((tag, tag));
        self.misses.push(Miss { cls: cls.to_string(), key: key.to_string(), vp: vp.to_string(), phase: phase.to_string(), maxd, line });
    }
    fn rect(&mut self, cls: &str, key: &str, tag: &str, got: &sg::Rect, want: &Value) {
        self.tally(cls);
        if want.get("x").is_none() {
            panic!("no-x in [{cls}/{key}/{tag}] {want}");
        }
        let d = |a: f64, k: &str| (a - want[k].as_f64().unwrap()).abs();
        let maxd = d(got.x, "x").max(d(got.y, "y")).max(d(got.w, "w")).max(d(got.h, "h"));
        if maxd < 0.0009 {
            *self.hit.entry(cls.to_string()).or_default() += 1;
        } else {
            let w = ["x", "y", "w", "h"].map(|k| want[k].as_f64().unwrap());
            if self.d52.listed(cls, key, tag, &[got.x, got.y, got.w, got.h], &w) {
                *self.delta.entry(cls.to_string()).or_default() += 1;
                return;
            }
            self.miss(cls, key, tag, maxd, format!("[{cls}/{key}/{tag}] want x{} y{} w{} h{} got x{} y{} w{} h{} | maxd {maxd:.3}", want["x"], want["y"], want["w"], want["h"], got.x, got.y, got.w, got.h));
        }
    }
    fn num(&mut self, cls: &str, key: &str, tag: &str, got: f64, want: f64) {
        self.tally(cls);
        if (got - want).abs() < 0.0009 {
            *self.hit.entry(cls.to_string()).or_default() += 1;
        } else if self.d52.listed(cls, key, tag, &[got], &[want]) {
            *self.delta.entry(cls.to_string()).or_default() += 1;
        } else {
            self.miss(cls, key, tag, (got - want).abs(), format!("[{cls}/{key}/{tag}] want {want} got {got} | maxd {:.3}", (got - want).abs()));
        }
    }
    /// `local`: the box is dumped WITHOUT the sidebar-relative `r` sub-object, so its flat x is
    /// page-absolute (the scene renders the sidebar at the right edge, absolute x = col_x).
    fn box2(&mut self, cls: &str, b: &sg::Box2, w: &Value, tag: &str, col_x: f64, local: bool) {
        let w: Value = if w.is_null() { serde_json::json!({"r": {"x": 0.0, "y": 0.0, "w": 0.0, "h": 0.0}, "ch": 0.0, "sh": 0.0}) } else { w.clone() };
        let mut rr: Value = if w.get("r").is_some_and(Value::is_object) { w["r"].clone() } else { w.clone() };
        if local && (rr["w"].as_f64().unwrap_or(0.0) > 0.0 || rr["h"].as_f64().unwrap_or(0.0) > 0.0) {
            // normalize the captured absolute x into the sidebar-column space the model uses
            let wx = rr["x"].as_f64().unwrap();
            assert!((wx - col_x).abs() < 0.0009, "{cls}/{tag}: dumped x {wx} is not the captured sidebar column x {col_x}");
            rr["x"] = json!(wx - col_x);
        }
        self.rect(cls, "rect", tag, &b.r, &rr);
        if w.get("ch").is_none() {
            panic!("no-ch [{cls}/{tag}] {w}");
        }
        self.num(cls, "ch", tag, b.ch, w["ch"].as_f64().unwrap());
        self.num(cls, "sh", tag, b.sh, w["sh"].as_f64().unwrap());
    }
}

#[test]
fn sidebar_boxes_match_webkit() {
    let z = Zone::load_named("America/Chicago");
    let rp = RefCell::new(Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS"))));
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64 };
    let mut agree = Agree { d52: D52::load(), ..Default::default() };

    for wh in VIEWPORTS {
        let fx = load(&format!("webkit_sidebar_geom_{wh}.json"));
        let (w, h) = (fx["viewport"]["w"].as_f64().unwrap(), fx["viewport"]["h"].as_f64().unwrap());
        let sz = sg::sb_sizes(w, h, 380.0);

        // Agenda list scrollHeight (C6b2 model), identical across the sidebar phases.
        let events = agenda_scene::scene(&z, false);
        let tree = agenda::render_agenda(&z, true, agenda_scene::today_ms(&z), &json!(3), &events);
        let mono18 = {
            let m = rp.borrow_mut().measure("X", MONO_VAR_STACK, 600, 18.0, 0.0);
            FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
        };
        let faces_ag = AgendaFaces { mono18 };
        let ctx = GeomCtx { sizes: geom::AgendaSizes::new(&sz.fit, w, h, 380.0, 0.0), title_stack: geom::default_title_stack(), weight: 700, faces: &faces_ag };
        let mut cache = WrapCache::default();
        let abox = geom::agenda_boxes(&tree, &ctx, &mut measure, &mut cache);
        let list_sh = abox.iter().filter(|b| b.slot == "agday").map(|b| b.y + b.h).fold(0.0f64, f64::max) + ctx.sizes.list_pad_b;

        let mut prev_dw = false;
        for (pi, ph) in fx["phases"].as_array().unwrap().iter().enumerate() {
            let phase = ph["phase"].as_str().unwrap();
            let lite = phase.contains("lite");
            let typ = if phase.contains("readable") { "readable" } else { "default" };
            let applied = parse_classes(ph["appClass"].as_str().unwrap());
            let stacks = FontSettings {
                font_preset: "default".into(),
                clock_text_font: Some(typ.into()),
                weather_text_font: Some(typ.into()),
                ..Default::default()
            }
            .area_stacks();
            let face = |stack: &str, weight: u32, px: f64| -> FaceAt {
                let m = rp.borrow_mut().measure("X", stack, weight, px as f32, 0.0);
                FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
            };
            let faces = SbFaces { face: &face, stack_sans: stacks.weather, stack_display: stacks.weather_display, stack_mono: MONO_VAR_STACK, stack_clock: stacks.clock };
            let now_strip = dashgo_kiosk::layout::weather_now::render_weather(&wx_payload(phase_limit(pi, prev_dw, lite)), "2026-11-19");
            let got = sg::sidebar_layout(&sz, w, h, &now_strip["now"], &now_strip["strip"], &faces, &mut measure, list_sh, applied);
            prev_dw = applied.dock_weather;
            let tag = format!("{wh}/{phase}");
            let col_x = ph["sidebar"]["x"].as_f64().unwrap(); // 0 when the column is hidden (stack)

            // Column boxes. `local` = the dump carries only page-absolute x.
            agree.box2("sidebar", &got.sidebar, &ph["sidebar"], &tag, col_x, false);
            agree.box2("clock", &got.clock, &ph["clock"], &tag, col_x, false);
            agree.box2("agenda", &got.agenda, &ph["agenda"], &tag, col_x, false);
            agree.box2("agendalist", &got.agendalist, &ph["agendalist"], &tag, col_x, true);
            agree.box2("weather", &got.weather, &ph["weather"], &tag, col_x, false);
            // wxnow/wx14: the model already emits page-absolute x (vw - sw), same space as the
            // dump's flat x, so no normalization (local=false).
            agree.box2("wxnow", &got.wxnow, &ph["wxnow"], &tag, col_x, false);
            agree.box2("wx14", &got.wx14, &ph["wx14"], &tag, col_x, false);

            // wxnow children (only meaningful when wxnow is visible; dumped relative to #wxnow).
            if ph["wxnow"]["ch"].as_f64().unwrap() > 0.0 {
                let kids: HashMap<String, &Value> = ph["wxnowKids"].as_object().unwrap().iter().filter(|(k, _)| *k != "pillsKids").map(|(k, v)| (k.clone(), v)).collect();
                for (k, r) in &got.wxnow_kids {
                    if let Some(want) = kids.get(k) {
                        let cls = format!("wxnow-{k}");
                        agree.rect(&cls, "rect", &tag, r, want);
                    }
                }
                let pills_cap = ph["wxnowKids"]["pillsKids"].as_array().unwrap();
                for (i, r) in got.wxnow_kids.iter().filter(|(k, _)| k.starts_with("pill") && *k != "pills").enumerate() {
                    if i < pills_cap.len() {
                        agree.rect("wxnow-pill", &format!("pill{i}"), &tag, &r.1, &pills_cap[i]);
                    }
                }
            }

            // wx14 rows (only when wx14 is visible; content-visibility virtualized rows are
            // dumped with truthy `laid`/`cull` flags — compare laid, non-culled rows only).
            if ph["wx14"]["sh"].as_f64().unwrap() > 0.0 && ph.get("wx14Rows").is_some() {
                let rows_cap = ph["wx14Rows"].as_array().unwrap();
                assert!(got.rows.len() >= rows_cap.len(), "{tag}: wx14 row count got {} cap {}", got.rows.len(), rows_cap.len());
                for rc in rows_cap {
                    if !truthy(rc.get("laid")) || truthy(rc.get("cull")) {
                        continue;
                    }
                    let ri = rc["i"].as_u64().unwrap() as usize;
                    let row = &got.rows[ri];
                    let key = format!("rect[{ri}]"); // the row index is part of the identity
                    agree.rect("wxday", &key, &tag, &row.rect, &rc["rect"]);
                    for (k, r) in &row.kids {
                        let want = &rc["kids"][k];
                        if !want.is_null() {
                            agree.rect(&format!("wxday-{k}"), &key, &tag, r, want);
                        }
                    }
                }
            }
        }
    }

    // Classify every miss: KNOWN_OPEN ledger (c), then the <= 2 px band (b), else unexplained.
    let mut ledger_used = [false; KNOWN_OPEN.len()];
    let mut known_out = String::new();
    let mut band = Vec::new();
    let mut unexplained = Vec::new();
    for m in &agree.misses {
        // most-specific-first: the smallest max_abs entry that covers class+phase and bounds d
        let mut best: Option<usize> = None;
        for (ei, e) in KNOWN_OPEN.iter().enumerate() {
            if e.phases.iter().any(|(v, p)| *v == m.vp && *p == m.phase)
                && (e.covers)(&m.cls, &m.key)
                && m.maxd <= e.max_abs + 1e-9
                && best.is_none_or(|b| e.max_abs < KNOWN_OPEN[b].max_abs)
            {
                best = Some(ei);
            }
        }
        if let Some(ei) = best {
            ledger_used[ei] = true;
            known_out.push_str(&format!("known-open[{}] {}\n", KNOWN_OPEN[ei].name, m.line));
            continue;
        }
        if text_driven(&m.cls, &m.key) && m.maxd <= 2.0 + 1e-6 {
            let cause = if m.phase.contains("readable") { "synthetic-bold advance skew (DejaVu fallback metrics)" } else { "quantized-width kerning band (mono/LayoutUnit advance rounding)" };
            band.push(format!("band-miss {} {cause}", m.line));
        } else {
            unexplained.push(m.line.clone());
        }
    }
    // Per-class exact table + counts.
    let mut out = String::new();
    let mut cls_keys: Vec<&String> = agree.tot.keys().collect();
    cls_keys.sort();
    let mut tot_all = 0u32;
    let mut hit_all = 0u32;
    for c in cls_keys {
        let (hit, tot) = (*agree.hit.get(c).unwrap_or(&0), agree.tot[c]);
        let delta = *agree.delta.get(c).unwrap_or(&0);
        tot_all += tot;
        hit_all += hit;
        if delta == 0 {
            out.push_str(&format!("{c}: {hit}/{tot} exact\n"));
        } else {
            out.push_str(&format!("{c}: {hit}/{tot} exact, {delta} listed D52 deltas\n"));
        }
    }
    // Anti-rot: every KNOWN_OPEN entry must still be missing (nothing may silently start passing).
    for (ei, e) in KNOWN_OPEN.iter().enumerate() {
        assert!(ledger_used[ei], "KNOWN_OPEN entry {} started PASSING — remove it or the gate hides regressions elsewhere:\n  {}", e.name, e.cause);
    }
    out.push_str(&format!("\nTOTAL: {hit_all}/{tot_all} exact; band(<=2px, cause printed) {}; known-open {}; unexplained {}\n", band.len(), known_out.lines().count(), unexplained.len()));
    for b in &band {
        out.push_str(&format!("{b}\n"));
    }
    out.push_str(&known_out);
    for e in &KNOWN_OPEN {
        out.push_str(&format!("  {} = {}\n", e.name, e.cause));
    }
    // Anti-rot for the D52 table: every entry must be reached exactly once.
    let used = agree.d52.used.borrow();
    let mut uniq = used.clone();
    uniq.sort_unstable();
    uniq.dedup();
    out.push_str(&format!("D52 listed deltas: {} of {} entries used\n", uniq.len(), agree.d52.boxes.len()));
    println!("{out}");
    assert!(unexplained.is_empty(), "unexplained/structural misses:\n{}\n\nreport:\n{out}", unexplained.join("\n"));
    assert_eq!(uniq.len(), agree.d52.boxes.len(), "D52 delta table lists {} entries but only {} were compared", agree.d52.boxes.len(), uniq.len());
    assert_eq!(used.len(), uniq.len(), "a D52 delta key was compared twice");
    let _ = &out;
}

/// Regression gate (owner report, dev device): "when an alert is active and the tab is present at
/// the top right, it forces the feels like text to overlap." The metrics line is
/// `span.sub.wx-current-metrics{display:flex;flex-wrap:wrap;column-gap:.32em}`
/// (`sidebar-weather-messages.css:54`) — when `Feels …°` and `· N mph` FIT on one row, the wind
/// run is the SECOND flex item and starts one column-gap past the feels token. The model used to
/// place the sep/wind boxes at the meta column's LEFT edge for BOTH rows, so a one-row metrics
/// line painted `· 6 mph` straight through `Feels 40°` (the two runs overprinted on the device).
/// The captured WebKit fixture only ever had the WRAPPED case (wind `12 mph` → 128.3 px > the
/// 125.84 px meta column), so no existing capture could catch the row-0 branch.
#[test]
fn wxnow_one_row_metrics_place_wind_after_feels() {
    let Ok(fonts) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let rp = RefCell::new(Replay::new(load_faces(&fonts)));
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 {
        rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64
    };
    let stacks = FontSettings::default().area_stacks();
    let face = |stack: &str, weight: u32, px: f64| -> FaceAt {
        let m = rp.borrow_mut().measure("X", stack, weight, px as f32, 0.0);
        FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
    };
    let faces = SbFaces { face: &face, stack_sans: stacks.weather, stack_display: stacks.weather_display, stack_mono: MONO_VAR_STACK, stack_clock: stacks.clock };
    let sz = sg::sb_sizes(1920.0, 1080.0, 380.0);

    // The live case that woke this up: a SHORT wind, so the metrics fit on one row.
    let mut p = wx_payload(0.0);
    p["wx"]["current"]["apparent_temperature"] = json!(40.4);
    p["wx"]["current"]["wind_speed_10m"] = json!(6.2);
    let tree = dashgo_kiosk::layout::weather_now::render_weather(&p, "2026-11-19");
    let w = dashgo_kiosk::layout::sidebar_wx::wxnow_box(&sz, &tree["now"], &faces, &mut measure);
    let kid = |n: &str| w.kids.iter().find(|(k, _)| k == n).map(|(_, r)| *r).expect(n);

    let (feels, wind, sep, metrics) = (kid("feels"), kid("wind"), kid("sep"), kid("metrics"));
    assert_eq!(feels.y, wind.y, "the short wind must share the feels row, or this gate is vacuous");
    let gap = 0.32 * sz.wt.sub_fs; // `.wx-current-metrics` column-gap
    assert!(
        (sep.x - (feels.x + feels.w + gap)).abs() < 0.0009,
        "sep must start one column-gap past the feels token: sep.x {} vs feels.x {} + w {} + gap {}",
        sep.x, feels.x, feels.w, gap
    );
    assert!((wind.x - sep.x).abs() < 0.0009, "the wind run shares the sep's x: wind.x {} sep.x {}", wind.x, sep.x);
    assert!(
        wind.x + wind.w <= metrics.x + metrics.w + 0.0009,
        "the wind run must stay inside the metrics box: end {} vs {}",
        wind.x + wind.w, metrics.x + metrics.w
    );
    assert!(sep.x >= feels.x + feels.w, "the two runs may never share pixels");
}

/// Non-vacuity: the flex split is a real decision, and a corrupted sizes bundle must miss.
#[test]
fn sidebar_gate_breaks_one_rule() {
    // 1080 splits exactly; 537 (a 480-class height with a 3px gap) is the fractional case.
    assert_eq!(sg::flex_split(1080.0), (594.0, 486.0));
    assert_eq!(sg::flex_split(537.0).0, 295.34375);
    let mut bad = sg::sb_sizes(1920.0, 1080.0, 380.0);
    bad.sw += 1.0; // one px wider sidebar must change the weather width track
    let good = sg::sb_sizes(1920.0, 1080.0, 380.0);
    let f = |_: &str, _: u32, _px: f64| FaceAt { adv: 6.0, ascent: 6.0, descent: 6.0, line_gap: 0.0 };
    let stacks = FontSettings::default().area_stacks();
    let faces = SbFaces { face: &f, stack_sans: stacks.weather, stack_display: stacks.weather_display, stack_mono: MONO_VAR_STACK, stack_clock: stacks.clock };
    let strip = json!({"kids": []});
    let now = json!({"kids": []});
    let mut m = |_: &str, _: &str, _: u32, _: f32, _: f32| 10.0f64;
    let a = sg::sidebar_layout(&good, 1920.0, 1080.0, &now, &strip, &faces, &mut m, 0.0, Classes::NONE);
    let b = sg::sidebar_layout(&bad, 1920.0, 1080.0, &now, &strip, &faces, &mut m, 0.0, Classes::NONE);
    assert_ne!(a.wx14.r.w, b.wx14.r.w, "sw must feed the row grid");
    assert_ne!(a.dock.cal_width, b.dock.cal_width, "sw must feed the dock calendar width");
    // The gate rules themselves must discriminate: a structural miss never bands, and a
    // text-driven miss of 3 px is unexplained, not band-allowed.
    assert!(!text_driven("clock", "rect") && !text_driven("agendalist", "rect"));
    assert!(text_driven("agendalist", "sh") && text_driven("wxday-desc", "rect") && text_driven("wx14", "sh"));
}
