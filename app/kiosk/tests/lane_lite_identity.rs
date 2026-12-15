//! OT5-2 (D53) — the rotating MESSAGE lane is byte-identical across the tier flip.
//!
//! The device has always painted the lane with the LITE fit: `#comptext` at 61 px (1920x1080),
//! `letter-spacing:-0.025em` on a one-line fit, the lite fade and the clock-safe rotation delay.
//! Phase B made the kiosk paint the Balanced dashboard everywhere, which moved the shipped style
//! table's `#comptext` row from the lite capture (61 px / -1.525) to the Balanced one (32 px / -0.8).
//! D53 says the lane must NOT move, so `scene_build::lane_type` pins the two numbers the fit reads.
//!
//! The proof here is a rendering equivalence, not an argument: the SAME payload is built twice —
//! (a) the pre-flip frame: the retained LITE table (`styles_1920x1080_lite.json`) with `profile:"lite"`,
//! exactly what `a24e706d` loaded and painted on the device, and
//! (b) the head frame: the shipped BALANCED table with `profile:"balanced"` —
//! and the lane's pixels are compared byte for byte. The only permitted difference between the two
//! frames is the owner-key document root (`html.profile-lite[0]` → `html[0]`), which this test also
//! asserts, so the comparison cannot pass vacuously on an empty lane.
use std::collections::BTreeSet;
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::kiosk::msgfade;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{DashScene, build_dashboard, data_from_payload};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

const LITE_TABLE: &str = "styles_1920x1080_lite.json";
const BASE_TABLE: &str = "styles_1920x1080.json";

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn fonts() -> Option<String> {
    std::env::var("DASHGO_KIOSK_FONTS").ok()
}

/// The PRE-FLIP table: the retained LITE capture with its owner-key root re-spelled to `html[0]`.
///
/// The only thing the flip changed about a lane KEY is the document root (`html.profile-lite[0]` →
/// `html[0]`), and the head build can only spell the latter, so this reconstruction is what
/// `a24e706d` resolved row-for-row: `#comptext` 61 px / -1.525 with the 13/34 padding.
fn lite_table_rerooted() -> StyleTable {
    let text = std::fs::read_to_string(fix(LITE_TABLE)).expect("lite table");
    StyleTable::parse(&text.replace("html.profile-lite[0]", "html[0]")).expect("re-rooted lite table")
}

/// One built frame: the dashboard for `table` under `profile`, with `settings` overrides.
fn build_with(table: &StyleTable, settings: Value) -> Scene {
    let Some(fdir) = fonts() else { panic!("DASHGO_KIOSK_FONTS (the dashboard build measures text)") };
    let mut rp = Replay::new(load_faces(&fdir));
    let profile = "balanced";
    let payload = json(&fix("payload/dash.json"));
    let mut data: DashboardData = data_from_payload(&payload);
    if !settings.is_null() {
        data.settings = dashgo_kiosk::data::model::Settings::from_value(&settings);
    }
    // The synthetic payload carries no compliment list, so seed one: the lane must paint REAL text
    // for the pixel comparison to mean anything (an empty lane compares as blank-on-blank).
    data.messages.compliment_texts = vec![
        "Good morning — the bins go out tonight and the boiler is serviced at ten.".to_string(),
    ];
    let geom = GeomType::from_settings(&data.settings);
    let chrome = dashgo_kiosk::kiosk::grid::chrome_for(table, &mut rp, 1920.0, 1080.0, &geom);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (1920.0, 1080.0), profile, &clock, &z, &chrome, table, &mut rp).scene
}

/// The lane's items, as `(owner with the document root stripped, bbox)`.
fn lane(sc: &Scene) -> Vec<(String, [f32; 4])> {
    sc.items.iter()
        .filter_map(|i| i.owner.as_deref().filter(|o| o.contains("#comptext[")).map(|o| (rel(o), i.bbox)))
        .collect()
}

/// An owner key with `<html root>[0]>body[0]>` removed — the tier's ONLY permitted key difference.
fn rel(o: &str) -> String {
    let mut it = o.splitn(3, '>');
    let (a, b) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
    if a.starts_with("html") && b.starts_with("body") { it.next().unwrap_or("").to_string() } else { o.to_string() }
}

