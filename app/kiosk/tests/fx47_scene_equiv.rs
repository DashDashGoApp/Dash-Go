//! FX47 (P9) — the rewritten `push_text` is BYTE-IDENTICAL to the pre-FX47 one.
//!
//! `Builder::push_text_reference` is the old body, kept verbatim: it cloned the caret list,
//! collected the pens into a `Vec`, re-parsed the font weight and re-measured from a cloned font
//! stack. The new `push_text` borrows the caret list, borrows the pen list on a cluster-free run
//! and reads the weight off the style. Both push the SAME run sequence into their own `Builder`
//! (so `seq` — and therefore every item hash — lines up), and the built items must agree on
//! `(hash, bbox, owner)`; the hash covers the content salt of every `TextItem` field the painter
//! reads (stack, weight, px, ls, colour, `has_idx`, ellipsis, every glyph box, `idx`, `src`), so
//! equal hashes mean the painter cannot tell which one built the frame.
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{item_shape, Builder};
use dashgo_kiosk::visual::styles::{FontStyle, Outline, PaintStyle, weight_num};

const MONO: &str = "\"DM Mono\", \"DM Mono Fallback\", \"DejaVu Sans Mono\", ui-monospace, monospace";
const SANS: &str = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, \"DejaVu Sans\", sans-serif";

fn font(family: &str, size: f64, weight: &str, ls: f64) -> FontStyle {
    FontStyle {
        family: family.to_string(), size, weight: weight.to_string(), style: "normal".into(), letter_spacing: ls,
        line_height: "normal".into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: "normal".into(), text_overflow: "clip".into(),
    }
}

fn style(f: FontStyle, colour: &str, overflow: &'static str) -> PaintStyle {
    let mut s = PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: "transparent".into(), background_image: String::new(), color: colour.into(),
        opacity: 1.0, border_width: [0.0; 4], border_style: [(); 4].map(|_| "none".into()),
        border_color: [(); 4].map(|_| "rgb(0, 0, 0)".to_string()), border_radius: [0.0; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    };
    s.font.text_overflow = overflow.into();
    s
}

/// `(rect, text, style, owner)` — the run shapes a page actually paints, plus the shapes that
/// take the special paths: the mono hint re-anchor, grapheme clusters (FX39), ellipsis, tracking,
/// an empty run (dropped), a space-only run, and a 700-weight bold stack.
fn corpus() -> Vec<([f64; 4], String, PaintStyle, String)> {
    let mut v = Vec::new();
    let mono = style(font(MONO, 21.0, "600", 1.155), "rgb(232, 232, 234)", "clip");
    let mono_clean = style(font(MONO, 15.0, "500", 0.0), "rgb(138, 138, 147)", "clip");
    let sans = style(font(SANS, 16.0, "400", 0.0), "rgb(232, 232, 234)", "clip");
    let sans_tracked = style(font(SANS, 14.0, "850", 1.05), "rgb(90, 90, 98)", "ellipsis");
    let bold = style(font(SANS, 18.0, "700", 0.0), "rgba(255, 255, 255, 0.025)", "clip");
    let runs: Vec<([f64; 4], &str, &PaintStyle)> = vec![
        ([10.0, 20.0, 300.0, 24.0], "55:81", &mono),
        ([10.0, 48.0, 300.0, 22.0], "Work - Alex", &mono),
        ([10.0, 76.0, 300.0, 22.0], "\u{2191} TODAY", &mono),
        ([10.0, 104.0, 300.0, 24.0], "7:05:09", &mono_clean),
        ([10.0, 132.0, 300.0, 24.0], "Thursday, November 19", &sans),
        ([10.0, 160.0, 90.0, 24.0], "Manage calendars and every local source", &sans_tracked),
        ([10.0, 188.0, 300.0, 24.0], "", &sans),
        ([10.0, 216.0, 300.0, 24.0], "   ", &sans),
        ([10.0, 244.0, 300.0, 24.0], "Cafe\u{301} au lait", &sans),
        ([10.0, 272.0, 300.0, 24.0], "I \u{2764}\u{fe0f} you", &sans),
        ([10.0, 300.0, 300.0, 24.0], "\u{1F1EE}\u{1F1F9}", &sans),
        ([10.0, 328.0, 300.0, 24.0], "affairs official", &bold),
        ([10.0, 356.0, 300.0, 24.0], "Boiler service and valve replacement \u{2013} 09:00", &bold),
        ([500.5, 356.0, 88.25, 19.0], "High 47\u{b0} low 31\u{b0}", &sans_tracked),
        ([10.0, 384.0, 300.0, 24.0], "W\u{200d}\u{1F469}\u{200d}\u{1F4BB} ZWJ", &sans),
        ([10.0, 412.0, 300.0, 24.0], "line\ttab", &sans),
    ];
    for (i, (r, t, st)) in runs.into_iter().enumerate() {
        v.push((r, t.to_string(), st.clone(), format!("div.row[{i}]~t0")));
    }
    v
}

fn build(reference: bool, rp: &mut Replay) -> Scene {
    let mut b = Builder::new(1024.0, 600.0);
    b.push_clip([0.0, 0.0, 1024.0, 600.0]);
    for (r, text, st, owner) in corpus() {
        if reference { b.push_text_reference(r, &text, &st, rp, &owner); }
        else { b.push_text(r, &text, &st, rp, &owner); }
    }
    b.finish("rgb(10, 10, 13)")
}

#[test]
fn push_text_matches_the_pre_fx47_body_item_for_item() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    // A separate Replay per arm: the run caches are shared state, and neither arm may see the
    // other's placements.
    let mut rp_ref = Replay::new(load_faces(&dir));
    let (new, old) = (build(false, &mut rp), build(true, &mut rp_ref));
    let (a, b) = (item_shape(&new), item_shape(&old));
    assert_eq!(a.len(), b.len(), "item count: {} new vs {} reference", a.len(), b.len());
    assert!(a.len() >= 15, "the corpus must paint the empty run's neighbours, got {}", a.len());
    for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
        assert_eq!(x.0, y.0, "item {i} hash differs ({} vs {})", x.0, y.0);
        assert_eq!(x.1.map(f32::to_bits), y.1.map(f32::to_bits), "item {i} bbox differs: {:?} vs {:?}", x.1, y.1);
        assert_eq!(x.2, y.2, "item {i} owner differs");
    }
    // The empty run is DROPPED by both (a page's empty caption paints nothing).
    assert!(a.iter().all(|(_, _, owner)| owner.as_deref() != Some("div.row[6]~t0")), "the empty run painted");
    // Both arms built the mono runs and the cluster runs — the corpus is not a single shape.
    assert!(a.iter().any(|(_, _, o)| o.as_deref() == Some("div.row[0]~t0")), "mono run missing");
    assert!(a.iter().any(|(_, _, o)| o.as_deref() == Some("div.row[8]~t0")), "cluster run missing");
}

/// The weight fast path answers exactly what `parse::<u32>().unwrap_or(400)` did, for every form a
/// computed `font-weight` can take plus the shapes that make `parse` fail.
#[test]
fn weight_num_matches_the_parse_it_replaces() {
    let cases = ["", " ", "400", "700", "850", "100", "900", "0", "000400", "+400", " 400", "400 ", "400.0",
                 "bold", "normal", "bolder", "-400", "4294967295", "4294967296", "99999999999", "\u{ff14}00", "4\u{30}0"];
    for w in cases {
        assert_eq!(weight_num(w), w.parse::<u32>().unwrap_or(400), "{w:?}");
    }
    assert_eq!(weight_num("850"), 850);
    assert_eq!(weight_num("bold"), 400);
}
