// C9 gate: the on-screen-keyboard KEY GEOMETRY port (src/layout/osk_geom.rs) against the real
// WebKitGTK 2.52.6 boxes in fixtures/layout/webkit_osk_geom_<W>x<H>_<profile>.json — 6 captures
// (1920x1080 base / 1024x600 compact / 756x480 small-dock tier, in the lite and balanced
// profiles), each with 12 modes x layers in the dashboard host and the live Control-console host
// (+2 dashboard-css-only records that are evidence, not model targets). Every fixture record is
// itself the product of two byte-identical passes (wk_osk_geom.py), so a diff here is a port bug,
// never capture jitter.
//
// Two assertion classes, counted and printed:
//   STRUCTURAL — panel box, every .oskrow, every .oskkey, the host padding the --osk-h anchor
//     feeds: LayoutUnit (1/64 px) EXACT.
//   TEXT-DRIVEN — the .oskhint line box (and the panel height / --osk-h that contain it) via the
//     T2 font seam: within 2 px, cause printed (line-height:normal Libre Franklin 800 @12px).
// KNOWN_OPEN entries must fail; a listed case that starts passing fails the gate (anti-rot).
use dashgo_kiosk::layout::osk_geom::{layout_osk, OskGeom, CTRL_PAGE_PAD_ADD, LPU, POPBODY_PAD_ADD, SPACE_MAX_W};
use dashgo_kiosk::layout::sidebar_geom::normal_box;
use dashgo_kiosk::render::fontpresets::preset_stacks;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Q38/Q43 (owner ruling D51, 2026-11-30) — DELIBERATE DELTAS against these 1.5.26 captures.
/// `(case mode, reference mode)`: 1.5.26 rendered `mode="numbers"` as the full-width pad (no
/// `.osknumrow`) and `mode="number"` as the whole TEXT keyboard; both are one centred 420 px pad
/// now. A listed case is therefore compared against the geometry of the SAME capture's `date` arm
/// — the `.osknumrow` pad, pinned to WebKit by the unlisted `date` case in this same loop — and it
/// must no longer match its own capture (a case that quietly goes back to 1.5.26 fails here).
const MODE_DELTAS: &[(&str, &str)] = &[("numbers", "date"), ("number", "date")];

fn pxl(v: i64) -> f64 {
    v as f64 / 64.0
}

/// A capture-shaped expected record for a delta case, built from the reference model's geometry.
/// The panel's x/w come from the REAL capture: `.osknumrow` narrows the rows, never `#osk`.
fn expected_from(own: &Value, g: &OskGeom) -> Value {
    let or = own["oskRect"].as_array().unwrap();
    let rows: Vec<Value> = g
        .rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "c": r.cls,
                "rect": [pxl(r.rect.x), pxl(r.rect.y), pxl(r.rect.w), pxl(r.rect.h)],
                "keys": r.keys.iter().map(|k| serde_json::json!({
                    "t": k.label, "c": k.cls,
                    "rect": [pxl(k.rect.x), pxl(k.rect.y), pxl(k.rect.w), pxl(k.rect.h)],
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let hosts: Vec<Value> = own["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            let sel = h["sel"].as_str().unwrap();
            // A host the rule's `display` gate excludes pushes NOTHING (`#ctrlpage-content` while
            // it is not shown): the capture records 0 and the model must too.
            let pad = if h["display"].as_str() == Some("none") {
                0
            } else if sel.contains("popbody") {
                POPBODY_PAD_ADD + g.osk_h_px * LPU
            } else {
                CTRL_PAGE_PAD_ADD + g.osk_h_px * LPU
            };
            serde_json::json!({"sel": sel, "display": h["display"], "padBottom": format!("{}px", pxl(pad))})
        })
        .collect();
    serde_json::json!({
        "oskRect": [or[0].clone(), pxl(g.panel.y), or[2].clone(), pxl(g.panel.h)],
        "oskNativeRect": [pxl(g.panel_app.x), pxl(g.panel_app.y), pxl(g.panel_app.w), pxl(g.panel_app.h)],
        "rows": rows,
        "hint": g.hint.map(|h| serde_json::json!({"rect": [pxl(h.x), pxl(h.y), pxl(h.w), pxl(h.h)]})),
        "oskH": format!("{}px", g.osk_h_px),
        "hosts": hosts,
    })
}

/// Fixture rects are fractional CSS px; the port speaks LayoutUnits.
fn lu(v: f64) -> i64 {
    (v * 64.0).round() as i64
}

fn px_lu(v: i64) -> f64 {
    v as f64 / 64.0
}

fn root() -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into()))
}