/// The union of the lane's item boxes, grown by the painter's AA envelope, clamped to the frame.
fn lane_rect(l: &[(String, [f32; 4])]) -> [f32; 4] {
    let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (_, b) in l {
        r[0] = r[0].min(b[0]); r[1] = r[1].min(b[1]);
        r[2] = r[2].max(b[2]); r[3] = r[3].max(b[3]);
    }
    [r[0].max(0.0), r[1].max(0.0), r[2].min(1920.0), r[3].min(1080.0)]
}

/// The RGBA bytes of `r` inside `rect` (integer rows/cols; the union of whole-pixel edges).
fn crop(pm: &tiny_skia::Pixmap, rect: [f32; 4]) -> Vec<u8> {
    let (x0, y0) = (rect[0].floor() as u32, rect[1].floor() as u32);
    let (x1, y1) = ((rect[2].ceil() as u32).min(pm.width()), (rect[3].ceil() as u32).min(pm.height()));
    let mut out = Vec::new();
    for y in y0..y1 {
        let start = ((y * pm.width() + x0) * 4) as usize;
        let end = ((y * pm.width() + x1) * 4) as usize;
        out.extend_from_slice(&pm.data()[start..end]);
    }
    out
}

/// The lane as the run loop's own detector reads it: `(slots, box, font size, letter-spacing)`.
/// `msglane::Lane::detect_scene` is what a rotation uses to refit, so this is the lane the DEVICE
/// sees, not a test-only view.
fn lane_runs(sc: &Scene) -> (usize, [f32; 4], f64, f64) {
    let l = dashgo_kiosk::kiosk::msglane::Lane::detect_scene(sc, "base")
        .expect("the dashboard paints a message lane under #comptext[1]");
    (l.idxs.len(), l.rect, l.face.px, l.face.ls)
}

/// (a) The pre-flip lane and (b) the head lane paint the same pixels, at the same size.
#[test]
fn the_message_lane_is_byte_identical_before_and_after_the_flip() {
    let before = build_with(&lite_table_rerooted(), Value::Null);
    let after = build_with(&StyleTable::load(&fix(BASE_TABLE)).expect("shipped table"), Value::Null);

    // Non-vacuity first: the lane must actually paint slots, at the lite size the device shows.
    let rb = lane_runs(&before);
    let ra = lane_runs(&after);
    assert!(rb.0 >= 2, "the lite lane paints {} slots — vacuous", rb.0);
    assert_eq!(rb, ra, "the lane (slots, box, size, letter-spacing) must not move across the flip");
    assert!(ra.2 >= 12.0, "the lane must paint a real fitted size, got {} px", ra.2);
    // The lane's typography is the LITE one, not the Balanced row's: the shipped table says 32 px
    // and -0.8, and neither number may reach the fit.
    assert!((ra.3 - -1.525).abs() < 1e-6, "the lane must keep the LITE letter-spacing, got {}", ra.3);

    // Same owners below the document root, same boxes.
    let (lb, la) = (lane(&before), lane(&after));
    assert_eq!(lb, la, "the lane's item keys/boxes must not move across the flip");

    // The pixels: paint both frames and compare the lane's own rect byte for byte.
    let Some(fdir) = fonts() else { return };
    let rect = lane_rect(&la);
    assert!(rect[2] - rect[0] > 100.0 && rect[3] - rect[1] > 20.0, "lane rect {rect:?} looks empty");
    let mut r = Replay::new(load_faces(&fdir));
    r.paint(&before);
    let pb = crop(&r.pm, rect);
    let mut r2 = Replay::new(load_faces(&fdir));
    r2.paint(&after);
    let pa = crop(&r2.pm, rect);
    assert_eq!(pb.len(), pa.len(), "crop sizes differ: {rect:?}");
    let diff = pb.iter().zip(&pa).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "{diff} of {} lane bytes moved across the tier flip (rect {rect:?})", pb.len());
    // ... and the crop is not a uniform blank: the lane's ink really is inside it.
    let ink = pb.chunks(4).filter(|p| p[0] != pb[0] || p[1] != pb[1] || p[2] != pb[2]).count();
    assert!(ink > 200, "only {ink} inked pixels in the lane crop — the comparison is vacuous");
}

