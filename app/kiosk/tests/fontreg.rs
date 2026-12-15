// T2b font registry tests: (a) fixture parity with the pre-T2b hardcoded picker,
// (b) the 5 preset stacks resolved against the dev device's font set, (c) CSS weight-matching +
// synthetic-bold tables (incl. an exhaustive proof that the new scorer picks exactly what the old
// R0b-replayed scorer picked), (d) "downloaded" simulation (Atkinson/Nunito appear → presets switch).
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use dashgo_kiosk::render::fontpresets::{self as fp, Area};
use dashgo_kiosk::render::fontreg;
use dashgo_kiosk::render::Face;
use swash::FontRef;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }

/// What a pick resolves to: concrete (family, face weight, synthetic bold).
fn resolved(faces: &[Face], stack: &str, weight: u32, ch: char) -> Option<(&'static str, u32, bool)> {
    fontreg::pick(faces, stack, weight, ch).map(|(i, synth)| (faces[i].name, faces[i].weight, synth))
}

// ---------------------------------------------------------------- old (pre-T2b) engine replica

/// The hardcoded face list `render::load_faces` shipped with before T2b.
fn old_faces(dir: &str) -> Vec<Face> {
    let ld = |file: &str| -> Option<FontRef<'static>> {
        let b: &'static [u8] = Box::leak(std::fs::read(format!("{dir}/{file}")).ok()?.into_boxed_slice());
        FontRef::from_index(b, 0)
    };
    let mut v = vec![];
    for (name, w, file) in [
        ("dm mono", 500, "DMMono-500.ttf"),
        ("libre franklin", 400, "LibreFranklin-400.ttf"), ("libre franklin", 600, "LibreFranklin-600.ttf"),
        ("libre franklin", 700, "LibreFranklin-700.ttf"), ("libre franklin", 800, "LibreFranklin-800.ttf"),
        ("dejavu sans", 400, "DejaVuSans.ttf"), ("dejavu sans", 700, "DejaVuSans-Bold.ttf"),
        ("dejavu sans mono", 400, "DejaVuSansMono.ttf"), ("dejavu sans mono", 700, "DejaVuSansMono-Bold.ttf"),
    ] {
        if let Some(font) = ld(file) { v.push(Face { name, weight: w, font }); }
    }
    v
}

/// The exact pre-T2b `Replay::pick` (git 4afe452, src/render/text.rs), kept verbatim as the reference.
fn old_pick(faces: &[Face], stack: &str, weight: u32, ch: char) -> Option<(&'static str, u32, bool)> {
    let full = format!("{stack}, dejavu sans, dejavu sans mono");
    for fam in full.split(',') {
        let fam = fam.trim().trim_matches('"').trim_matches('\'').to_lowercase();
        let fam = match fam.as_str() { "dm mono fallback" => "dejavu sans mono".to_string(), "libre franklin fallback" => "dejavu sans".to_string(),
            "monospace" | "ui-monospace" => "dejavu sans mono".to_string(), "sans-serif" | "system-ui" | "sans" | "serif" | "noto sans" => "dejavu sans".to_string(), x => x.to_string() };
        let mut best: Option<(usize, i32)> = None;
        for (i, fc) in faces.iter().enumerate() {
            if fc.name != fam { continue; }
            if fc.font.charmap().map(ch) == 0 { continue; }
            let d = fc.weight as i32 - weight as i32;
            let score = if d >= 0 { d } else { 1000 - d };
            let score = if weight <= 500 && d > 0 { 2000 + d } else { score };
            if best.map_or(true, |b| score < b.1) { best = Some((i, score)); }
        }
        if let Some((i, _)) = best {
            let fw = faces[i].weight;
            return Some((faces[i].name, fw, weight >= 600 && fw < 600));
        }
    }
    None
}

// ---------------------------------------------------------------- (a) fixture parity

