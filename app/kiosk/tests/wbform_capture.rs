#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F18 gate — the CALENDAR WRITEBACK event form (`#pop.calendareventform`) vs the committed
//! WebKit captures.
//!
//! Ground truth: `fixtures/visual/scenes/calform_1920x1080.json` (create, two writable calendars so
//! the picker paints its TRIGGER) and `caledit_1920x1080.json` (an existing event: the single fixed
//! calendar row and the edit copy), both `profile-lite` in WebKitGTK 2.52.6 from
//! `app/ui/js/calendar-event-form.js` + `dashboard/calendar-writeback.css`.
//!
//! STATUS (F18b): the join is GREEN. The F18 deltas are closed by deriving each box from the CSS
//! instead of its `min-height` floor (see `scene_build::wbform_paint`'s module docs):
//! * `#pop` is 882.671875 px = 2 border + 108 head + 18 + the body + 18, where the body is the
//!   field stack: an input's content line box is the UNFLOORED `18 x 1.55 = 27.890625` (used
//!   47.890625, not 46), a button's floors to 27 (used 47), the calendar copy block is 21+3+15 = 39
//!   (used 61, not 52), the quick row is 2+20+46 = 68 and the label line box is the inherited 1.55
//!   at 14 px (21, not `normal()`'s 17). The panel is centred on the LayoutUnit grid, so its y is
//!   `lu((vh - h)/2)`.
//! * proportional widths are the per-glyph hinted sum (`cal_wrap::quantized_width`): the mode pair
//!   108.109375 / 86.828125, Cancel 87.984375 and all ten chips land inside 0.2 px. The action
//!   row's primary Save button is the one row in [`KNOWN_OPEN`] — 1.5 px of text metrics.
//!
//! Every captured box under the popup's body is joined by owner key within 1 px per edge; text runs
//! are joined by owner key with an identical string and a first-glyph origin within 1.5 px. A miss is
//! a defect in `scene_build::wbform` unless it is named in [`KNOWN_OPEN`] with its cause, and a known
//! row that starts passing fails the gate (the capture is a witness, not a wish list).
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::wbform::{self, Spec, Values};
use dashgo_kiosk::scene_build::{build_dashboard, box_items, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured popup boxes this gate does not join yet, with the reason.
///
/// * the action row's primary Save button, both units: `.calendar-writeback-form-actions` is
///   `justify-content:space-between`, so the button is right-aligned at the body's edge and its
///   width is the label's intrinsic advance. The measured deltas (capture 125.5 wide / x 1089.5 vs
///   this port's 124 / 1091) are 1.5 px of TEXT METRICS, not layout: `btn_w` applies the same
///   per-glyph hinted sum (`cal_wrap::quantized_width`) that lands every other label of this
///   surface within 0.2 px (the mode pair 0.11/0.17, Cancel 0.02, all ten chips <= 0.5), but the T2
///   face's advances for `Save event` sum to 96 where WebKit's shape the same 18 px run at 97.5.
///   Re-deriving the button's chrome cannot close it: 28 px of border+padding is proven by Cancel.
/// `(viewport, owner suffix, reason)`: a pattern ending in `#box` matches the painted BOX only, not
/// the same element's text run; an empty viewport applies everywhere.
const KNOWN_OPEN: &[(&str, &str, &str)] = &[(
    "1920x1080",
    "button.calendar-writeback-btn.primary[1]#box",
    "Save event's shaped advance is 1.5 px wider in WebKit than the hinted per-glyph sum (text metrics)",
)];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let (vw, vh) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, table, rp).scene
}