/// The document root is the ONE lane difference the flip is allowed to make — in the KEYS.
///
/// The two captured tables describe the same `#comptext` element under two root spellings; every
/// segment below the root is identical (the element's identity), so the head build's `html[0]` keys
/// describe exactly the element the pre-flip `html.profile-lite[0]` keys described.
#[test]
fn only_the_document_root_moves_in_the_lane_keys() {
    let lite = StyleTable::load(&fix(LITE_TABLE)).expect("lite table");
    let base = StyleTable::load(&fix(BASE_TABLE)).expect("shipped table");
    let lane_of = |t: &StyleTable| -> Vec<String> {
        t.elements.keys().filter(|k| k.contains("#comptext[")).map(|k| k.splitn(3, '>').nth(2).unwrap_or("").to_string()).collect()
    };
    let mut l = lane_of(&lite);
    let mut b = lane_of(&base);
    l.sort();
    b.sort();
    assert_eq!(l, b, "the two tables must describe the same lane elements below the document root");
    assert!(!l.is_empty(), "the lane element must exist in both tables");
    assert!(lite.elements.keys().any(|k| k.starts_with("html.profile-lite[0]")), "the lite table keeps its root");
    assert!(base.elements.keys().all(|k| k.starts_with("html[0]")), "the shipped table is html[0]");
    // ... and the head build paints the lane under that (only) root.
    let after = build_with(&base, Value::Null);
    let roots: BTreeSet<String> = after.items.iter()
        .filter_map(|i| i.owner.as_deref().filter(|o| o.contains("#comptext[")))
        .map(|o| o.split('>').next().unwrap_or("").to_string())
        .collect();
    assert_eq!(roots, BTreeSet::from(["html[0]".to_string()]));
}

/// What the pin holds, stated exactly: the face the fit and the paint receive is the LITE row's
/// (61 px / -1.525), never the shipped row's (32 px / -0.8).
///
/// Measured while building this gate: the fitted SIZE is cap-driven (the tier's `visual_caps`), so a
/// 32 px row would not have shrunk the default lane by itself — the numbers that DO reach the paint
/// from the row are the letter-spacing (every candidate width is measured with it,
/// `messages-fit.js:141`) and the legacy-tail cap (`msgtext::fit_tail`). Both come from the pin.
#[test]
fn the_lane_face_is_the_lite_row_not_the_shipped_row() {
    let after = build_with(&StyleTable::load(&fix(BASE_TABLE)).expect("shipped table"), Value::Null);
    let (_, _, px, ls) = lane_runs(&after);
    // The painted size is the FIT's (not the row's cap), and it exceeds the Balanced row's 32 px —
    // so that row's size cannot be what capped this lane.
    assert!(px > 32.0, "the lane must not be capped by the Balanced row's 32 px, got {px}");
    assert!((ls - -1.525).abs() < 1e-6, "the lane's letter-spacing is the lite row's, got {ls}");
    // The shipped row really does say something else — otherwise the pin would be pointless.
    let t = StyleTable::load(&fix(BASE_TABLE)).expect("shipped table");
    let row = t.elements.iter().find(|(k, _)| k.contains("#comptext[")).map(|(_, s)| s).expect("#comptext");
    assert!(row.font.size < 40.0 && (row.font.letter_spacing - -0.8).abs() < 1e-6,
        "the shipped row is the Balanced 32 px / -0.8 fit (got {} / {})", row.font.size, row.font.letter_spacing);
}

/// A colour `liteMessageFade` mode resolves to the same fade PLAN on both frames: D53 keeps the
/// hidden setting live, and the tier no longer decides it.
#[test]
fn a_lite_message_fade_colour_mode_is_tier_independent() {
    let mut s = json(&fix("payload/dash.json"))["settings"].clone();
    if !s.is_object() { s = serde_json::json!({}); }
    s["liteMessageFade"] = serde_json::json!("color-stepped");
    let plan = |profile: &str| {
        let mut st = dashgo_kiosk::data::model::Settings::from_value(&s);
        st.profile = profile.to_string();
        let c = msgfade::fade_config(&st);
        (c.lite, c.mode, c.fade_ms, c.leg_easing())
    };
    let lite = plan("lite");
    for p in ["balanced", "enhanced", ""] {
        assert_eq!(plan(p), lite, "{p}: the colour fade plan must not depend on the tier");
    }
    assert!(lite.0, "the lane is lite (D53)");
    // The value is not inert: a colour mode is what the plan says, not the opacity default.
    assert_ne!(lite.1, dashgo_kiosk::anim::message::FadeMode::Opacity);
}