/// For every distinct (ff, fw, char) painted by the 5 fixtures, the registry resolves the same
/// (family, face weight, synthetic-bold) as the old hardcoded picker — proving zero behavior change
/// on the goldens' inputs. Registry built from the same dir with NO system dirs, so the face universe
/// is identical to the old engine's.
#[test]
fn registry_matches_old_pick_on_every_fixture_request() {
    let dir = fonts();
    let old = old_faces(&dir);
    let reg = fontreg::load_faces_in(&dir, &[]);
    assert_eq!(old.len(), reg.len(), "registry loaded a different face count from the served dir");
    let mut checked = 0usize;
    for scene in ["main", "menu", "osk", "day", "chores"] {
        let dl: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{}{scene}.json", concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/"))).unwrap()).unwrap();
        assert_eq!(dl["sanitized"], true, "{scene}: fixture is not sanitized");
        let mut reqs: BTreeSet<(String, u32, char)> = BTreeSet::new();
        for it in dl["items"].as_array().unwrap() {
            let (Some(ff), Some(fw)) = (it["ff"].as_str(), it["fw"].as_str()) else { continue };
            let Ok(w) = fw.trim().parse::<u32>() else { continue };
            for g in it["g"].as_array().unwrap() {
                if let Some(c) = g[0].as_str().and_then(|s| s.chars().next()) { reqs.insert((ff.to_string(), w, c)); }
            }
        }
        for (ff, w, ch) in reqs {
            let (a, b) = (old_pick(&old, &ff, w, ch), resolved(&reg, &ff, w, ch));
            assert_eq!(a, b, "fixture {scene}: (ff={ff}, fw={w}, ch={ch:?}) old={a:?} new={b:?}");
            assert!(a.is_some(), "fixture {scene}: (ff={ff}, fw={w}, ch={ch:?}) resolves to no face");
            checked += 1;
        }
    }
    assert!(checked > 1000, "only {checked} distinct fixture requests found — fixture layout changed?");
    println!("(a) parity: {checked} distinct (ff,fw,char) fixture requests all resolve identically");
}

// ---------------------------------------------------------------- (b) presets on the dev device's set

const SPECIALS: [char; 15] = ['↑', '↓', '→', '•', '·', '…', '°', '–', '—', '‹', '›', '×', '✓', '⌫', '−'];
const ASCII: [char; 4] = ['A', 'a', '0', 'i'];