/// The form the capture mounted: the same `Spec` the router composes from the live registry
/// (`calwrite_tap::spec_for`) — values seeded from the payload's event / day.
fn spec_of(unit: &str, z: &Zone) -> Spec {
    use dashgo_kiosk::kiosk::calwrite as cw;
    use dashgo_kiosk::scene_build::wbform;
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let st = cw::parse_status(&pay["status"]);
    let cals: Vec<cw::Cal> = cw::active(&st).into_iter().cloned().collect();
    let create = unit == "calform";
    let start = if create {
        let ms = pay["day_ms"].as_i64().unwrap();
        let t = z.local(ms);
        z.utc_from_local_pick(t.year, t.month as i64, t.day as i64, 9, 0, 0, false)
    } else {
        pay["event"]["startMs"].as_i64().unwrap()
    };
    let end = if create { start + 60 * 60_000 } else { pay["event"]["endMs"].as_i64().unwrap() };
    let values = Values {
        title: if create { String::new() } else { pay["event"]["title"].as_str().unwrap().into() },
        start_date: cw::local_date(start, z),
        start_time: cw::local_time(start, z),
        end_date: cw::local_date(end, z),
        end_time: cw::local_time(end, z),
        location: if create { String::new() } else { pay["event"]["location"].as_str().unwrap_or("").into() },
        notes: if create { String::new() } else { pay["event"]["desc"].as_str().unwrap_or("").into() },
    };
    let source = if create { cals[0].source.clone() } else { pay["event"]["calUrl"].as_str().unwrap().to_string() };
    let cal = cals.iter().find(|c| c.source == source).cloned().unwrap_or_else(|| cals[0].clone());
    let (title, when, save, note) = cw::labels(!create, cw::Scope::Single);
    let fixed = !create || cals.len() == 1;
    let help = if !create {
        "This edit stays in the original private calendar."
    } else if cals.len() == 1 {
        "This is the only calendar currently enabled for Dashboard edits."
    } else {
        "Choose a calendar explicitly enabled for Dashboard edits."
    };
    let options = if fixed { Vec::new() } else { cals.iter().map(|c| (c.name.clone(), c.provider.clone(), c.source == source)).collect() };
    wbform::Spec {
        title,
        when,
        note,
        cal_name: cal.name.clone(),
        // `calendarWritebackCalendarCopy(choice, detail)` (`calendar-event-form.js:63-71`).
        cal_meta: format!("{} \u{b7} {}", cal.provider, if create { "Choose calendar" } else { "This edit stays here" }),
        cal_help: help.into(),
        cal_unavailable: false,
        cal_fixed: fixed,
        options_open: false,
        options,
        values,
        all_day: false,
        more_open: false,
        save,
        error: None,
    }
}

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

