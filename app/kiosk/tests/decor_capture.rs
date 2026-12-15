#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F7-decor witness — the seasonal/observance calendar decor on the WHOLE dashboard, against the
//! committed WebKit captures.
//!
//! Ground truth: `fixtures/visual/scenes/{caldecor,caldecorobs,caldecoroff}_1920x1080.json` and
//! `caldecor_1024x600.json`, captured from 1.5.26 in WebKitGTK 2.52.6 (`tools/capture/wk_scenes.py`
//! units, pinned day 2026-11-19 => `seasonalDecorRotationOffset`'s monthId is pinned too,
//! `calendar-seasonal-decor.js:50-55`). `caldecor` = theme `thanksgiving` (a SEASON, art from
//! `calendar-decor-art-seasons.js`), `caldecorobs` = theme `juneteenth` (an OBSERVANCE,
//! `calendar-decor-art-observances.js`), `caldecoroff` = the same theme with `seasonalDecor:"off"`.
//!
//! What is joined, per OWNER KEY (the capture's key grammar is the native builder's: sorted class
//! tokens, sibling index):
//! * every captured decal `<svg>` box, measured RELATIVE TO ITS `.daycell` (the capture is at the
//!   1.5.26 scroll home, the native build is un-scrolled: a cell-relative offset is what is
//!   comparable), within 1 px per edge;
//! * the ART IDENTITY: the ordered list of path `d` attributes, whitespace-normalised, must be the
//!   kind's own set — a wrong rotation index / wrong kind paints different geometry;
//! * the paint: each decal's primary fill is the kind colour (`control-visual-style.css:35-62`).
//! The decals the capture does NOT paint are the rows scrolled out of `#calscroll`'s clip; the gate
//! asserts each one, after the shared cell delta, really is outside the captured clip — so a
//! missing decal can never hide behind "not captured".
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, svg_full, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::themepaint::{self, ThemedStyles};
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn kiosk(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as scene_decor)")
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The `styles_<WxH>.json` table resolved through a real theme, exactly like the frame path does
/// (`LiveScene::apply_theme`).
fn themed_table(theme: &str, vp: &str) -> StyleTable {
    let styles = std::fs::read_to_string(fix(&format!("styles_{vp}.json"))).expect("styles");
    let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{vp}.json"))).expect("slots");
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette");
    let mut ts = ThemedStyles::new(styles, slots, fx).expect("themed styles");
    ts.ensure(theme).unwrap_or_else(|p| panic!("{theme}: {p:?}"));
    ts.table
}

/// The captured calendar's chrome (the same measured app-shell seam the capture's fixture carries).
fn chrome(vp: &str) -> CalChrome {
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// The dashboard the capture photographed: the pinned payload, the capture's calendar settings
/// (`_setDash`'s weeksBelow 3 + the shipped weeksAbove 2 / Sunday-first) and the decor mode.
fn build(theme: &str, mode: &str, vp: &str, profile: &str, rp: &mut Replay) -> Scene {
    let table = themed_table(theme, vp);
    let payload = json(&fix("payload/dash.json"));
    let mut data = data_from_payload(&payload);
    data.settings = Settings::from_value(&json!({
        "clock24": true, "firstDayOfWeek": 0, "showIsoWeekNumbers": false,
        "weeksAbove": 2, "weeksBelow": 3, "seasonalDecor": mode
    }));
    let (w, h) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (w, h), profile, &clock, &z, &chrome(vp), &table, rp).scene
}

/// `(owner, rect, opacity, svg)` for every painted decal.
fn decals(sc: &Scene) -> Vec<(String, [f32; 4], f32, String)> {
    svg_full(sc).into_iter().filter(|(o, ..)| is_decor(o)).collect()
}