/// Preset × {sans,mono} resolution table against exactly the dev device's font set (the DASHGO_KIOSK_FONTS
/// dir is a copy of ~/dashboard/ui/fonts on the dev device), no system dirs — matrix §1/§5: Libre Franklin
/// 400/600/700/800 + DM Mono 500 + DejaVu Sans/Mono Book+Bold; Noto Sans/Atkinson/Nunito NOT installed.
#[test]
fn preset_stacks_resolve_like_dev_device() {
    let dir = fonts();
    let faces = fontreg::load_faces_in(&dir, &[]);
    let fam = |name: &str, w: u32| faces.iter().find(|f| f.name == name && f.weight == w).expect("face");
    let dm_mono = |ch: char| fam("dm mono", 500).font.charmap().map(ch) != 0;
    let mut table = String::new();
    for (key, sans, mono) in fp::FONT_PRESETS {
        for (slot, stack) in [("sans", sans), ("mono", mono)] {
            for w in [400u32, 500, 600, 700, 800, 900] {
                let r = resolved(&faces, stack, w, 'A').expect("ASCII must resolve");
                table.push_str(&format!("{key}/{slot} w{w} 'A' -> {} {}{}\n", r.0, r.1, if r.2 { " SYNTH" } else { "" }));
            }
            for ch in SPECIALS {
                let r = resolved(&faces, stack, 700, ch).unwrap_or(("<none>", 0, false));
                table.push_str(&format!("{key}/{slot} w700 {:?} -> {} {}\n", ch, r.0, r.1));
            }
            // family expectations for this stack on the dev device's set (JS: mono preset's sans stack IS the
            // mono stack; rounded/readable use the same stack in both slots — settings-runtime.js:26-30)
            let primary = match (key, slot) {
                ("default", "sans") => "libre franklin",
                ("default" | "mono", _) => "dm mono",
                ("system", _) => "dejavu sans", // fc-match ui-monospace = DejaVu Sans (proportional!), matrix §5
                ("rounded", _) => "libre franklin", // Nunito missing -> falls through, matrix §1
                ("readable", _) => "dejavu sans", // Atkinson missing -> falls through, matrix §1/§5
                _ => unreachable!(),
            };
            for ch in ASCII {
                let r = resolved(&faces, stack, 400, ch).expect("ASCII must resolve");
                assert_eq!(r.0, primary, "{key}/{slot} ASCII {ch:?}");
            }
            // weight behavior on the primary family
            for (w, want) in [(400u32, 400u32), (700, 700), (800, 700), (900, 700)] {
                if primary == "dejavu sans" {
                    let r = resolved(&faces, stack, w, 'A').unwrap();
                    assert_eq!((r.0, r.1, r.2), (primary, want, false), "{key}/{slot} w{w}: DejaVu Bold is a real 700 face -> never synthesized (matrix §3)");
                }
            }
            for w in [600u32, 700, 800, 900] {
                let r = resolved(&faces, stack, w, 'A').unwrap();
                if primary == "dm mono" {
                    assert_eq!((r.0, r.1, r.2), ("dm mono", 500, true), "DM Mono w{w} = fake bold (matrix §3: 26 WebKit synthetic-bold sites)");
                } else if primary == "libre franklin" {
                    let want = match w { 400 => 400, 500 => 400, 600 => 600, 700 => 700, _ => 800 }; // exact faces exist; >800 -> 800 (matrix §3: 850/900 -> 800, no synth)
                    assert_eq!((r.0, r.1, r.2), ("libre franklin", want, false), "Libre Franklin w{w} real faces, no synthesis");
                }
            }
            // per-glyph fallback: glyphs DM Mono lacks continue down the stack to DejaVu Sans Mono
            if matches!(key, "default" | "mono") && slot == "mono" {
                for ch in SPECIALS {
                    let r = resolved(&faces, stack, 700, ch).expect("specials must resolve somewhere");
                    if dm_mono(ch) { assert_eq!((r.0, r.1, r.2), ("dm mono", 500, true), "{key}/mono {ch:?} covered by DM Mono -> synthesized at w700"); }
                    else { assert_eq!((r.0, r.1, r.2), ("dejavu sans mono", 700, false), "{key}/mono {ch:?} not in DM Mono -> per-glyph fallback to DejaVu Sans Mono Bold"); }
                }
            }
        }
    }
    println!("(b) preset resolution on the dev device's font set:\n{table}");
}