fn built_map(sc: &Scene) -> Map {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}
fn text_map(sc: &Scene) -> TextMap {
    text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

/// is a captured item inside the form popup (the scrim carries every surface).
fn in_popup(o: &str) -> bool { o.contains("div.show#scrim[7]") }

/// The witness file for a unit: OT5-3 captured a BALANCED twin of every 1920 unit, and the kiosk
/// paints one tier (D52), so the twin is the witness wherever it exists. The 1024x600 capture was
/// already Balanced and has no twin.
fn cap_of(unit: &str, vp: &str) -> Value {
    let base = fix(&format!("scenes/{unit}_{vp}_base.json"));
    let p = if base.exists() { base } else { fix(&format!("scenes/{unit}_{vp}.json")) };
    json(&p)
}

fn gate(unit: &str, vp: &str) {
    let cap = cap_of(unit, vp);
    // The base scene's V2 root decides every owner key: `profile-lite` prefixes `html`, the
    // balanced tier does not (`dash.rs:137`). Take it from the capture, never from a guess.
    let profile = if cap["htmlClass"].as_str().unwrap_or("").contains("profile-lite") { "lite" } else { "balanced" };
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let rp = replay();
    let base = {
        let mut r = rp.borrow_mut();
        base_scene(vp, profile, &table, &mut r)
    };
    let z = Zone::load_named("America/Chicago");
    let spec = spec_of(unit, &z);
    let built = {
        let mut r = rp.borrow_mut();
        wbform::build(&spec, &table, &base, &mut r)
    };
    let sc = base.with_items(built.items.clone());
    let bmap = built_map(&sc);
    let tmap = text_map(&sc);

    let (mut total, mut matched, mut misses, mut worst) = (0usize, 0usize, Vec::<String>::new(), 0.0f64);
    let mut known_fail = vec![0usize; KNOWN_OPEN.len()];
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if !in_popup(o) {
            continue;
        }
        let k = it["k"].as_str().unwrap_or("");
        let rect: Rect = if k == "b" {
            let r = &it["r"];
            match r.as_array() {
                Some(a) if a.len() == 4 => [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap(), a[3].as_f64().unwrap()],
                _ => continue,
            }
        } else if k == "t" {
            // `scene_dump.js` text items carry per-glyph rects; the FIRST glyph is the run origin.
            let Some(g) = it["g"].as_array().and_then(|g| g.first()).and_then(Value::as_array) else { continue };
            [g[1].as_f64().unwrap(), g[2].as_f64().unwrap(), g[3].as_f64().unwrap(), g[4].as_f64().unwrap()]
        } else {
            continue;
        };
        let (ok, msg) = match k {
            "b" => match bmap.get(o) {
                Some(b) => {
                    let d = (0..4).map(|i| (b[i] - rect[i]).abs()).fold(0.0, f64::max);
                    (d <= 1.0, format!("BOX {o}: capture {rect:?} built {b:?} (max edge {d:.2})"))
                }
                None => (false, format!("BOX {o}: not painted (capture {rect:?})")),
            },
            "t" => {
                let st = it["s"].as_str().unwrap_or("");
                match tmap.get(o) {
                    Some((bs, bx, by)) => {
                        let d = ((*bx as f64) - rect[0]).abs().max(((*by as f64) - rect[1]).abs());
                        (bs == st && d <= 1.5, format!("TEXT {o}: capture {st:?}@{:?} built {bs:?}@{bx},{by}", (rect[0], rect[1])))
                    }
                    None => (false, format!("TEXT {o}: not painted (capture {st:?})")),
                }
            }
            _ => continue,
        };
        total += 1;
        let dist = match k {
            "b" => bmap.get(o).map(|b| (0..4).map(|i| (b[i] - rect[i]).abs()).fold(0.0, f64::max)),
            _ => tmap.get(o).map(|(_, bx, by)| ((*bx as f64) - rect[0]).abs().max(((*by as f64) - rect[1]).abs())),
        };
        worst = worst.max(dist.unwrap_or(f64::INFINITY).min(999.0));
        let known_at = |o: &str| {
            KNOWN_OPEN.iter().position(|(v, p, _)| {
                (v.is_empty() || *v == vp) && {
                let (pat, box_only) = (p.trim_end_matches("#box"), p.ends_with("#box"));
                o.contains(pat) && !(box_only && o.contains('~'))
                }
            })
        };
        if ok {
            assert!(known_at(o).is_none(), "{unit}/{vp}: KNOWN_OPEN row {o} now JOINS — the capture is a witness, not a wish list");
            matched += 1;
        } else if let Some(i) = known_at(o) {
            known_fail[i] += 1;
        } else {
            misses.push(msg);
        }
    }
    let stale: Vec<&&str> = KNOWN_OPEN.iter().zip(known_fail.iter()).filter(|((v, _, _), n)| **n == 0 && (v.is_empty() || *v == vp)).map(|((_, k, _), _)| k).collect();
    assert!(total > 40, "{unit}/{vp}: the capture must join a real form ({total} items)");
    assert!(misses.is_empty() && stale.is_empty(), "{unit}/{vp}: {matched}/{total} joined, worst {worst:.2}px; known rows that now pass: {stale:?}\n{}", misses.join("\n"));
}

#[test]
fn create_form_1920() { gate("calform", "1920x1080"); }

#[test]
fn edit_form_1920() { gate("caledit", "1920x1080"); }

#[test]
fn create_form_1024() { gate("calform", "1024x600"); }
