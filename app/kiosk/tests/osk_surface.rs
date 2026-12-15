#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3f — the on-screen keyboard surface, built natively vs the committed WebKit capture.
//!
//! R0 = `fixtures/visual/scenes/osk_<WxH>.json` (WebKit's display list for the full-screen
//! dashboard with the keyboard open, 475 items at 1920). R1 = the SAME capture with its keyboard
//! items removed and `scene_build::build_osk`'s items put in their place, painted by the same
//! renderer — so every difference inside the keyboard's own rects is a build difference, never a
//! dashboard one (the dashboard behind is a different chunk's surface; here it is only the
//! backdrop the keyboard composites over).
//!
//! Asserted at both viewports:
//! * every captured `#osk` / `.oskkey` / field box that paints a rect has a built item with the
//!   same owner key within 1 px on all four edges (matched/total and the worst delta printed);
//! * every captured key label run has a built run with the same owner, same first character and a
//!   first-glyph pen within 1.5 px;
//! * the mean-abs-diff over the panel and over each row's own rect stays under the recorded value;
//! * the surface is really built from the payload: a different `field.value` changes the run, and
//!   perturbing the keyboard origin or the key pitch makes the box gate fail (a gate that cannot
//!   fail is not a gate).
use std::path::PathBuf;

use serde_json::Value;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_osk, text_items};
use dashgo_kiosk::visual::metrics::Rgba;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// Recorded worst delta (px) and MAD (0..255) per viewport; a regression fails, closing a gap
/// re-pins. `mad` is the worst per-region value (panel + every `.oskrow` band).
///
/// D52 Q42 (2026-11-30, owner-approved): the actions row's space key caps at 280 px and the five
/// `.wide` keys absorb the freed width, so that ONE row band now paints a genuinely different
/// keyboard: `mad` 1.90 -> 8.29 (1920x1080) and 0.90 -> 7.77 (1024x600). Every other row band is
/// untouched (rows 0-3 MAD <= 0.79), and the box gate above keeps 1 px parity on all of them.
type Rec = (f64, f64);
const REC: [(&str, Rec); 2] = [("1920x1080", (0.01, 8.30)), ("1024x600", (0.01, 7.80))];

/// Is this owner inside the keyboard overlay (or the synthetic field above it)? Those are the
/// owners this chunk owns; everything else in the capture is the dashboard behind.
fn ours(owner: &str) -> bool {
    owner.contains(">div.show#osk[") || owner.contains("#__oskprobe[") || owner.contains(">div.oskrow[")
}

fn key_of(owner: &str) -> String { owner.rsplit_once("~t").map(|(a, _)| a.to_string()).unwrap_or_else(|| owner.to_string()) }

/// The V2 owner key's last segment (`div.oskrow[0]>button.oskkey[6]` -> `button.oskkey[6]`).
fn seg_of(owner: &str) -> &str { owner.rsplit('>').next().unwrap_or(owner) }

struct Gate {
    matched: usize,
    total: usize,
    worst: f64,
    /// owners the capture paints that the build did not (or matched beyond 1 px)
    bad: Vec<String>,
}

/// Edge-wise box gate: same owner key, all four edges within `tol`.
fn gate(cap: &[(String, [f64; 4])], built: &[(String, [f64; 4])], tol: f64) -> Gate {
    let mut matched = 0;
    let mut worst: f64 = 0.0;
    let mut bad: Vec<String> = Vec::new();
    for (owner, c) in cap {
        // both boxes carry [x, y, w, h]; compare the four EDGES, not x/w separately
        let edges = |r: &[f64; 4]| [r[0], r[1], r[0] + r[2], r[1] + r[3]];
        let ce = edges(c);
        let Some((_, g)) = built.iter().find(|(o, _)| o == owner) else {
            bad.push(format!("{}: no built box", seg_of(owner)));
            continue;
        };
        let ge = edges(g);
        let d = (0..4).map(|i| (ge[i] - ce[i]).abs()).fold(0.0f64, f64::max);
        worst = worst.max(d);
        if d <= tol { matched += 1; } else { bad.push(format!("{}: {d:.3} px off {ge:?} vs {ce:?}", seg_of(owner))); }
    }
    Gate { matched, total: cap.len(), worst, bad }
}