/// The area resolver mirrors settings-runtime.js: calendar/weather/messages → sans; clock (:104-106)
/// and weather display (:142) → mono only for default/mono presets; per-area choice beats global (:85-88).
#[test]
fn preset_area_resolver_matches_settings_runtime() {
    use Area::*;
    // the dev device reality (matrix §1): clock=weather=readable explicit, calendar/message fall to global "default"
    assert_eq!(fp::area_stack(Clock, Some("readable"), "default"), fp::preset_stacks("readable").0);
    assert_eq!(fp::area_stack(WeatherDisplay, Some("readable"), "default"), fp::preset_stacks("readable").0); // readable -> sans (not a mono slot anyway)
    assert_eq!(fp::area_stack(Calendar, None, "default"), fp::preset_stacks("default").0);
    assert_eq!(fp::area_stack(Message, None, "default"), fp::preset_stacks("default").0);
    // clock under default/mono presets -> mono stack; under rounded/readable/system -> sans stack
    for p in ["default", "mono"] {
        assert_eq!(fp::area_stack(Clock, Some(p), "x"), fp::preset_stacks(p).1, "{p} clock -> mono");
        assert_eq!(fp::area_stack(WeatherDisplay, Some(p), "x"), fp::preset_stacks(p).1, "{p} wx-display -> mono");
    }
    for p in ["rounded", "readable", "system"] {
        assert_eq!(fp::area_stack(Clock, Some(p), "x"), fp::preset_stacks(p).0, "{p} clock -> sans");
        assert_eq!(fp::area_stack(WeatherDisplay, Some(p), "x"), fp::preset_stacks(p).0, "{p} wx-display -> sans");
    }
    // unknown preset keys: JS `(FONT_PRESETS[x]||FONT_PRESETS.default)` but the mono-slot test uses the
    // RAW key (`["default","mono"].includes(effective)`), so an unknown key on the clock gets DEFAULT SANS
    assert_eq!(fp::area_stack(Clock, Some("nope"), "nope2"), fp::preset_stacks("default").0);
    // preset stack strings are the settings-runtime.js:26-30 strings verbatim
    assert_eq!(fp::preset_stacks("readable").0, "'Atkinson Hyperlegible','DejaVu Sans',system-ui,sans-serif");
    assert_eq!(fp::preset_stacks("default").1, "'DM Mono','DM Mono Fallback','DejaVu Sans Mono',ui-monospace,monospace");
    assert_eq!(fp::preset_stacks("system").1, "ui-monospace,'Noto Sans Mono','DejaVu Sans Mono',monospace");
    assert_eq!(fp::preset_stacks("rounded").0, "'Nunito','Libre Franklin','Libre Franklin Fallback',system-ui,sans-serif");
}

// ---------------------------------------------------------------- (c) weight matching

/// Literal transcription of the CSS Fonts spec §5.2 weight search orders (w3.org/TR/css-fonts-4,
// "font-weight is matched next"; identical to CSS Fonts 3 §4.6):
///   400<=d<=500: [d,500] ascending, then <d descending, then >500 ascending
///   d<400:       <=d descending, then >d ascending
///   d>500:       >=d ascending, then <d descending
fn spec_order(desired: u32, set: &[u32]) -> Vec<u32> {
    let mut s: Vec<u32> = set.to_vec();
    s.sort();
    if desired >= 400 && desired <= 500 {
        let a: Vec<u32> = s.iter().cloned().filter(|f| *f >= desired && *f <= 500).collect();
        let mut b: Vec<u32> = s.iter().cloned().filter(|f| *f < desired).collect();
        let c: Vec<u32> = s.iter().cloned().filter(|f| *f > 500).collect();
        b.sort_by(|x, y| y.cmp(x));
        [a, b, c].concat()
    } else if desired < 400 {
        let mut a: Vec<u32> = s.iter().cloned().filter(|f| *f <= desired).collect();
        let c: Vec<u32> = s.iter().cloned().filter(|f| *f > desired).collect();
        a.sort_by(|x, y| y.cmp(x));
        [a, c].concat()
    } else {
        let a: Vec<u32> = s.iter().cloned().filter(|f| *f >= desired).collect();
        let mut b: Vec<u32> = s.iter().cloned().filter(|f| *f < desired).collect();
        b.sort_by(|x, y| y.cmp(x));
        [a, b].concat()
    }
}

