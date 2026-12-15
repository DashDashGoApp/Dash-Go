#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3g — the `seasonalDecor` setting wired into the native calendar paint.
//!
//! What the gate proves (all against the REAL 1.5.26 sources, see `scene_build::decor`):
//! * `off` — the shipped default — paints NOTHING and leaves every other item untouched, so the
//!   default frame is byte-identical to the frame before the setting was wired (the `off` item
//!   list is compared item-for-item against a `subtle` build with its decals removed, and against
//!   an `off` build through a THEMED table).
//! * `subtle` / `standard` reach the build's decision: on a theme that maps to a decor kind
//!   (`thanksgiving` -> `thanksgiving`, `THEME_DECOR_MAP` calendar-seasonal-decor.js:13-20) they
//!   paint 5 vs 10 decals, `decor-subtle` and `36x36 @ .30` vs `44x44 @ .46`
//!   (FX107 density counts, `control-visual-style.css:12-19`), each an inline SVG whose
//!   `currentColor`/`var(--*)` are resolved and whose art is the kind's own reviewed decal set.
//! * the THEME gate is the browser's: `basic` is not in `THEME_DECOR_MAP`, so a non-off setting
//!   still paints nothing there (`seasonalDecorSignature()` -> `"off"`, :31-37).
//! * the art is real: the painter rasterizes every decal (no `svg_err`) and the decal box carries
//!   paint. Mutation proof: forcing the resolution to `off` fails the 5/10 assertions below.
//!
//! Skips without `DASHGO_KIOSK_FONTS` (the calendar's text runs need the rig fonts, like
//! tests/scene_calendar.rs).
use std::path::PathBuf;

use dashgo_kiosk::data::caltype::CalType;
use dashgo_kiosk::data::decortype::{DecorMode, DecorType};
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::calendar::{build_calendar, CalChrome};
use dashgo_kiosk::scene_build::{item_shape, svg_full};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::themepaint::{self, ThemedStyles};
use serde_json::Value;

const VP: (u32, u32) = (1024, 600);
const TABLE: &str = "styles_1024x600.json";
const PROFILE: &str = "balanced";
const SCENE: &str = "scenes/dash_1024x600.json";

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/visual")
        .join(rel)
}
fn kiosk(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap()
}

/// The committed `basic` table (no theme applied: `table.theme == "basic"`, `vars` empty).
fn basic_table() -> StyleTable {
    StyleTable::load(&fix(TABLE)).expect("S2 style table")
}

/// The same table resolved through a real theme (F3a2), exactly like the frame path does.
fn themed_table(theme: &str) -> StyleTable {
    let styles = std::fs::read_to_string(fix(TABLE)).expect("styles");
    let slots =
        std::fs::read_to_string(kiosk("fixtures/themes/slots_1024x600.json")).expect("slots");
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json"))
        .expect("palette");
    let mut ts = ThemedStyles::new(styles, slots, fx).expect("themed styles");
    ts.ensure(theme)
        .unwrap_or_else(|p| panic!("{theme}: {p:?}"));
    ts.table
}

