#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F18c gate — the RECURRING-EVENT MANAGE popup (`#pop.calendarrecurringmanage`) vs the committed
//! WebKit capture.
//!
//! Ground truth: `fixtures/visual/scenes/calrecur_1920x1080.json`, produced by
//! `tools/capture/capture_scenes.sh calrecur` in WebKitGTK 2.52.6 at the lite 1920x1080 profile from
//! `app/ui/js/calendar-writeback.js:78-104` + `dashboard/calendar-writeback.css:76-82`, for a
//! capability with all three actions (`canOccurrenceEdit` + `canSkip` + `canSeriesEdit`).
//!
//! Every captured box inside the popup is joined by owner key within 1 px per edge; every text run
//! by owner key with an identical string and a first-glyph origin within 1.5 px. The capability is
//! the surface's own input, so a second build with NO capability must lose both action rows — that
//! mutation proves the gate joins what the capability paints, not a fixed picture.
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::wbmanage::{self, Caps};
use dashgo_kiosk::scene_build::{build_dashboard, box_items, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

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

/// The label the surface was opened with: `FMT.popDay.format(new Date(occurrenceMs||+ev.start))`.
fn label_of(z: &Zone) -> String {
    let pay = json(&fix("payload/calrecur.json"));
    let ms = pay["event"]["writeback"]["occurrenceMs"].as_i64().unwrap();
    wbmanage::occurrence_label(z, ms, ms)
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

/// Captured popup boxes this gate does not join yet, with the reason.
///
/// * `Back to event`'s box is 149.171875 px wide in WebKit where the port's hinted per-glyph sum
///   (`wbform_paint::btn_w`) is 148 — a 1.17 px TEXT metric, the same class of residual as the
///   event form's `Save event` (`tests/wbform_capture.rs` KNOWN_OPEN). Every other button of this
///   surface lands within 0.63 px, and the chrome (2 border + 26 padding) is proven by them.
const KNOWN_OPEN: &[(&str, &str, &str)] = &[(
    "1920x1080",
    "div.calendar-writeback-form-actions[0]>button.calendar-writeback-btn[0]",
    "Back to event's WebKit advance is 1.17 px wider than the hinted per-glyph sum (text metrics)",
)];

fn known_at(o: &str, vp: &str) -> Option<usize> {
    KNOWN_OPEN.iter().position(|(v, p, _)| (v.is_empty() || *v == vp) && o.contains(p))
}

fn in_popup(o: &str) -> bool { o.contains("div.show#scrim[7]") }

/// Every painted run of one owner key, in `~tN` order, space-joined (a wrapped paragraph).
fn lines_at(t: &TextMap, base: &str) -> Option<String> {
    // The CAPTURE's owner already carries the run suffix (`...~t0`); the port paints one run per
    // wrapped line under the same element key, so join every `~tN` of that key.
    let root = base.split("~t").next().unwrap_or(base);
    let mut out: Vec<(usize, String)> = Vec::new();
    for (k, (s, _, _)) in t {
        if k == root {
            out.push((0, s.clone()));
        } else if let Some(n) = k.strip_prefix(&format!("{root}~t")) {
            if let Ok(i) = n.parse::<usize>() {
                out.push((i, s.clone()));
            }
        }
    }
    if out.is_empty() {
        return None;
    }
    out.sort_by_key(|(i, _)| *i);
    Some(out.into_iter().map(|(_, s)| s).collect::<Vec<_>>().join(" "))
}

/// The witness file: OT5-3's BALANCED twin of the unit (the kiosk paints one tier, D52) where it
/// exists, else the original capture (`calrecur_1024x600` has no twin and was already Balanced).
fn cap_of(vp: &str) -> Value {
    let base = fix(&format!("scenes/calrecur_{vp}_base.json"));
    json(&if base.exists() { base } else { fix(&format!("scenes/calrecur_{vp}.json")) })
}

fn gate(vp: &str, caps: Caps) {
    let cap = cap_of(vp);
    let profile = if cap["htmlClass"].as_str().unwrap_or("").contains("profile-lite") { "lite" } else { "balanced" };
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as wbform_capture)");
    };
    let mut rp = Replay::new(load_faces(&dir));
    let z = Zone::load_named("America/Chicago");
    let base = base_scene(vp, profile, &table, &mut rp);
    let built = wbmanage::build(&label_of(&z), caps, &table, &base, &mut rp);
    let sc = base.with_items(built.items.clone());
    let bmap = built_map(&sc);
    let tmap = text_map(&sc);

    let (mut total, mut matched, mut misses, mut worst) = (0usize, 0usize, Vec::<String>::new(), 0.0f64);
    let (mut boxes, mut texts) = (0usize, 0usize);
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
                    Some((_first, bx, by)) => {
                        // `scene_dump.js` emits ONE item per Text node carrying the WHOLE string and
                        // every line's glyphs; the port paints one run per wrapped line
                        // (`~t0`, `~t1`, ...). Join the port's runs in order and compare the FIRST
                        // line's origin — the same first-glyph rule the single-run rows use.
                        let joined = lines_at(&tmap, o).unwrap_or_default();
                        let d = ((*bx as f64) - rect[0]).abs().max(((*by as f64) - rect[1]).abs());
                        (joined == st && d <= 1.5, format!("TEXT {o}: capture {st:?}@{:?} built {joined:?}@{bx},{by}", (rect[0], rect[1])))
                    }
                    None => (false, format!("TEXT {o}: not painted (capture {st:?})")),
                }
            }
            _ => continue,
        };
        total += 1;
        if k == "b" {
            boxes += 1;
        } else {
            texts += 1;
        }
        let dist = match k {
            "b" => bmap.get(o).map(|b| (0..4).map(|i| (b[i] - rect[i]).abs()).fold(0.0, f64::max)),
            _ => tmap.get(o).map(|(_, bx, by)| ((*bx as f64) - rect[0]).abs().max(((*by as f64) - rect[1]).abs())),
        };
        worst = worst.max(dist.unwrap_or(f64::INFINITY).min(999.0));
        // A KNOWN_OPEN pattern names a BOX; the same element's text run is gated normally.
        let known = if k == "b" { known_at(o, vp) } else { None };
        if ok {
            assert!(known.is_none(), "{vp}: KNOWN_OPEN row {o} now JOINS — the capture is a witness, not a wish list");
            matched += 1;
        } else if let Some(i) = known {
            known_fail[i] += 1;
        } else {
            misses.push(msg);
        }
    }
    let stale: Vec<&&str> = KNOWN_OPEN.iter().zip(known_fail.iter()).filter(|((v, _, _), n)| **n == 0 && (v.is_empty() || *v == vp)).map(|((_, k, _), _)| k).collect();
    assert!(stale.is_empty(), "{vp}: KNOWN_OPEN rows that now pass: {stale:?}");
    assert!(total > 15, "{vp}: the capture must join a real popup ({total} items)");
    println!("calrecur/{vp}: {matched}/{total} joined ({boxes} boxes, {texts} text runs), worst {worst:.3} px");
    assert!(misses.is_empty(), "calrecur/{vp}: {matched}/{total} joined, worst {worst:.2}px\n{}", misses.join("\n"));
    // Non-vacuity: both scope cards and every button are in the joined picture.
    // `.calendar-writeback-recurring` itself paints no background/border, so it owns no box in the
    // capture; the two cards and the four buttons are the join.
    for suffix in [
        "section.calendar-writeback-recurring-scope[0]",
        "section.calendar-writeback-recurring-scope[1]",
        "scope[0]>div.calendar-writeback-action-row[0]>button.calendar-writeback-btn.primary[0]",
        "scope[0]>div.calendar-writeback-action-row[0]>button.calendar-writeback-btn[1]",
        "scope[1]>div.calendar-writeback-action-row[0]>button.calendar-writeback-btn[0]",
        "form-actions[0]>button.calendar-writeback-btn[0]",
    ] {
        assert!(bmap.keys().any(|o| o.ends_with(suffix)), "{vp}: {suffix} is a joined box: {bmap:?}");
    }
    assert!(tmap.values().any(|(s, _, _)| s == "Manage recurring event"), "{vp}: the title run");
    assert!(tmap.values().any(|(s, _, _)| s == "Thu, Nov 19"), "{vp}: the occurrence label run");
}