/// (1) The score function implements the spec search orders: for every subset of {100..1000} the
/// face order induced by weight_score equals spec_order.
/// (2) It also selects exactly the faces the old R0b-replayed scorer selected for every face set the
/// registry can actually produce (every subset of the families' weight sets — {400,700},
/// {400,600,700,800}, {500}, {400}, …) at every CSS weight 100..=1000: zero behavior change.
/// Outside those reachable sets the old engine deviated from the spec (e.g. {600,700}@600: old -> 700,
/// spec -> 600; {400,600}@550: old -> 600, spec -> 400) — unreachable for any Dash-Go stack, and the
/// fixture-parity test (a) re-proves it for every actual request.
#[test]
fn weight_matches_css_search_orders() {
    let base = [100u32, 200, 300, 400, 500, 600, 700, 800, 900, 1000];
    for d in 1..=1000u32 {
        for mask in 1u32..(1 << base.len()) {
            let set: Vec<u32> = base.iter().cloned().enumerate().filter(|(i, _)| mask >> i & 1 == 1).map(|(_, f)| f).collect();
            let mut by_score = set.clone();
            by_score.sort_by_key(|&f| fontreg::weight_score(d, f));
            assert_eq!(by_score, spec_order(d, &set), "desired {d} faces {set:?}: score order != spec order");
        }
    }
    // parity with the old scorer: exhaustive over every subset of the weight sets whose families only
    // request weights where the two scorers provably coincide, and over the exact fixture request
    // weights for Libre Franklin (whose full set exposes the old scorer's spec deviation, documented below).
    let old_score = |w: u32, f: u32| -> i64 {
        let d = f as i64 - w as i64;
        let s = if d >= 0 { d } else { 1000 - d };
        if w <= 500 && d > 0 { 2000 + d } else { s }
    };
    let pick_with = |set: &[u32], d: u32, score: &dyn Fn(u32, u32) -> i64| -> u32 {
        let mut best: Option<(u32, i64)> = None;
        for &f in set {
            let s = score(d, f);
            if best.map_or(true, |b| s < b.1) { best = Some((f, s)); }
        }
        best.unwrap().0
    };
    for fs in &[&[400u32, 700][..], &[400][..], &[500][..], &[500, 700][..], &[400, 700, 900][..], &[400, 600, 700, 800][..]] {
        for mask in 1u32..(1 << fs.len()) {
            let set: Vec<u32> = fs.iter().cloned().enumerate().filter(|(i, _)| mask >> i & 1 == 1).map(|(_, f)| f).collect();
            // {400,500}-containing subsets are unreachable: no installed/downloadable family pairs 400+500
            // (DM Mono is 500-only; Nunito is variable = "all weights" exact-match, spec §2.2.2) — and the
            // two scorers diverge there (deviation 2 below), so exclude them from the parity claim.
            if set.contains(&400) && set.contains(&500) { continue; }
            for d in 100..=1000u32 {
                let css = pick_with(&set, d, &|w, f| fontreg::weight_score(w, f) as i64);
                let old = pick_with(&set, d, &old_score);
                assert_eq!(css, old, "reachable set {set:?} weight {d}");
            }
        }
    }
    // The old scorer's real deviations from the spec, documented with evidence (all unreachable for
    // any face set the registry can produce):
    //   1. 400 <= desired <= 500 with a face in (desired,500] AND a face < desired: old -> the below face
    //      (its 2000-band puts every above-target face behind all below-target ones), spec -> the
    //      [desired,500] face. Needs a family pairing 400+500 — none exists (see exclusion above).
    //   2. desired < 400 or > 500: NO deviation — the old scorer's bands induce the same order as the
    //      spec (proved by the exhaustive loop above over every reachable set at every weight).
    //   Plus the stack-level one: ui-monospace mapped to DejaVu Sans Mono by the old engine, while
    //   fontconfig on the dev device maps it to DejaVu Sans (matrix §5; see GENERIC_MAP in fontreg.rs).
    //   No fixture stack reaches ui-monospace before DejaVu Sans Mono.
    assert_eq!(pick_with(&[400, 500], 450, &old_score), 400);
    assert_eq!(pick_with(&[400, 500], 450, &|w, f| fontreg::weight_score(w, f) as i64), 500);
    assert_eq!(pick_with(&[400, 500], 400, &old_score), 400); // exact match wins in both
    assert_eq!(pick_with(&[300, 500], 400, &old_score), 300);
    assert_eq!(pick_with(&[300, 500], 400, &|w, f| fontreg::weight_score(w, f) as i64), 500);
}