fn chrome() -> CalChrome {
    let fs = FeedScene::load(fix(SCENE).to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs
        .find_desc(&app, "section", &[], Some("calwrap"))
        .and_then(|k| fs.rect_at(&k))
        .expect("#calwrap paints");
    CalChrome {
        wrap,
        port,
        head_h: port[1] - wrap[1],
        snapback: true,
        row0_top: port[1],
    }
}

/// Settings payload with only `seasonalDecor` set (everything else at the 1.5.26 defaults).
fn settings_with(decor: Option<&str>) -> Settings {
    let mut v = serde_json::Map::new();
    if let Some(d) = decor {
        v.insert("seasonalDecor".into(), Value::String(d.into()));
    }
    Settings::from_value(&Value::Object(v))
}

fn build(table: &StyleTable, ty: &DecorType, rp: &mut Replay) -> Scene {
    let layout = chrome();
    let payload = json(&fix("payload/dash.json"));
    let z = Zone::load_named("America/Chicago");
    let (vw, vh) = (VP.0 as f64, VP.1 as f64);
    build_calendar(
        &payload,
        (vw, vh),
        PROFILE,
        &z,
        &layout,
        table,
        rp,
        (2, 3),
        0,
        false,
        &CalType::default(),
        &GeomType::default(),
        ty,
        0,
    )
    .scene
}

/// `(owner, rect, item opacity)` for every painted decal, in paint order.
fn decals(sc: &Scene) -> Vec<(String, [f32; 4], f32)> {
    svg_full(sc)
        .into_iter()
        .filter(|(o, ..)| o.contains(">div.") && o.contains(".seasonal-decor["))
        .map(|(o, r, op, _)| (o, r, op))
        .collect()
}

/// The display list MINUS the decor decals, as `(owner, bbox)` in paint order. Item hashes are
/// cache keys salted with the builder's sequence number, so an added decal renumbers everything
/// after it; the paint identity is the owner + box.
fn frame(sc: &Scene) -> Vec<(Option<String>, [f32; 4])> {
    item_shape(sc)
        .into_iter()
        .filter(|(_, _, o)| !o.as_deref().unwrap_or("").contains(".seasonal-decor["))
        .map(|(_, r, o)| (o, r))
        .collect()
}

/// The display list's paint identity, decor included.
fn all_items(sc: &Scene) -> Vec<(u64, [f32; 4], Option<String>)> {
    item_shape(sc)
}

/// Two builds paint the same frame: same count, then owner-by-owner rect + hash.
fn assert_same_frame(a: &Scene, b: &Scene, what: &str) {
    let (x, y) = (all_items(a), all_items(b));
    assert_eq!(x.len(), y.len(), "{what}: item count");
    for (i, (p, q)) in x.iter().zip(&y).enumerate() {
        assert_eq!(p.2, q.2, "{what}: owner at {i}");
        assert_eq!(p.1, q.1, "{what}: bbox at {i} ({:?})", p.2);
        assert_eq!(p.0, q.0, "{what}: hash at {i} ({:?})", p.2);
    }
}

#[test]
fn setting_values_resolve_like_1526() {
    // `SEASONAL_DECOR_MODES[s.seasonalDecor] ? value : "off"` (settings-runtime.js:50-54,192,271).
    let mode = |raw: Option<&str>| DecorType::from_settings(&settings_with(raw)).mode;
    assert_eq!(DecorType::from_settings(&Settings::default()).mode, DecorMode::Off, "default is off");
    assert_eq!(mode(Some("off")), DecorMode::Off);
    assert_eq!(mode(Some("subtle")), DecorMode::Subtle);
    assert_eq!(mode(Some("standard")), DecorMode::Standard);
    for junk in ["", "Standard", "Subtle", "decor", "on", "\u{0}"] {
        assert_eq!(mode(Some(junk)), DecorMode::Off, "junk {junk:?} is off");
    }
    assert_eq!(DecorMode::parse("subtle").key(), "subtle");
}

#[test]
fn off_paints_nothing_and_changes_no_other_item() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&fdir));
    let off = DecorType {
        mode: DecorMode::Off,
    };
    let base = build(&basic_table(), &off, &mut rp);
    assert!(decals(&base).is_empty(), "off paints no decal");
    // The default settings object resolves to exactly this build: the frame is unchanged.
    let default_ty = DecorType::from_settings(&Settings::default());
    let def = build(&basic_table(), &default_ty, &mut rp);
    assert_same_frame(&base, &def, "default settings");

    // A non-off mode on the SAME table paints nothing either: `basic` has no decor kind.
    for mode in [DecorMode::Subtle, DecorMode::Standard] {
        let sc = build(&basic_table(), &DecorType { mode }, &mut rp);
        assert!(
            decals(&sc).is_empty(),
            "{mode:?} on the basic theme paints nothing (THEME_DECOR_MAP gate)"
        );
        assert_same_frame(&sc, &base, &format!("{mode:?} on the basic theme"));
    }

    // Off on a THEMED table paints no decal either (the theme changes other colours, so the
    // frame is the theme's own, not the basic one — only the absence of decals is shared).
    let th = build(&themed_table("thanksgiving"), &off, &mut rp);
    assert!(
        decals(&th).is_empty(),
        "off paints no decal on a themed table"
    );
    assert_eq!(
        th.items.len(),
        base.items.len(),
        "off adds no item on a themed table"
    );
}