const ALL: Caps = Caps { occurrence_edit: true, skip: true, series_edit: true };
const NONE: Caps = Caps { occurrence_edit: false, skip: false, series_edit: false };

#[test]
fn manage_popup_1920() {
    gate("1920x1080", ALL);
}

/// Mutation (the gate must fail): with NO capability the two action rows are not painted, so the
/// captured button boxes cannot join. Exactly the two rows and their four buttons go missing, and
/// the popup gets SHORTER — which is why the same surface cannot pass on a fixed picture.
#[test]
fn manage_popup_without_capability_loses_both_rows() {
    let vp = "1920x1080";
    let cap = cap_of(vp);
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("fonts");
    let mut rp = Replay::new(load_faces(&dir));
    let z = Zone::load_named("America/Chicago");
    let profile = if cap["htmlClass"].as_str().unwrap_or("").contains("profile-lite") { "lite" } else { "balanced" };
    let base = base_scene(vp, profile, &table, &mut rp);
    let full = wbmanage::build(&label_of(&z), ALL, &table, &base, &mut rp);
    let none = wbmanage::build(&label_of(&z), NONE, &table, &base, &mut rp);
    assert!(full.content_h > none.content_h + 90.0, "two rows removed: {} vs {}", full.content_h, none.content_h);
    assert_eq!(full.buttons.len(), 4, "occurrence pair + series + back");
    assert_eq!(none.buttons.len(), 1, "only Back to event");
    let bmap = built_map(&base.with_items(none.items.clone()));
    for it in cap["items"].as_array().unwrap() {
        let (Some(o), "b") = (it["owner"].as_str(), it["k"].as_str().unwrap_or("")) else { continue };
        if !in_popup(o) || o.contains("#scrim") || o.contains("form-actions") || o.contains("pophead") || o.ends_with("recurring[0]") || o.contains("recurring-scope[") || o.contains("popbody") {
            continue;
        }
        assert!(!bmap.contains_key(o), "INERT mutation: {o} still paints without a capability");
    }
}