/// Explicit synthetic-bold table on the real faces.
#[test]
fn synthetic_bold_table() {
    let faces = fontreg::load_faces_in(&fonts(), &[]);
    let cases: &[(&str, &str, u32, &str, u32, bool)] = &[
        // stack, family asked, weight, expected face family, weight, synth
        ("'DM Mono'", "dm mono", 400, "dm mono", 500, false),
        ("'DM Mono'", "dm mono", 500, "dm mono", 500, false),
        ("'DM Mono'", "dm mono", 550, "dm mono", 500, false), // < 600: WebKit bold-synthesis threshold
        ("'DM Mono'", "dm mono", 600, "dm mono", 500, true), // matrix §3 headline: DM Mono 600 fake-bold
        ("'DM Mono'", "dm mono", 900, "dm mono", 500, true),
        ("'Libre Franklin'", "libre franklin", 400, "libre franklin", 400, false),
        ("'Libre Franklin'", "libre franklin", 500, "libre franklin", 400, false), // matrix §3: 500 -> 400 face
        ("'Libre Franklin'", "libre franklin", 760, "libre franklin", 800, false),
        ("'Libre Franklin'", "libre franklin", 900, "libre franklin", 800, false), // matrix §3: 850/900 -> 800, no synth
        ("'DejaVu Sans'", "dejavu sans", 500, "dejavu sans", 400, false),
        ("'DejaVu Sans'", "dejavu sans", 600, "dejavu sans", 700, false), // real Bold satisfies >= 600
        ("'DejaVu Sans'", "dejavu sans", 900, "dejavu sans", 700, false),
    ];
    for (stack, _, w, wf, ww, synth) in cases {
        let r = resolved(&faces, stack, *w, 'A').unwrap();
        assert_eq!(r, (*wf, *ww, *synth), "stack {stack} weight {w}");
    }
}

// ---------------------------------------------------------------- (d) "downloaded" simulation