/// Mean |Δ| over `r` (clamped to the frame), 0..255.
fn mad_in(a: &Rgba, b: &Rgba, r: [f64; 4], vw: usize, vh: usize) -> f64 {
    let x0 = r[0].max(0.0) as usize;
    let y0 = r[1].max(0.0) as usize;
    let x1 = ((r[0] + r[2]).ceil() as usize).min(vw);
    let y1 = ((r[1] + r[3]).ceil() as usize).min(vh);
    let (mut sum, mut n) = (0f64, 0usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = a.idx(x, y);
            for c in 0..3 { sum += (a.px[i + c] as f64 - b.px[i + c] as f64).abs(); }
            n += 3;
        }
    }
    if n == 0 { 0.0 } else { sum / n as f64 }
}

/// Whole-run MAD over the union of `rects` (the keyboard's own painted area).
fn mad_union(a: &Rgba, b: &Rgba, rects: &[[f64; 4]], vw: usize, vh: usize) -> f64 {
    if rects.is_empty() { return 0.0; }
    let u = rects.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |u, r| {
        [u[0].min(r[0]), u[1].min(r[1]), u[2].max(r[0] + r[2]), u[3].max(r[1] + r[3])]
    });
    mad_in(a, b, [u[0], u[1], u[2] - u[0], u[3] - u[1]], vw, vh)
}