fn skey(o: &str) -> String { o.split_once('>').map(|(_, r)| r.to_string()).unwrap_or_else(|| o.to_string()) }
/// A key with every segment's CLASS TOKENS sorted: the capture serialises the decal div as
/// `div.seasonal-decor.decor-<kind>[n]` while the builder writes `div.decor-<kind>.seasonal-decor[n]`
/// (both are the same element; identity keys are unaffected).
fn nkey(o: &str) -> String {
    // OT5-3: the document root is not part of the join — the 1920x1080 witness is the BALANCED
    // capture (`html[0]>body[0]…`), the retained lite capture is `html.profile-lite[0]>body[0]…`,
    // and both describe the same elements below the body.
    let segs: Vec<&str> = o.split('>').enumerate()
        .filter(|(i, s)| !(*i == 0 && s.starts_with("html")) && !(*i == 1 && s.starts_with("body")))
        .map(|(_, s)| s)
        .collect();
    segs.into_iter().map(|seg| {
        let (name, idx) = match seg.rfind('[') { Some(i) => (&seg[..i], &seg[i..]), None => (seg, "") };
        let mut parts = name.split('.');
        let tag = parts.next().unwrap_or("");
        let mut cls: Vec<&str> = parts.filter(|c| !c.is_empty()).collect();
        cls.sort_unstable();
        if cls.is_empty() { format!("{tag}{idx}") } else { format!("{tag}.{}{idx}", cls.join(".")) }
    }).collect::<Vec<_>>().join(">")
}
/// True for a decal item's owner (both grammars: the capture sorts the classes as
/// `div.seasonal-decor.decor-<kind>[n]`, the builder as `div.decor-<kind>.seasonal-decor[n]`).
fn is_decor(o: &str) -> bool { o.contains("seasonal-decor") }
/// The owner of the `.daycell` the decal lives in (everything above the decal div).
fn cell_key(o: &str) -> Option<String> {
    let mut out = Vec::new();
    for seg in o.split('>') {
        if seg.contains("seasonal-decor") { return Some(nkey(&out.join(">"))); }
        out.push(seg);
    }
    None
}

/// The ordered `d` attributes of an SVG's paths (whitespace collapsed) — the art's identity.
fn path_ids(svg: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(i) = rest.find(" d=\"") {
        let tail = &rest[i + 4..];
        let Some(j) = tail.find('"') else { break };
        out.push(tail[..j].split_whitespace().collect::<Vec<_>>().join(" "));
        rest = &tail[j..];
    }
    out
}
/// The distinct RESOLVED fill colours of an SVG, normalised to `(r, g, b)`: the capture serialises
/// computed colours as `rgb(r, g, b)`, the builder's art carries the palette's `#rrggbb`, and the
/// set must agree (the art's `currentColor`/`var(--*)` are resolved on both sides).
fn fills(svg: &str) -> std::collections::BTreeSet<(u8, u8, u8)> {
    let mut out = std::collections::BTreeSet::new();
    // attribute form: `fill="rgb(…)` (capture) or `fill="#rrggbb"` (the builder's art)
    let mut rest = svg;
    while let Some(i) = rest.find("fill=\"") {
        let tail = &rest[i + 6..];
        let Some(j) = tail.find('"') else { break };
        if let Some(c) = parse_colour(&tail[..j]) { out.insert(c); }
        rest = &tail[j..];
    }
    // style form: the capture's WebKit-serialised inline style carries the RESOLVED colour
    // (`style="fill:rgb(…)"`) while its `fill="var(--x)"` attribute stays unresolved — that is the
    // form that witnesses the var()-driven parts of the art.
    let mut rest = svg;
    while let Some(i) = rest.find("fill:") {
        let tail = &rest[i + 5..];
        let end = tail.find(|c: char| c == ';' || c == '"').unwrap_or(tail.len());
        let v = &tail[..end];
        let cand = v.trim();
        if cand.starts_with("rgb(") || cand.starts_with('#') {
            if let Some(c) = parse_colour(cand) { out.insert(c); }
        }
        rest = &tail[end.min(tail.len())..];
        if rest.is_empty() { break }
    }
    // Drop the `<svg>` root's inherited `fill:rgb(0,0,0)` default: it is not art, and the builder's
    // markup carries no root fill.
    out.remove(&(0, 0, 0));
    out
}

