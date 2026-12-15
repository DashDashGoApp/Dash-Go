#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
// T3-V2 gate — owner-key identity + geometry substitution (design doc §Q1, V2).
//
// Fixture: fixtures/identity_scene.json, the synthetic owner-key page captured in dg-webkit
// 2.52.6 by tools/capture/{capture_identity.sh,wk_identity.py,scene_dump.js,identity_page.html}
// (geometry only, synthetic strings, sanitized). Gates:
//   (a) identity table (every owner -> its captured rect) => scene bytes IDENTICAL and Replay
//       pixels IDENTICAL (frame crop_mad = 0.0, zero edge violations);
//   (b) one owner moved +3 px x => exactly that owner's items + descendants move (per-item raw
//       byte compare), everything else byte-identical; >= 1 edge violation inside the owner's
//       bbox and ZERO in the four crops surrounding it;
//   (c) an unknown table key is an ERROR (never a silent no-op), as are malformed keys/rects;
//   (d) non-vacuity: an ownerless (pre-V2) scene loads unchanged, and a break-one-rule probe
//       proves the byte compare is live.
// Fonts are needed only to PAINT the scene (DejaVu is in the kiosk font dir and in the container).
use std::path::{Path, PathBuf};

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::visual::substitute::{identity_table, item_spans, substitute, valid_key};
use dashgo_kiosk::visual::{edge_violations, Crop, EdgeParams, Rgba};
use serde_json::Value;

const ALPHA: &str = "html[0]>body[0]>div#stage[0]>div.card#alpha[0]";
const W: usize = 1920;
const H: usize = 1080;

fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn fonts() -> String {
    let d = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    for f in ["DejaVuSans.ttf", "DejaVuSansMono.ttf"] {
        assert!(Path::new(&d).join(f).exists(), "missing font {f} in {d}");
    }
    d
}
fn scene() -> String { std::fs::read_to_string(root().join("fixtures/identity_scene.json")).unwrap() }
fn items_of<'a>(text: &'a str) -> Vec<&'a str> { item_spans(text).expect("items spans").1.iter().map(|(a, b)| &text[*a..*b]).collect() }
fn parse(t: &str) -> Value { serde_json::from_str(t).unwrap() }
fn strip_runs(t: &mut Value) {
    let keys: Vec<String> = t.as_object().unwrap().keys().filter(|k| k.contains("~t")).cloned().collect();
    let o = t.as_object_mut().unwrap();
    for k in keys { o.remove(&k); }
}

fn render_pair(s0: &str, s1: &str) -> (tiny_skia::Pixmap, tiny_skia::Pixmap) {
    let mut r = Replay::new(load_faces(&fonts()));
    r.paint(&Scene::from_json(&parse(s0)));
    let a = r.pm.clone();
    r.paint(&Scene::from_json(&parse(s1)));
    (a, r.pm.clone())
}
fn frame_crop() -> Crop { Crop::new(0, 0, W as u32, H as u32) }

/// (a) identity is the identity: same bytes, same pixels, MAD 0, zero violations.
#[test]
fn identity_table_is_byte_and_pixel_identical() {
    let s = scene();
    let table = identity_table(&s).expect("identity table");
    let (out, rep) = substitute(&s, &table).expect("identity substitute");
    assert_eq!(out, s, "identity substitution must reproduce the scene bytes exactly");
    assert!(rep.moved.is_empty(), "identity must move nothing, moved={:?}", rep.moved.iter().map(|m| (&m.owner, &m.via)).collect::<Vec<_>>());
    assert_eq!(rep.unchanged, items_of(&s).len());

    let (a, b) = render_pair(&s, &out);
    assert_eq!(a.data(), b.data(), "identity renders must be pixel-identical");
    let (ra, rb) = (Rgba::new(a.data(), a.width() as usize, a.height() as usize), Rgba::new(b.data(), b.width() as usize, b.height() as usize));
    let d = dashgo_kiosk::visual::metrics::crop_mad(ra, rb, frame_crop());
    assert_eq!(d.mad, 0.0, "identity frame MAD must be exactly 0");
    let ev = edge_violations(ra, rb, frame_crop(), &EdgeParams::default());
    assert!(ev.violations.is_empty(), "identity frame must have zero edge violations: {:?}", ev.violations.iter().map(|v| (v.bbox.x, v.bbox.y, v.pixels)).collect::<Vec<_>>());
    eprintln!("(a) identity: {} items, {} table keys, MAD 0.0, 0 violations, bytes identical", rep.unchanged, rep.table_keys);
}