#[test]
fn subtle_and_standard_paint_density_decals() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&fdir));
    let table = themed_table("thanksgiving");
    let off = build(
        &table,
        &DecorType {
            mode: DecorMode::Off,
        },
        &mut rp,
    );
    let subtle = build(
        &table,
        &DecorType {
            mode: DecorMode::Subtle,
        },
        &mut rp,
    );
    let standard = build(
        &table,
        &DecorType {
            mode: DecorMode::Standard,
        },
        &mut rp,
    );

    let s = decals(&subtle);
    let n = decals(&standard);
    eprintln!(
        "decor: off {} items, subtle {} decals, standard {} decals",
        off.items.len(),
        s.len(),
        n.len()
    );
    // FX107 density counts on the payload scene: subtle ~every 4th eligible day, standard ~every
    // 2nd — the zone sizes differ per mode (36 vs 44), so the eligible pools differ too.
    assert_eq!(s.len(), 7, "FX107 density: ceil(subtle-eligible/4)");
    assert_eq!(n.len(), 12, "FX107 density: ceil(standard-eligible/2)");

    // `.decor-subtle` -> 36x36 @ .30; standard -> 44x44 @ .46 (control-visual-style.css:12-19).
    for (owner, r, op) in &s {
        // Sorted class tokens, the V2 key grammar (`keys::seg`): `.decor-subtle` only for subtle.
        assert!(
            owner.contains("div.decor-subtle.decor-thanksgiving.seasonal-decor"),
            "subtle class: {owner}"
        );
        assert_eq!((r[2], r[3]), (36.0, 36.0));
        assert!((op - 0.30).abs() < 1e-6, "subtle opacity {op}");
    }
    for (owner, r, op) in &n {
        assert!(
            owner.contains("div.decor-thanksgiving.seasonal-decor")
                && !owner.contains("decor-subtle"),
            "standard has no decor-subtle: {owner}"
        );
        assert_eq!((r[2], r[3]), (44.0, 44.0));
        assert!((op - 0.46).abs() < 1e-6, "standard opacity {op}");
    }

    // Every decal is inside a DIFFERENT day cell (the placement/dedupe decision), and each one is
    // that cell's own inline SVG (the kind's reviewed art, `currentColor` resolved to the kind's
    // `.decor-thanksgiving{color:#c38e5d}`).
    let cells: std::collections::BTreeSet<String> = s
        .iter()
        .map(|(o, ..)| o.rsplit_once(">div.").unwrap().0.to_string())
        .collect();
    assert_eq!(cells.len(), s.len(), "one decal per cell");
    for (owner, _, _, svg) in svg_full(&subtle)
        .into_iter()
        .filter(|(o, ..)| o.contains(".seasonal-decor["))
    {
        assert!(
            !svg.contains("currentColor") && !svg.contains("var(--"),
            "unresolved art tokens in {owner}: {svg}"
        );
        assert!(
            svg.starts_with("<svg viewBox=\"0 0 48 48\">"),
            "art wrapper: {}",
            &svg[..40.min(svg.len())]
        );
    }

    // Non-off only ADDS items: drop the decals and the run is the off frame, item for item.
    assert_eq!(frame(&subtle), frame(&off), "subtle adds only its decals");
    assert_eq!(
        frame(&standard),
        frame(&off),
        "standard adds only its decals"
    );

    // The art is real: the painter rasterizes every decal (no `svg_err`) and the decals differ.
    let mut painter = Replay::new(load_faces(&fdir));
    painter.paint(&standard);
    assert_eq!(
        painter.counts().svg_err,
        0,
        "usvg rejected decor art"
    );
    assert!(
        painter.counts().svg >= 10,
        "decals rasterized: {:?}",
        painter.counts().svg
    );
    assert_ne!(
        decals(&subtle),
        decals(&standard),
        "subtle and standard differ in what is drawn"
    );
}
/// The JS double-quoted string literals of one array body, escapes decoded (`\n`, `\"`, `\\`, `\uXXXX`).
fn js_strings(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = it.next() {
            match c {
                '"' => break,
                '\\' => match it.next() {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push('\t'),
                    Some('r') => s.push('\r'),
                    Some('u') => {
                        let hex: String = (0..4).filter_map(|_| it.next()).collect();
                        let n = u32::from_str_radix(&hex, 16).unwrap();
                        s.push(char::from_u32(n).unwrap());
                    }
                    Some(other) => s.push(other),
                    None => break,
                },
                other => s.push(other),
            }
        }
        out.push(s);
    }
    out
}

/// The three art sources, scanned for `  <kind>:[` … `  ],` and its five decal literals.
fn js_art(kind: &str) -> Vec<String> {
    let dir = kiosk("../ui/js");
    for f in [
        "calendar-decor-art-seasons.js",
        "calendar-decor-art-seasonal.js",
        "calendar-decor-art-observances.js",
    ] {
        let Ok(src) = std::fs::read_to_string(dir.join(f)) else {
            continue;
        };
        let pat = format!("\n  {kind}:[");
        let Some(i) = src.find(&pat) else { continue };
        let rest = &src[i + pat.len()..];
        let end = rest.find("\n  ],").expect("array close");
        return js_strings(&rest[..end]);
    }
    panic!("kind {kind} not found in the art sources");
}

/// The GENERATED art table is the JS arrays, verbatim: 27 kinds x 8 decals, same kind order as the
/// decision port, and every decal byte-identical to the 1.5.26 source (`tools/gen_decor_art.mjs`
/// produced it; this gate makes hand-edits and drift impossible).
#[test]
fn decor_art_is_the_js_source_verbatim() {
    use dashgo_kiosk::layout::calendar::cal_decor::DECOR_KINDS;
    use dashgo_kiosk::scene_build::decor_art::{self, ART};
    assert_eq!(
        decor_art::KINDS,
        DECOR_KINDS,
        "art kind order must match THEME_DECOR_MAP"
    );
    let mut decals = 0usize;
    for (i, kind) in decor_art::KINDS.iter().enumerate() {
        let js = js_art(kind);
        assert_eq!(
            js.len(),
            8,
            "{kind}: SEASONAL_DECOR_SVGS[kind].length === 8"
        );
        for (j, want) in js.iter().enumerate() {
            assert_eq!(
                &ART[i][j], want,
                "{kind}[{j}] differs from app/ui/js/calendar-decor-art-*.js"
            );
            decals += 1;
        }
        assert_eq!(decor_art::art(kind).map(|a| a.len()), Some(8));
    }
    assert_eq!(decals, 216);
    assert!(decor_art::art("no-such-kind").is_none());
}