#[test]
fn built_osk_matches_the_captured_keyboard() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let payload = json(&fix("payload/osk.json"));
    for (file, vw, vh) in [("scenes/osk_1920x1080.json", 1920u32, 1080u32), ("scenes/osk_1024x600.json", 1024, 600)] {
        let tag = format!("{vw}x{vh}");
        let cap_dl = json(&fix(file));
        let cap = Scene::from_json(&cap_dl);
        let body = cap_dl["items"][0]["owner"].as_str().expect("body owner").to_string();

        let mut rp = Replay::new(load_faces(&fdir));
        let build = build_osk(&payload, (vw as f64, vh as f64), &body, &mut rp);
        eprintln!("{tag}: keys {} labels {} rows {} unsupported {:?}", build.keys, build.labels, build.geom.rows.len(), build.unsupported);
        // Non-vacuity: the letters layer paints 5 rows (40 letter/digit caps + 6 actions); the
        // caps that sit left of the frame (the panel's translateX(-50%)) are not painted.
        assert_eq!(build.geom.rows.len(), 5, "{tag}: text keyboard is five rows");
        assert!(build.keys >= 20 && build.labels == build.keys, "{tag}: {} caps / {} labels", build.keys, build.labels);
        assert_eq!(build.geom.hint, None, "{tag}: the letters layer carries no .oskhint");

        // R1: the capture's dashboard behind + THIS build's overlay items.
        let behind = cap.items.iter().filter(|i| !ours(i.owner.as_deref().unwrap_or(""))).cloned();
        let mut items: Vec<_> = behind.collect();
        items.extend(build.items.iter().cloned());
        let r1 = cap.with_items(items);

        // ---- the box gate ------------------------------------------------------------------
        let cap_boxes: Vec<(String, [f64; 4])> = box_items(&cap).into_iter()
            .filter(|(o, _)| ours(o))
            .map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
            .collect();
        let built_boxes: Vec<(String, [f64; 4])> = box_items(&r1).into_iter()
            .filter(|(o, _)| ours(o))
            .map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
            .collect();
        let cap_keys: Vec<(String, [f64; 4])> = cap_boxes.iter().filter(|(o, _)| seg_of(o).starts_with("button.oskkey")).cloned().collect();
        assert!(cap_keys.len() >= 20, "{tag}: only {} captured key boxes", cap_keys.len());
        // Q42 (owner D52) DELIBERATE DELTA: the `.osk-actions` row's split moved — the space key
        // caps at 280 px, the five `.wide` keys absorb the freed width — so that row is measured by
        // the declared footprint below, not by the 1 px capture parity.
        let act: Vec<&(String, [f64; 4])> = cap_boxes.iter().filter(|(o, _)| o.contains("osk-actions")).collect();
        assert!(!act.is_empty(), "{tag}: the actions row must paint");
        let mut wc: Vec<f64> = Vec::new();
        let mut wb: Vec<f64> = Vec::new();
        for (o, r) in act.iter().map(|p| (&p.0, &p.1)) {
            let k = key_of(o);
            let b = built_boxes.iter().find(|(b, _)| key_of(b) == k).unwrap_or_else(|| panic!("{tag}: no built box for {k}")).1;
            wc.push(r[2]);
            wb.push(b[2]);
        }
        let si = act.iter().position(|(o, _)| o.contains("oskkey.space")).expect("the space key paints");
        dashgo_kiosk::layout::osk_geom::q42_row_delta(&wb, &wc, si).unwrap_or_else(|e| panic!("{tag}: Q42 footprint: {e}"));
        let (last_o, last_c) = act.last().expect("non-empty");
        let kb = key_of(last_o);
        let last_b = built_boxes.iter().find(|(b, _)| key_of(b) == kb).expect("built last key").1;
        assert!(((last_b[0] + last_b[2]) - (last_c[0] + last_c[2])).abs() <= 1.0, "{tag}: the actions row's right edge moved ({:?} vs {:?})", last_b, last_c);
        let cap_boxes: Vec<(String, [f64; 4])> = cap_boxes.into_iter().filter(|(o, _)| !o.contains("osk-actions")).collect();
        let built_boxes: Vec<(String, [f64; 4])> = built_boxes.into_iter().filter(|(o, _)| !o.contains("osk-actions")).collect();
        let g = gate(&cap_boxes, &built_boxes, 1.0);
        eprintln!("{tag}: boxes matched {}/{} worst {:.4} px{}", g.matched, g.total, g.worst, if g.bad.is_empty() { String::new() } else { format!(" bad {:?}", g.bad) });
        assert!(g.matched == g.total, "{tag}: {} of {} captured boxes did not match within 1 px: {:?}", g.total - g.matched, g.total, g.bad);

        // ---- the label gate ----------------------------------------------------------------
        let cap_txt: Vec<(String, Vec<(char, f32, f32)>, [f32; 3])> = text_items(&cap).into_iter()
            // WebKit emits a text run even for a cap it clipped out of the frame; only the caps
            // whose BOX the capture paints are ours to match (the rest paint no pixels).
            .filter(|(o, _, _)| ours(o) && o.contains("button.oskkey[") && cap_keys.iter().any(|(b, _)| key_of(b) == key_of(o)))
            .collect();
        let built_txt: Vec<(String, Vec<(char, f32, f32)>, [f32; 3])> = text_items(&r1).into_iter()
            .filter(|(o, _, _)| ours(o) && o.contains("button.oskkey["))
            .collect();
        assert!(cap_txt.len() >= 20, "{tag}: only {} captured key labels", cap_txt.len());
        let mut worst_pen = 0f64;
        let mut label_bad: Vec<String> = Vec::new();
        for (o, glyphs, cs) in &cap_txt {
            if o.contains("osk-actions") {
                // Q42: an action label moved with its cap; it must still be CENTRED on the cap the
                // build painted (border 1 + padding 6, half the leftover), within the pen tolerance.
                let k = key_of(o);
                let cap = built_boxes.iter().find(|(b, _)| key_of(b) == k).map(|(_, r)| *r).expect("an action cap");
                let Some((_, bg, _)) = built_txt.iter().find(|(b, _, _)| key_of(b) == k) else { continue };
                let run_w = bg.last().map(|g| g.1 + 9.6 - bg[0].1).unwrap_or(0.0) as f64;
                let want = cap[0] + 7.0 + (cap[2] - cap[0] - 14.0 - run_w) / 2.0;
                let d = (bg[0].1 as f64 - want).abs();
                assert!(d <= 2.0, "{tag}: {} action label is not centred on its cap ({:.3} px off)", seg_of(o), d);
                continue;
            }
            let k = key_of(o);
            let Some((_, bg, fs)) = built_txt.iter().find(|(b, _, _)| key_of(b) == k) else {
                label_bad.push(format!("{}: no built run", seg_of(o)));
                continue;
            };
            assert_eq!(bg.first().map(|g| g.0), glyphs.first().map(|g| g.0), "{tag}: {} label text differs", seg_of(o));
            assert!((fs[0] - cs[0]).abs() < 0.01, "{tag}: {} font-size {} vs captured {}", seg_of(o), fs[0], cs[0]);
            let d = ((bg[0].1 - glyphs[0].1).abs() as f64).max((bg[0].2 - glyphs[0].2).abs() as f64);
            worst_pen = worst_pen.max(d);
            if d > 1.5 { label_bad.push(format!("{}: pen {d:.3} px off", seg_of(o))); }
        }
        eprintln!("{tag}: labels {} worst pen {worst_pen:.3} px", cap_txt.len());
        assert!(label_bad.is_empty(), "{tag}: key labels off their caps: {label_bad:?}");

        // ---- pixels ------------------------------------------------------------------------
        let mut p0 = Replay::new(load_faces(&fdir));
        p0.paint(&cap);
        let mut p1 = Replay::new(load_faces(&fdir));
        p1.paint(&r1);
        let (a, b) = (Rgba::from_pixmap(&p0.pm), Rgba::from_pixmap(&p1.pm));
        let panel = cap_boxes.iter().find(|(o, _)| seg_of(o).starts_with("div.show#osk")).expect("panel box").1;
        let rows: Vec<[f64; 4]> = build.geom.rows.iter().map(|r| {
            [r.rect.x as f64 / 64.0, r.rect.y as f64 / 64.0, r.rect.w as f64 / 64.0, r.rect.h as f64 / 64.0]
        }).collect();
        let mut worst_mad: f64 = mad_in(&a, &b, panel, vw as usize, vh as usize);
        eprintln!("{tag}: panel MAD {worst_mad:.3}");
        for (i, r) in rows.iter().enumerate() {
            let m = mad_union(&a, &b, &[*r], vw as usize, vh as usize);
            eprintln!("{tag}: row {i} MAD {m:.3}");
            if std::env::var("DIFF").is_ok() {
                for (o, kr) in cap_keys.iter().filter(|(o, _)| o.contains(&format!("div.oskrow[{i}]")) || o.contains(&format!("div.oskrow.osk-actions[{i}]"))) {
                    eprintln!("{tag}:   {} MAD {:.3}", seg_of(o), mad_in(&a, &b, *kr, vw as usize, vh as usize));
                }
            }
            worst_mad = worst_mad.max(m);
        }
        let keys_area = mad_union(&a, &b, &cap_keys.iter().map(|(_, r)| *r).collect::<Vec<_>>(), vw as usize, vh as usize);
        eprintln!("{tag}: keys-area MAD {keys_area:.3}");
        worst_mad = worst_mad.max(keys_area);

        let (rec_delta, rec_mad) = REC.iter().find(|(v, _)| *v == tag).expect("recorded row").1;
        assert!(g.worst <= rec_delta, "{tag}: worst box delta regressed: {:.4} > {rec_delta}", g.worst);
        assert!(worst_mad <= rec_mad, "{tag}: keyboard MAD regressed: {worst_mad:.3} > {rec_mad}");

        // ---- the gate is level-triggered (mutation proof) -----------------------------------
        // The same comparator must reject a 2 % key-pitch change and a 2 px origin shift; if it
        // accepted either, `matched == total` above would mean nothing.
        let pl = panel[0];
        let pitch: Vec<(String, [f64; 4])> = built_boxes.iter().map(|(o, r)| {
            (o.clone(), if seg_of(o).starts_with("button.oskkey") { [pl + (r[0] - pl) * 1.02, r[1], r[2] * 1.02, r[3]] } else { *r })
        }).collect();
        let origin: Vec<(String, [f64; 4])> = built_boxes.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1] + 2.0, r[2], r[3]])).collect();
        let gp = gate(&cap_keys, &pitch, 1.0);
        let go = gate(&cap_keys, &origin, 1.0);
        eprintln!("{tag}: mutation proof — pitch {}/{} origin {}/{}", gp.matched, gp.total, go.matched, go.total);
        assert_eq!(gp.matched, 0, "{tag}: a 2 % pitch change still 'matched' {} key boxes", gp.matched);
        assert_eq!(go.matched, 0, "{tag}: a 2 px origin shift still 'matched' {} key boxes", go.matched);

        // ---- the surface is built from the LIVE payload ------------------------------------
        // Same capture, different field text: the run must follow the payload, not the scene.
        let mut live = payload.clone();
        live["field"]["value"] = Value::from("ABCDEF");
        let mut rp2 = Replay::new(load_faces(&fdir));
        let b2 = build_osk(&live, (vw as f64, vh as f64), &body, &mut rp2);
        let r2 = cap.with_items({
            let mut it: Vec<_> = cap.items.iter().filter(|i| !ours(i.owner.as_deref().unwrap_or(""))).cloned().collect();
            it.extend(b2.items.iter().cloned());
            it
        });
        let field: Vec<(String, Vec<(char, f32, f32)>, [f32; 3])> = text_items(&r2).into_iter()
            .filter(|(o, _, _)| o.contains("__oskprobe") && o.contains("input.oskfield"))
            .collect();
        assert_eq!(field.len(), 1, "{tag}: the field line paints exactly one run");
        let text: String = text_items(&r2).into_iter().find(|(o, _, _)| o.contains("input.oskfield")).map(|(_, g, _)| g.first().map(|g| g.0).unwrap_or('?'))
            .map(|c| c.to_string()).unwrap_or_default();
        assert_eq!(text, "A", "{tag}: the field run did not follow the payload (first glyph {text:?})");
    }
}