/// (b) +3 px on #alpha moves the card box and its two text runs (descendants inherit), and
/// nothing else — asserted per raw item bytes, then on pixels: violations inside, none outside.
#[test]
fn perturbing_one_owner_moves_only_its_subtree() {
    let s = scene();
    // a V4-style table: element rects only (no per-run `~t` keys), so runs inherit from owners
    let mut table = identity_table(&s).expect("identity table");
    strip_runs(&mut table);
    let old = table[ALPHA]["old"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<f64>>();
    table[ALPHA]["new"] = serde_json::json!([old[0] + 3.0, old[1], old[2], old[3]]);
    let (out, rep) = substitute(&s, &table).expect("substitute");

    // exact move set: the card itself + every item under it; nothing else.
    let in_subtree = |o: &str| o == ALPHA || o.starts_with(&format!("{ALPHA}>"));
    let expect: Vec<usize> = parse(&s)["items"].as_array().unwrap().iter().enumerate()
        .filter(|(_, it)| it["owner"].as_str().is_some_and(in_subtree)).map(|(i, _)| i).collect();
    let got: Vec<usize> = rep.moved.iter().map(|m| m.index).collect();
    assert_eq!(got, expect, "moved indices must be exactly #alpha's subtree");
    assert_eq!(rep.moved.len(), 3, "card box + ttl + sub runs");
    // the text runs moved by INHERITANCE (via == ancestor), the box by its own entry
    assert_eq!(rep.moved.iter().filter(|m| m.via == ALPHA).count(), 3);
    assert!(rep.moved.iter().any(|m| m.owner == ALPHA && m.via == ALPHA));

    // everything outside the subtree (and outside the items array) is byte-identical
    let (i0, i1) = (items_of(&s), items_of(&out));
    assert_eq!(i0.len(), i1.len());
    for (idx, (a, b)) in i0.iter().zip(&i1).enumerate() {
        if got.contains(&idx) {
            assert_ne!(a, b, "item {idx} must have moved");
            // exact geometry: rect origin and EVERY glyph box shift by exactly (+3, 0)
            let (va, vb) = (parse(a), parse(b));
            let num = |v: &Value, k: &str, i: usize| v[k].as_array().and_then(|x| x.get(i)).and_then(Value::as_f64);
            if let (Some(x0), Some(x1)) = (num(&va, "r", 0), num(&vb, "r", 0)) { assert_eq!(x1 - x0, 3.0, "item {idx} rect x"); }
            if let (Some(y0), Some(y1)) = (num(&va, "r", 1), num(&vb, "r", 1)) { assert_eq!(y1 - y0, 0.0, "item {idx} rect y"); }
            if let (Some(ga), Some(gb)) = (va["g"].as_array(), vb["g"].as_array()) {
                assert_eq!(ga.len(), gb.len());
                for (j, (p, q)) in ga.iter().zip(gb).enumerate() {
                    assert_eq!(q[1].as_f64().unwrap() - p[1].as_f64().unwrap(), 3.0, "item {idx} glyph {j} x");
                    assert_eq!(q[2].as_f64().unwrap() - p[2].as_f64().unwrap(), 0.0, "item {idx} glyph {j} y");
                }
            }
        } else { assert_eq!(a, b, "item {idx} must be byte-identical"); }
    }
    let (sp0, sp1) = (item_spans(&s).unwrap().0, item_spans(&out).unwrap().0);
    assert_eq!(&s[..sp0.0], &out[..sp1.0]);
    assert_eq!(&s[sp0.1 + 1..], &out[sp1.1 + 1..]);

    // pixels: >= 1 violation inside the card's captured bbox, zero in the four crops around it
    let (a, b) = render_pair(&s, &out);
    let (ra, rb) = (Rgba::new(a.data(), W, H), Rgba::new(b.data(), W, H));
    let r = &parse(&s)["items"];
    let rect = r.as_array().unwrap().iter().find(|it| it["owner"].as_str() == Some(ALPHA) && it["k"] == "b")
        .and_then(|it| it["r"].as_array().map(|x| x.iter().map(|v| v.as_f64().unwrap()).collect::<Vec<f64>>())).expect("alpha box rect");
    let (bx0, by0) = (rect[0] as i64, rect[1] as i64);
    let (bx1, by1) = ((rect[0] + rect[2]) as i64, (rect[1] + rect[3]) as i64);
    let (m, cw, ch) = (6i64, W as i64, H as i64);
    let crop = |x0: i64, y0: i64, x1: i64, y1: i64| Crop::new(x0.max(0) as u32, y0.max(0) as u32, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32);
    let inside = crop(bx0 - m, by0 - m, bx1 + m, by1 + m);
    let d_in = dashgo_kiosk::visual::metrics::crop_mad(ra, rb, inside);
    let ev_in = edge_violations(ra, rb, inside, &EdgeParams::default());
    assert!(d_in.mad > 0.0, "a +3 px move must produce MAD > 0 inside the owner bbox");
    assert!(!ev_in.violations.is_empty(), "a +3 px move must produce >= 1 edge violation inside the owner bbox");
    for (tag, c) in [("top", crop(0, 0, cw, by0 - m)), ("bottom", crop(0, by1 + m, cw, ch)),
                     ("left", crop(0, by0 - m, bx0 - m, by1 + m)), ("right", crop(bx1 + m, by0 - m, cw, by1 + m))] {
        let d = dashgo_kiosk::visual::metrics::crop_mad(ra, rb, c);
        let ev = edge_violations(ra, rb, c, &EdgeParams::default());
        assert_eq!(d.mad, 0.0, "{tag} crop MAD must be 0 (nothing there moved)");
        assert!(ev.violations.is_empty(), "{tag} crop must have no violations: {:?}", ev.violations.iter().map(|v| (v.bbox.x, v.bbox.y, v.pixels)).collect::<Vec<_>>());
    }
    eprintln!("(b) +3px #{ALPHA}: moved {} items ({} inside-crop violations, MAD {:.3}/255), 4 outside crops MAD 0 / 0 violations",
        rep.moved.len(), ev_in.violations.len(), d_in.mad);
}

/// (c) a table key no item chain reaches is an error, not a silent no-op; malformed keys/rects too.
#[test]
fn unknown_or_malformed_table_entries_are_errors() {
    let s = scene();
    let base = identity_table(&s).expect("identity table");
    for bad in [
        "html[0]>body[0]>div#stage[0]>div.does-not-exist[9]", // well-formed but matches nothing
        "html[0]>body[0]>div#stage[0]>div.card#alpha[1]",     // right shape, wrong sibling index
    ] {
        let mut t = base.clone();
        t[bad] = serde_json::json!([10.0, 10.0, 10.0, 10.0]);
        let err = substitute(&s, &t).expect_err("unknown key must error");
        assert!(err.contains(bad) || err.contains("no scene item"), "unhelpful error: {err}");
    }
    for (what, v) in [("not a key!", serde_json::json!([0, 0, 1, 1])), ("html[0]>body[0]>div#x[0]", serde_json::json!([0, 0, 1])), ("html[0]>body[0]>div#x[0]", serde_json::json!("rect"))] {
        let mut t = base.clone();
        t[what] = v;
        assert!(substitute(&s, &t).is_err(), "malformed {what} entry must error");
    }
    // the fixture's own keys all pass the shared validator (dumpfn/Rust grammar in lockstep)
    for it in parse(&s)["items"].as_array().unwrap() {
        assert!(valid_key(it["owner"].as_str().unwrap()), "fixture owner key rejected: {}", it["owner"]);
    }
    eprintln!("(c) unknown/malformed table keys: 4 error paths verified, all fixture keys valid");
}

/// (d) non-vacuity: pre-V2 scenes (no owner keys) still load and substitute trivially, and a
/// deliberately wrong table DOES change bytes (the byte compare of (a) is live, not vacuous).
#[test]
fn ownerless_scenes_load_and_breaking_identity_is_detected() {
    let s = scene();
    let mut v = parse(&s);
    for it in v["items"].as_array_mut().unwrap() { it.as_object_mut().unwrap().remove("owner"); }
    let legacy = serde_json::to_string(&v).unwrap();
    assert_eq!(Scene::from_json(&parse(&legacy)).items.len(), items_of(&s).len(), "ownerless scene must still load every item");
    let (out, rep) = substitute(&legacy, &serde_json::json!({})).expect("ownerless scene + empty table");
    assert_eq!(out, legacy, "no keys -> no movement");
    assert_eq!(rep.unchanged, items_of(&legacy).len());
    // break-one-rule: shift the identity table of a wrong owner by 1 px -> bytes MUST change
    let mut t = identity_table(&s).unwrap();
    strip_runs(&mut t);
    let k = "html[0]>body[0]>div#stage[0]>div.card[1]";
    let o = t[k]["new"].as_array().unwrap()[0].as_f64().unwrap();
    t[k]["new"][0] = serde_json::json!(o + 1.0);
    let (out, rep) = substitute(&s, &t).unwrap();
    assert_ne!(out, s, "a perturbed identity table must change the scene bytes");
    assert_eq!(rep.moved.len(), 2, "beta card box + ttl run");
    eprintln!("(d) ownerless scene loads unchanged; break-one-rule probe moved {} items", rep.moved.len());
}