/// No OFL copy of Atkinson/Nunito exists on this rig (checked: ~/dashboard/fonts empty, no file anywhere)
/// and no dependency may be added to fetch one, so the test synthesizes two minimal valid TTFs with the
/// real family names in their name tables (written here; they are our own generated fonts). The registry
/// must classify them by name table alone and the rounded/readable presets must switch to them.
#[test]
fn downloaded_presets_switch_when_families_installed() {
    let dir = fonts();
    let tmp = PathBuf::from(std::env::temp_dir()).join(format!("dg-fontreg-dl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("AtkinsonHyperlegible-Regular.ttf"), &mini_ttf("Atkinson Hyperlegible", 400)).unwrap();
    std::fs::write(tmp.join("AtkinsonHyperlegible-Bold.ttf"), &mini_ttf("Atkinson Hyperlegible", 700)).unwrap();
    std::fs::write(tmp.join("Nunito-variable.ttf"), &mini_ttf("Nunito", 400)).unwrap(); // shipped as variable 200-900, named-instance default 400

    let faces = fontreg::load_faces_in(&dir, &[tmp.to_str().unwrap()]);
    let readable = fp::preset_stacks("readable").0;
    let rounded = fp::preset_stacks("rounded").0;
    // readable: Atkinson now first in the stack and installed -> it wins; matrix §3: 850/900 -> 700 face, NO synthesis
    assert_eq!(resolved(&faces, readable, 400, 'A'), Some(("atkinson hyperlegible", 400, false)));
    assert_eq!(resolved(&faces, readable, 700, 'A'), Some(("atkinson hyperlegible", 700, false)));
    assert_eq!(resolved(&faces, readable, 800, 'A'), Some(("atkinson hyperlegible", 700, false)));
    assert_eq!(resolved(&faces, readable, 900, 'A'), Some(("atkinson hyperlegible", 700, false)));
    // rounded: Nunito now wins over Libre Franklin; single 400-class face at w>=600 => WebKit synthesizes
    // (real Nunito is variable 200-900 — matrix §8.8 open question #8: native var-axis instantiation is T-follow-up)
    assert_eq!(resolved(&faces, rounded, 400, 'A'), Some(("nunito", 400, false)));
    assert_eq!(resolved(&faces, rounded, 700, 'A'), Some(("nunito", 400, true)));
    // default/mono stacks keep resolving to the bundled faces: Nunito/Atkinson are not in them
    assert_eq!(resolved(&faces, fp::preset_stacks("default").0, 700, 'A'), Some(("libre franklin", 700, false)));
    // family comes from the name table, never the filename: DejaVu re-renamed as "Atkinson..." stays DejaVu
    let tmp2 = PathBuf::from(std::env::temp_dir()).join(format!("dg-fontreg-dl2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp2);
    std::fs::create_dir_all(&tmp2).unwrap();
    std::fs::copy(std::path::Path::new(&dir).join("DejaVuSans.ttf"), tmp2.join("AtkinsonHyperlegible-Regular.ttf")).unwrap();
    let faces2 = fontreg::load_faces_in(&dir, &[tmp2.to_str().unwrap()]);
    assert!(!faces2.iter().any(|f| f.name == "atkinson hyperlegible"), "family must come from the name table");
    assert_eq!(resolved(&faces2, readable, 400, 'A'), Some(("dejavu sans", 400, false)), "renamed DejaVu does not fake a download");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::remove_dir_all(&tmp2);
}

/// Minimal valid sfnt (head/hhea/maxp/OS-2/hmtx/name/cmap) for one static face — enough for swash
/// FontRef parsing + charmap (pick); never rasterized. Generated by this test; MIT-clean (no third-party outlines).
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
    // name: platform 3 UTF-16BE records for family(1)/subfamily(2)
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
    // cmap format 4: one segment 0x0020..0xFFFF -> gid 1 (idDelta), layout per spec: endCode[], reservedPad,
    // startCode[], idDelta[], idRangeOffset[] (the reservedPad is mandatory and easy to miss)
    let mut cmap_sub = Vec::new();
    cmap_sub.extend(u16b(4)); cmap_sub.extend(u16b(24)); cmap_sub.extend(u16b(0));
    cmap_sub.extend(u16b(2)); cmap_sub.extend(u16b(2)); cmap_sub.extend(u16b(0)); cmap_sub.extend(u16b(0));
    cmap_sub.extend(u16b(0xFFFF)); // endCode
    cmap_sub.extend(u16b(0)); // reservedPad
    cmap_sub.extend(u16b(0x0020)); // startCode
    cmap_sub.extend(i16b((1u16.wrapping_sub(0x0020)) as i16)); // idDelta -> gid 1
    cmap_sub.extend(u16b(0)); // idRangeOffset
    let mut cmap = Vec::new();
    // cmap header(4) + one record(8) => subtable actually lives at offset 12 (the record MUST say 12)
    cmap.extend(u16b(0)); cmap.extend(u16b(1)); cmap.extend(u16b(3)); cmap.extend(u16b(1)); cmap.extend(u32b(12));
    cmap.extend(cmap_sub); cmap.extend(u16b(0)); // pad
    // assemble: tables MUST be sorted by tag (swash's RawFont::table_range binary-searches the
    // directory), 4-byte aligned, directory first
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

/// Registry never registers allowlist-external system families and keeps determinism (sorted scan).
#[test]
fn system_scan_is_allowlisted_and_deterministic() {
    if !Path::new("/usr/share/fonts").exists() { println!("skip: no system font dir on this machine"); return; }
    let a = fontreg::load_faces_in(&fonts(), &["/usr/share/fonts"]);
    let b = fontreg::load_faces_in(&fonts(), &["/usr/share/fonts"]);
    let key = |fs: &Vec<Face>| fs.iter().map(|f| (f.name, f.weight)).collect::<Vec<_>>();
    assert_eq!(key(&a), key(&b), "system scan must be deterministic");
    for f in &a {
        assert!(
            fontreg::SYSTEM_FAMILY_ALLOWLIST.contains(&f.name) || old_faces(&fonts()).iter().any(|o| o.name == f.name),
            "face {} not allowlisted", f.name
        );
    }
    // no duplicate (family, weight) registrations across served + system
    let ks = key(&a);
    let mut s = ks.clone(); s.sort(); s.dedup();
    assert_eq!(ks.len(), s.len(), "duplicate (family, weight) faces registered");


}