fn parse_colour(v: &str) -> Option<(u8, u8, u8)> {
    let v = v.trim();
    if let Some(inner) = v.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let n: Vec<u8> = inner.split(',').filter_map(|p| p.trim().parse::<f32>().ok().map(|f| f as u8)).collect();
        return (n.len() == 3).then(|| (n[0], n[1], n[2]));
    }
    let hex = v.strip_prefix('#')?;
    if hex.len() != 6 { return None }
    let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some((p(0)?, p(2)?, p(4)?))
}

struct Joined {
    matched: usize,
    total: usize,
    skipped: usize,
    worst: f64,
    miss: Vec<String>,
}

/// Join every captured decal to the build by owner key, comparing the box RELATIVE TO ITS CELL.
fn join(cap: &Value, built: &Scene) -> Joined {
    let bsv = decals(built);
    let bmap: std::collections::HashMap<String, [f32; 4]> = bsv.iter().map(|(o, r, ..)| (nkey(o), *r)).collect();
    let bcell: std::collections::HashMap<String, [f32; 4]> =
        box_items(built).into_iter().map(|(o, r)| (nkey(&o), r)).collect();
    let ccell: std::collections::HashMap<String, [f32; 4]> = cap["items"].as_array().unwrap().iter()
        .filter(|it| it["k"].as_str() == Some("b"))
        .filter_map(|it| Some((nkey(it["owner"].as_str()?), it["r"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect::<Vec<f32>>().try_into().ok()?)))
        .collect();
    let mut j = Joined { matched: 0, total: 0, skipped: 0, worst: 0.0, miss: Vec::new() };
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("s") || !is_decor(o) { continue }
        let c: Vec<f64> = it["r"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        j.total += 1;
        let k = nkey(o);
        let Some(b) = bmap.get(&k) else { j.miss.push(format!("{k}: no built decal")); continue };
        let Some(ck) = cell_key(o) else { j.miss.push(format!("{k}: no cell key")); continue };
        let (Some(bc), Some(cc)) = (bcell.get(&ck), ccell.get(&ck)) else {
            j.miss.push(format!("{k}: cell {ck} missing (built {} captured {})", bcell.contains_key(&ck), ccell.contains_key(&ck)));
            continue;
        };
        // cell-relative offset in each picture
        let co = [c[0] - cc[0] as f64, c[1] - cc[1] as f64];
        let bo = [b[0] as f64 - bc[0] as f64, b[1] as f64 - bc[1] as f64];
        let d = [(co[0] - bo[0]).abs(), (co[1] - bo[1]).abs(), (c[2] - b[2] as f64).abs(), (c[3] - b[3] as f64).abs()]
            .into_iter().fold(0.0f64, f64::max);
        j.worst = j.worst.max(d);
        if d <= 1.0 { j.matched += 1; } else { j.miss.push(format!("{k}: webkit {c:?} vs built {b:?} (cell-rel delta {d:.3})")); }
        // art identity + colour
        let Some((_, _, _, bsvg)) = bsv.iter().find(|(bo, ..)| nkey(bo) == k) else { continue };
        let csvg = it["svg"].as_str().unwrap_or("");
        if path_ids(csvg) != path_ids(bsvg) {
            j.miss.push(format!("{k}: ART differs ({} captured paths vs {} built)", path_ids(csvg).len(), path_ids(bsvg).len()));
        }
        if fills(csvg) != fills(bsvg) {
            j.miss.push(format!("{k}: fills differ: capture {:?} vs built {:?}", fills(csvg), fills(bsvg)));
        }
    }
    // Decals the capture does NOT paint: each must live in a cell the capture did not lay out
    // either (its week row was outside `#calscroll`'s window), so "not captured" is proven, never
    // assumed.
    for (o, _r, ..) in &bsv {
        let k = nkey(o);
        let seen = cap["items"].as_array().unwrap().iter()
            .any(|it| it["k"].as_str() == Some("s") && it["owner"].as_str().map(nkey).as_deref() == Some(k.as_str()));
        if seen { continue }
        j.skipped += 1;
        let Some(ck) = cell_key(&k) else { continue };
        if ccell.contains_key(&ck) || bcell.contains_key(&ck) {
            // The capture laid the cell but painted no decal there: a real miss, not a cull.
            if ccell.contains_key(&ck) {
                j.miss.push(format!("{k}: the capture laid this cell and painted no decal"));
            }
        }
    }
    j
}

fn check(unit: &str, theme: &str, mode: &str, vp: &str, profile: &str, want: usize) {
    let rp = replay();
    let sc = build(theme, mode, vp, profile, &mut rp.borrow_mut());
    let bd = decals(&sc);
    assert_eq!(bd.len(), want, "{unit}: built {} decals, want {want}", bd.len());
    // OT5-3: the 1920x1080 witness is the BALANCED twin; 1024x600 was captured balanced already.
    let stem = if vp == "1920x1080" { format!("{unit}_{vp}_base") } else { format!("{unit}_{vp}") };
    let cap = json(&fix(&format!("scenes/{stem}.json")));
    let j = join(&cap, &sc);
    println!("{unit} {vp}: decals {}/{} joined (+{} culled), worst cell-relative delta {:.3} px",
        j.matched, j.total, j.skipped, j.worst);
    assert!(j.miss.is_empty(), "{unit} {vp}: decor join misses:\n{}", j.miss.join("\n"));
    assert!(j.total >= 5, "{unit} {vp}: only {} captured decals — vacuous", j.total);
    assert!(j.worst <= 1.0, "{unit} {vp}: worst delta {} > 1 px", j.worst);
    // Non-vacuity of the paint join: most decals carry resolved colours on BOTH sides.
    let coloured = bd.iter().filter(|(_, _, _, svg)| !fills(svg).is_empty()).count();
    assert!(coloured >= 3, "{unit} {vp}: only {coloured} decals carry resolved fills — paint join vacuous");

    // Mutation: shift ONE captured decal by 2 px and the SAME join must fail (the geometry bar is
    // not inert). The art check is proven separately: two art variants of one kind differ.
    let mut bad = cap.clone();
    for it in bad["items"].as_array_mut().unwrap() {
        let o = it["owner"].as_str().unwrap_or("").to_string();
        if it["k"].as_str() == Some("s") && is_decor(&o) {
            let mut r = it["r"].as_array().unwrap().clone();
            r[0] = json!(r[0].as_f64().unwrap() + 2.0);
            it["r"] = Value::Array(r);
            break;
        }
    }
    let m = join(&bad, &sc);
    assert!(!m.miss.is_empty(), "{unit}: a 2 px decal shift did not fail the join");
    println!("{unit} {vp}: 2 px mutation rejected ({}/{} joined)", m.matched, m.total);
    let art0 = path_ids(&bd[0].3);
    let art1 = path_ids(&bd[1].3);
    assert_ne!(art0, art1, "{unit}: the kind's 8 art variants must differ (rotation witnessed)");
}

#[test]
fn season_decor_matches_the_capture() {
    // D52/OT5-3: the kiosk is Balanced, so the 1920 gate joins the BALANCED capture.
    // FX107: `want` is the density placement count for the scene (standard ~every other
    // eligible day; the clip paints a subset — the join proves the rest lie outside it).
    check("caldecor", "thanksgiving", "standard", "1920x1080", "balanced", 14);
    check("caldecor", "thanksgiving", "standard", "1024x600", "balanced", 12);
}

#[test]
fn observance_decor_matches_the_capture() {
    check("caldecorobs", "juneteenth", "standard", "1920x1080", "balanced", 14);
}

#[test]
fn decor_off_paints_nothing() {
    let rp = replay();
    let off = build("thanksgiving", "off", "1920x1080", "balanced", &mut rp.borrow_mut());
    assert!(decals(&off).is_empty(), "off paints no decal");
    let cap = json(&fix("scenes/caldecoroff_1920x1080_base.json"));
    assert!(cap["items"].as_array().unwrap().iter().all(|it| !is_decor(it["owner"].as_str().unwrap_or(""))),
        "the off capture paints no decal either");
    // On the SAME theme a non-off mode paints the density count (14 on this scene), so the off
    // build is not vacuous.
    let on = build("thanksgiving", "standard", "1920x1080", "balanced", &mut rp.borrow_mut());
    assert_eq!(decals(&on).len(), 14);
    // The other-season art is NOT the observance art (kinds really carry their own sets).
    let obs = build("juneteenth", "standard", "1920x1080", "balanced", &mut rp.borrow_mut());
    let a = path_ids(&decals(&on)[0].3);
    let b = path_ids(&decals(&obs)[0].3);
    assert_ne!(a, b, "thanksgiving and juneteenth must not paint the same art");
}

/// The Balanced decal box (`control-visual-style.css:12-17`): 44x44 at `.46`. The Lite block
/// (`:20-33`, 34x34 @ `.30` / subtle `.26`) is gone with the tier (D52), so the 1920 build now
/// matches what the 1024 capture has always shown AND what its own base capture shows. The
/// retained LITE capture is asserted in the opposite direction below.
#[test]
fn decal_box_and_opacity_follow_the_capture() {
    let rp = replay();
    for (vp, profile, want, op) in [("1920x1080", "balanced", 44.0, 0.46f32), ("1024x600", "balanced", 44.0, 0.46)] {
        let sc = build("thanksgiving", "standard", vp, profile, &mut rp.borrow_mut());
        let stem = if vp == "1920x1080" { "caldecor_1920x1080_base" } else { "caldecor_1024x600" };
        let cap = json(&fix(&format!("scenes/{stem}.json")));
        let mut seen = 0;
        for (o, r, _op, _svg) in decals(&sc) {
            let k = nkey(&o);
            let Some(it) = cap["items"].as_array().unwrap().iter().find(|it| it["k"].as_str() == Some("s") && it["owner"].as_str().map(nkey).as_deref() == Some(k.as_str())) else { continue };
            let c: Vec<f64> = it["r"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            assert!((c[2] - want).abs() <= 1.0 && (c[3] - want).abs() <= 1.0, "{vp}: captured decal {}x{} not {want}", c[2], c[3]);
            assert!((r[2] - c[2] as f32).abs() <= 1.0, "{vp}: built decal w {} vs captured {}", r[2], c[2]);
            let cop = it["op"].as_f64().unwrap_or(1.0);
            assert!((cop as f32 - op).abs() < 0.02, "{vp}: captured decal opacity {cop} not {op}");
            assert!((it["svg"].as_str().unwrap_or("").len() > 0) && r[2] > 0.0);
            seen += 1;
        }
        assert!(seen >= 5, "{vp}: only {seen} joined decals — vacuous");
    }
    // The flip's witness, in the opposite direction: the retained LITE capture still paints the
    // 34x34 @ .30 decal block this lane no longer paints, so the change is the tier alone.
    let lite = json(&fix("scenes/caldecor_1920x1080.json"));
    let mut lite_seen = 0;
    for it in lite["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("s") || !is_decor(o) { continue }
        let r: Vec<f64> = it["r"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert!((r[2] - 34.0).abs() <= 1.0 && (r[3] - 34.0).abs() <= 1.0, "the lite witness is 34x34, got {r:?}");
        let op = it["op"].as_f64().unwrap_or(1.0) as f32;
        assert!((op - 0.30).abs() < 0.02, "the lite witness paints .30, got {op}");
        lite_seen += 1;
    }
    assert!(lite_seen >= 5, "only {lite_seen} lite decals — the pre-flip witness is vacuous");
}