fn fixtures() -> Vec<Value> {
    let dir = root().join("fixtures/layout");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|_| panic!("no {}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("webkit_osk_geom_") && n.ends_with(".json"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 6, "expected 6 osk geometry captures, got {names:?}");
    names.iter().map(|n| serde_json::from_slice(&std::fs::read(dir.join(n)).unwrap()).unwrap()).collect()
}

/// (case key, cause). Every entry must still be a real failure of the exact assertion.
const KNOWN_OPEN: [(&str, &str); 0] = [];

/// LayoutUnit edges of fixture edges `from..to` of a [left, top, width, height] array.
fn want_edges(arr: &[Value], from: usize, to: usize) -> Vec<i64> {
    arr[from..to].iter().map(|v| lu(v.as_f64().unwrap())).collect()
}

fn cmp(label: &str, got: Vec<i64>, w: Vec<i64>, structural: bool, log: &mut Vec<String>) -> (usize, usize) {
    assert_eq!(got.len(), w.len(), "{label}: edge count");
    let worst = got.iter().zip(w.iter()).map(|(a, b)| (a - b).abs()).max().unwrap();
    let tol = if structural { 0 } else { 2 * LPU };
    if worst > tol {
        log.push(format!("{label}: model {:?} vs webkit {:?} (worst {:.4}px, tol {:.4}px)", got.iter().map(|v| px_lu(*v)).collect::<Vec<_>>(), w.iter().map(|v| px_lu(*v)).collect::<Vec<_>>(), worst as f64 / 64.0, tol as f64 / 64.0));
        (0, 0)
    } else if structural {
        (1, 0)
    } else {
        (0, 1)
    }
}

#[test]
fn osk_key_geometry_matches_webkitgtk() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let (sans, _) = preset_stacks("default");
    let mut exact = 0usize;
    let mut text = 0usize;
    let mut skipped = 0usize;
    let mut cases_seen = 0usize;
    let mut tiers: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut observed: Vec<(String, i64)> = Vec::new(); // (case key, --osk-h px)
    let mut open_hits: Vec<String> = Vec::new();
    let mut quirk_space_delta_max = 0f64;
    let mut heights: Vec<i64> = Vec::new();
    let mut numrow_seen = 0usize;
    let mut fullpad_seen = 0usize;
    let mut delta_cases: BTreeMap<String, usize> = BTreeMap::new();
    let mut q42_rows = 0usize;

    for fx in fixtures() {
        let vw = fx["viewport"]["w"].as_f64().unwrap();
        let vh = fx["viewport"]["h"].as_f64().unwrap();
        let profile = fx["profile"].as_str().unwrap().to_string();
        assert_eq!(fx["engine"].as_str().unwrap(), "WebKitGTK 2.52.6");
        assert_eq!(fx["sanitized"].as_bool().unwrap(), true);
        assert_eq!(fx["determinism"]["passes"].as_i64().unwrap(), 2);

        // The font seam: the three responsive lanes the keyboard uses, measured by the T2 lane.
        let mut rp = Replay::new(faces.clone());
        let mut lane = |px: f64| -> f64 {
            let m = rp.measure("Synthetic Field Text", sans, 700, px as f32, 0.0);
            normal_box(&dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt {
                adv: m.width,
                ascent: m.ascent,
                descent: m.descent,
                line_gap: m.line_gap,
            })
        };
        let font = dashgo_kiosk::layout::osk_geom::font_lanes(vw, &mut lane);
        // the .oskhint paints at weight 800 (theme-weather.css:56), the keys at the inherited 400
        let hint_line = {
            let m = rp.measure("Numbers only.", sans, 800, 12.0, 0.0);
            normal_box(&dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt {
                adv: m.width,
                ascent: m.ascent,
                descent: m.descent,
                line_gap: m.line_gap,
            })
        };
        let font = dashgo_kiosk::layout::osk_geom::OskFont { key_line: font.key_line, wide_line: font.wide_line, hint_line };
        println!("font seam {vw:.0}x{vh:.0} {profile}: key_line {} wide_line {} hint_line {} px", font.key_line, font.wide_line, font.hint_line);

        let cases = fx["cases"].as_object().unwrap();
        for (key, c) in cases {
            // dashboard_cssonly proves what the dashboard bundle ALONE yields; the port models the
            // live cascade (dashboard bundle + lazily loaded Control bundle), so it is evidence.
            if key.starts_with("dashboard_cssonly/") {
                skipped += 1;
                continue;
            }
            cases_seen += 1;
            *tiers.entry(format!("{}x{} {}", vw as i64, vh as i64, c["tier"].as_str().unwrap())).or_default() += 1;
            let own_c = c;
            let delta = MODE_DELTAS.iter().find(|(m, _)| *m == own_c["mode"].as_str().unwrap());
            let model = layout_osk(vw, vh, own_c["mode"].as_str().unwrap(), own_c["layer"].as_str().unwrap(), own_c["shift"].as_bool().unwrap(), own_c["caps"].as_bool().unwrap(), own_c["label"].as_str().unwrap(), &font);
            // A listed arm is checked against the captured `.osknumrow` pad instead of its own
            // 1.5.26 record, and must have MOVED off that record.
            let expected: Value;
            let c = match delta {
                Some((_, refmode)) => {
                    let g = layout_osk(vw, vh, refmode, "numbers", false, false, "Enter", &font);
                    let moved = own_c["rows"].as_array().unwrap().len() != model.rows.len()
                        || own_c["rows"].as_array().unwrap().iter().zip(&model.rows).any(|(r, m)| r["c"].as_str() != Some(m.cls.as_str()));
                    assert!(moved, "{key}: listed as a Q38/Q43 delta but still paints 1.5.26's keyboard");
                    *delta_cases.entry(own_c["mode"].as_str().unwrap().to_string()).or_default() += 1;
                    expected = expected_from(own_c, &g);
                    &expected
                }
                None => own_c,
            };
            observed.push((format!("{profile} {key}"), model.osk_h_px));
            let hinted = c["hint"].is_object();
            let mut log: Vec<String> = Vec::new();
            let mut e = 0usize;
            let mut t = 0usize;

            // -- panel box, capture-pinned frame (left:0 + translateX(-50%)) and app cascade --
            let or = c["oskRect"].as_array().unwrap();
            // y is bottom:0 anchored, i.e. derived from the height, so it joins the height's class
            let (a, b) = cmp(&format!("{key} panel x/w"), vec![model.panel.x, model.panel.w], vec![want_edges(or, 0, 1)[0], want_edges(or, 2, 3)[0]], true, &mut log);
            e += a;
            t += b;
            let (a, b) = cmp(&format!("{key} panel y/h{}", if hinted { " (contains the .oskhint line box)" } else { "" }), vec![model.panel.y, model.panel.h], vec![want_edges(or, 1, 2)[0], want_edges(or, 3, 4)[0]], !hinted, &mut log);
            e += a;
            t += b;
            let na = want_edges(c["oskNativeRect"].as_array().unwrap(), 0, 4);
            let (a, b) = cmp(&format!("{key} panel app-cascade x/w"), vec![model.panel_app.x, model.panel_app.w], vec![na[0], na[2]], true, &mut log);
            e += a;
            t += b;
            let (a, b) = cmp(&format!("{key} panel app-cascade y/h"), vec![model.panel_app.y, model.panel_app.h], vec![na[1], na[3]], !hinted, &mut log);
            e += a;
            t += b;

            // -- rows and keys --
            let rows_fx = c["rows"].as_array().unwrap();
            assert_eq!(rows_fx.len(), model.rows.len(), "{key}: row count");
            heights.push(model.rows[0].rect.h);
            for (ri, rf) in rows_fx.iter().enumerate() {
                let mr = &model.rows[ri];
                assert_eq!(rf["c"].as_str().unwrap(), mr.cls, "{key} row {ri}: class");
                if rf["c"].as_str().unwrap().contains("osknumrow") {
                    numrow_seen += 1;
                }
                // y is derived from the bottom-pinned panel height, so in a hinted case it inherits
                // the .oskhint seam; x/w/h stay structural.
                let re = want_edges(rf["rect"].as_array().unwrap(), 0, 4);
                let (a, b) = cmp(&format!("{key} row {ri} ({}) x/w/h", mr.cls), vec![mr.rect.x, mr.rect.w, mr.rect.h], vec![re[0], re[2], re[3]], true, &mut log);
                e += a;
                t += b;
                let (a, b) = cmp(&format!("{key} row {ri} y{}", if hinted { " (rides the .oskhint seam)" } else { "" }), vec![mr.rect.y], vec![re[1]], !hinted, &mut log);
                e += a;
                t += b;
                let kf = rf["keys"].as_array().unwrap();
                assert_eq!(kf.len(), mr.keys.len(), "{key} row {ri}: key count");
                // Q42 (owner D52) DELIBERATE DELTA: a row carrying the space key joins with the
                // declared cap footprint (space == SPACE_MAX_W, the wides absorb the freed width,
                // the row total unchanged) instead of 1/64 px capture parity on x/w.
                // The cap only BITES where 1.5.26 let the space key grow past it (1920, 1024);
                // below that (756x480: 241.69px) the row must still match the capture exactly.
                let mw: Vec<f64> = mr.keys.iter().map(|k| px_lu(k.rect.w)).collect();
                let sw: Vec<f64> = kf.iter().map(|k| want_edges(k["rect"].as_array().unwrap(), 2, 3)[0] as f64 / 64.0).collect();
                let space_i = mr.keys.iter().position(|k| k.cls.split_whitespace().any(|c| c == "space"));
                let q42 = space_i.filter(|si| sw[*si] > SPACE_MAX_W);
                if let Some(si) = q42 {
                    dashgo_kiosk::layout::osk_geom::q42_row_conserved(&mw, &sw, si)
                        .unwrap_or_else(|err| panic!("{key} row {ri}: Q42 footprint: {err}"));
                    q42_rows += 1;
                }
                for (ki, kfx) in kf.iter().enumerate() {
                    let mk = &mr.keys[ki];
                    assert_eq!(kfx["t"].as_str().unwrap(), mk.label, "{key} row {ri} key {ki}: label");
                    assert_eq!(kfx["c"].as_str().unwrap(), mk.cls, "{key} row {ri} key {ki}: class");
                    let ke = want_edges(kfx["rect"].as_array().unwrap(), 0, 4);
                    if q42.is_some() {
                        // x/w are covered by the Q42 rule above; the row's y/h stay exact.
                        let _ = (ke[0], ke[2]);
                    } else {
                        let (a, b) = cmp(&format!("{key} key[{ri}.{ki}] {:?} {} x/w/h", mk.label, mk.cls), vec![mk.rect.x, mk.rect.w, mk.rect.h], vec![ke[0], ke[2], ke[3]], true, &mut log);
                        e += a;
                        t += b;
                    }
                    let (a, b) = cmp(&format!("{key} key[{ri}.{ki}] y{}", if hinted { " (rides the .oskhint seam)" } else { "" }), vec![mk.rect.y], vec![ke[1]], !hinted, &mut log);
                    e += a;
                    t += b;
                    if mk.cls.contains("space") {
                        // Quirk 1 anti-rot: the border-box-distributing flex basis must be what
                        // produced this width, not naive grow-proportional sharing.
                        let roww = px_lu(mr.rect.w);
                        let gap = if mr.cls.contains("osk-actions") && vw <= 760.0 { 4.0 } else { 8.0 };
                        let free = roww - gap * (kf.len() - 1) as f64;
                        quirk_space_delta_max = quirk_space_delta_max.max((px_lu(mk.rect.w) - free * 5.0 / 13.0).abs());
                    }
                }
                if !rf["c"].as_str().unwrap().contains("osknumrow") && mr.cls.contains("oskrow") && c["mode"].as_str().unwrap() == "numbers" {
                    fullpad_seen += 1;
                }
            }

            // -- the .oskhint line box (text-driven class) --
            if hinted {
                let h = model.hint.expect("numeric modes always render a hint");
                let (a, b) = cmp(&format!("{key} .oskhint (line-height:normal seam)"), vec![h.x, h.y, h.w, h.h], want_edges(c["hint"]["rect"].as_array().unwrap(), 0, 4), false, &mut log);
                e += a;
                t += b;
            } else {
                assert!(model.hint.is_none(), "{key}: unexpected hint");
            }

            // -- --osk-h and the padding it pushes --
            let want_h = c["oskH"].as_str().unwrap().trim_end_matches("px").parse::<i64>().unwrap();
            if hinted {
                if (model.osk_h_px - want_h).abs() > 2 {
                    log.push(format!("{key} --osk-h: model {}px vs webkit {want_h}px (text-driven tol 2px)", model.osk_h_px));
                } else {
                    t += 1;
                }
            } else {
                assert_eq!(model.osk_h_px, want_h, "{key}: --osk-h = ceil(panel height)");
                e += 1;
            }
            for hfx in c["hosts"].as_array().unwrap() {
                let sel = hfx["sel"].as_str().unwrap();
                if sel == "__scrollingElement" || sel == "__body" {
                    continue;
                }
                let pad = hfx["padBottom"].as_str().unwrap().trim_end_matches("px").parse::<f64>().unwrap();
                // The rule is gated on the host being shown (`#ctrlpage-content.ctrlpage.show
                // .osk-open`, `#popbody.osk-open`): the dashboard host's fallback host carries
                // .osk-open but is display:none, so --osk-h must push NOTHING there.
                let want = if pad == 0.0 || hfx["display"].as_str() == Some("none") {
                    0
                } else if sel.contains("popbody") {
                    POPBODY_PAD_ADD + want_h * LPU
                } else {
                    CTRL_PAGE_PAD_ADD + want_h * LPU
                };
                assert_eq!(lu(pad), want, "{key}: {sel} padding-bottom (display {:?}) must follow calc(+24px / +18px) or be 0 when hidden", hfx["display"].as_str());
                e += 1;
            }

            for f in log {
                if let Some((_, cause)) = KNOWN_OPEN.iter().find(|(k, _)| *k == key) {
                    open_hits.push(format!("{key}: still open ({cause})"));
                } else {
                    failures.push(f);
                }
            }
            exact += e;
            text += t;
        }
    }

    let not_open: Vec<_> = KNOWN_OPEN.iter().filter(|(k, _)| !open_hits.iter().any(|h| h.starts_with(&format!("{k}:")))).map(|(k, _)| *k).collect();
    assert!(not_open.is_empty(), "KNOWN_OPEN entries that now PASS (anti-rot, remove them): {not_open:?}");
    assert!(failures.is_empty(), "{} geometry mismatches, first 8:\n{}", failures.len(), failures.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));

    assert_eq!(cases_seen, 144, "modelled case count (12 cases x 2 live hosts x 6 captures)");
    assert_eq!(skipped, 12, "dashboard_cssonly evidence records (2 per capture x 6)");
    assert_eq!(heights.len(), 144, "one row height per modelled case");
    assert!(heights.iter().any(|h| *h == 52 * LPU) && heights.iter().any(|h| *h == 64 * LPU), "both min-height clamp lanes (52px, 64px) must be exercised: {heights:?}");
    // Q38/Q43: every numeric pad now carries `.osknumrow`, so the full-width pad no longer exists
    // on the live path — the three delta records per capture x host must account for the moved
    // cases instead (1 `numbers` + 2 `number`, each host, six captures).
    assert_eq!(fullpad_seen, 0, "the full-width numeric pad is gone (Q43)");
    assert!(numrow_seen >= 48, ".osknumrow rows must dominate the numeric pads: {numrow_seen}");
    assert_eq!(delta_cases.get("numbers"), Some(&12), "numbers-mode delta cases (6 captures x 2 hosts): {delta_cases:?}");
    assert_eq!(delta_cases.get("number"), Some(&24), "number-mode delta cases (2 per capture x host): {delta_cases:?}");
    assert!(quirk_space_delta_max > 2.0, "the border-box flex distribution quirk is not exercised (max space-key delta {quirk_space_delta_max}px)");
    // Q42 (owner D52): the cap BINDS only where 1.5.26 let the space key grow past it — the two
    // 1920 captures and the two 1024 ones (at 756x480 it reaches 241.69px, under the cap, and the
    // row keeps exact capture parity): 4 captures x 6 text cases x 2 hosts = 48 rows.
    assert_eq!(q42_rows, 48, "Q42 space-key cap rows exercised");
    assert_eq!(tiers.len(), 3, "tiers seen: {tiers:?}");

    println!("osk geometry gate: {cases_seen} cases, {exact} structural boxes exact to 1/64 px, {text} text-driven boxes within 2 px, {skipped} css-only evidence records skipped");
    println!("tiers {tiers:?}; space-key quirk max delta {quirk_space_delta_max:.4} px; .osknumrow rows {numrow_seen}, full-width pads {fullpad_seen}; KNOWN_OPEN {}", KNOWN_OPEN.len());
    println!("--osk-h values seen: {:?}", {
        let mut v: Vec<i64> = observed.iter().map(|(_, h)| *h).collect::<Vec<_>>();
        v.sort();
        v.dedup();
        v
    });
}
